//! Run only as an integration target of the archived 4223c27 crate, never the app.
use std::{env, fs, path::Path, sync::Mutex};

use prompthub_lib::{
    models::SearchQuery,
    services::{prompt, security},
    state::EncryptionState,
    storage,
};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

const SEED: i64 = 1_735_689_600_000;
const STUDIO: &str = "Studio";
type Result<T, E = Box<dyn std::error::Error>> = std::result::Result<T, E>;

fn populate(conn: &Connection, size: usize, key: &[u8]) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "INSERT INTO folders(id,name,parent_id,created_at) VALUES
         (?1,?1,NULL,?2),('Drafts','Drafts',?1,?2),('Ideas','Ideas','Drafts',?2)",
        params![STUDIO, SEED],
    )?;
    let mut insert = tx.prepare(
        "INSERT INTO prompts(id,title,description,user_prompt,tags,folder_id,is_favorite,
         is_pinned,is_private,current_version,created_at,updated_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
    )?;
    let mut snapshot = tx.prepare(
        "INSERT INTO prompt_versions(id,prompt_id,version,title,description,user_prompt,tags,
         folder_id,is_favorite,is_pinned,is_private,source_action,parent_revision_id,created_at)
         SELECT id||':'||?2,id,?2,title,description,?3,tags,folder_id,is_favorite,is_pinned,
         is_private,?4,?5,?6 FROM prompts WHERE id=?1",
    )?;
    // Reverse insertion order: SQLite rowid order must not satisfy the tie-break by accident.
    for n in (1..=size).rev() {
        let id = format!("PH{n:05}");
        let updated = SEED - ((n - 1) / 6) as i64 * 60_000;
        let private = n % 11 == 0;
        let revised = private || n % 5 == 0;
        let protect = |text: String| {
            if private {
                security::encrypt(&text, key)
            } else {
                Ok(text)
            }
        };
        let mut title = format!("{id} Étude 设计");
        if n % 2 == 0 {
            title.push_str(" Atlas");
        }
        if n % 7 == 3 {
            title.push_str(" 中国");
        }
        if n == 7 {
            title.push_str(" Needle");
        }
        if n % 13 == 4 {
            title.push_str(&" Typography カタカナ Ελληνικά".repeat(8));
        }
        let description = (n % 3 != 0)
            .then(|| protect(format!("Panel {n}")))
            .transpose()?;
        let body = protect(if n == 1 {
            "nohi".into()
        } else {
            format!("Sample {n}")
        })?;
        let tags = if n % 4 == 0 {
            r#"["design","export"]"#
        } else {
            r#"["design","exported"]"#
        };
        let folder = match n % 6 {
            1 => Some("Drafts"),
            2 | 5 => Some(STUDIO),
            3 => Some("Ideas"),
            _ => None,
        };
        let created = if revised { updated - 1000 } else { updated };
        insert.execute(params![
            id, title, description, body, tags, folder, n % 5 == 0, n % 17 == 2,
            private, if revised { 2 } else { 1 }, created, updated,
        ])?;
        if revised {
            let draft = protect(format!("Draft {n}"))?;
            snapshot.execute(params![id, 1, draft, "create", rusqlite::types::Null, created])?;
            snapshot.execute(params![id, 2, body, "save", format!("{id}:1"), updated])?;
        } else {
            snapshot.execute(params![id, 1, body, "create", rusqlite::types::Null, created])?;
        }
    }
    drop(snapshot);
    drop(insert);
    tx.commit()?;
    Ok(())
}

// Hash the actual stored logical rows, including every revision. Randomized envelopes
// are authenticated and decrypted in memory; neither bodies nor keys leave this test.
fn digest(conn: &Connection, key: &[u8]) -> Result<String> {
    let mut hash = Sha256::new();
    hash.update(format!("v1:8:{SEED}\n"));
    for table in ["folders", "prompts", "prompt_versions"] {
        hash.update(format!("{table}\n"));
        let mut stmt = conn.prepare(&format!("SELECT * FROM {table} ORDER BY id"))?;
        let columns = stmt.column_count();
        let mut rows = stmt.query([])?;
        let mut values = Vec::with_capacity(columns);
        while let Some(row) = rows.next()? {
            values.clear();
            for i in 0..columns {
                use rusqlite::types::ValueRef;
                let value = match row.get_ref(i)? {
                    ValueRef::Null => Value::Null,
                    ValueRef::Integer(n) => Value::from(n),
                    ValueRef::Text(bytes) => {
                        Value::String(security::decrypt(std::str::from_utf8(bytes)?, key)?)
                    }
                    _ => return Err("unexpected fixture column type".into()),
                };
                values.push(value);
            }
            serde_json::to_writer(&mut hash, &values)?;
            hash.update(b"\n");
        }
    }
    Ok(format!("{:x}", hash.finalize()))
}

fn cases(conn: &Connection, state: &Mutex<EncryptionState>) -> Result<Vec<Value>> {
    let first = prompt::search_secure(conn, state, SearchQuery::default())?;
    assert_eq!((first.limit, first.offset), (50, 0));
    let mut cases = Vec::new();
    for (name, kind, value) in [
        ("startup", "startup", ""),
        ("search-zero", "type", "nohit"),
        ("search-broad", "type", "atlas"),
        ("search-narrow", "type", "needle"),
        ("search-ime", "ime", "中国"),
        ("folder", "folder", STUDIO),
        ("tag", "tag", "export"),
        ("favorite", "favorite", "favorites"),
        ("list-grid", "layout", "grid"),
        ("grid-list", "layout", "list"),
        ("scroll", "scroll", "middle"),
    ] {
        let mut actions = Vec::new();
        let mut action = |kind: &str, value: &str| -> Result<()> {
            let mut input = json!({"kind":kind,"value":value});
            let mut query = SearchQuery::default();
            let mut layout = "list";
            match kind {
                "type" | "ime" => {
                    query.keyword = Some(value.into());
                    if kind == "ime" {
                        input["pinyin"] = json!("zhongguo");
                    }
                }
                "folder" => query.folder_id = Some(value.into()),
                "tag" => query.tags = Some(vec![value.into()]),
                "favorite" => query.is_favorite = Some(true),
                "layout" => layout = value,
                "startup" | "scroll" => (),
                _ => unreachable!(),
            }
            let page = if matches!(kind, "startup" | "layout" | "scroll") {
                &first
            } else {
                &prompt::search_secure(conn, state, query)?
            };
            assert!(page.items.iter().all(|p| p.is_locked == p.is_private));
            let ids: Vec<_> = page.items.iter().map(|p| &p.id).collect();
            actions.push(json!({
                "id":format!("{name}-{}", actions.len()+1), "input":input,
                "expected":{"pageIds":ids,"total":page.total,"anchor":ids.first(),"layout":layout}
            }));
            Ok(())
        };
        action("startup", "")?;
        if name == "grid-list" {
            action("layout", "grid")?;
        }
        if name != "startup" {
            action(kind, value)?;
        }
        cases.push(json!({"id":name,"actions":actions}));
    }
    Ok(cases)
}

fn generate(root: &Path, size: usize) -> Result<()> {
    let data = root.join("data");
    fs::create_dir(&data)?;
    let conn = Connection::open(data.join("prompthub.db"))?;
    conn.pragma_update(None, "foreign_keys", true)?;
    storage::init_schema(&conn)?;
    storage::fts::init_fts(&conn)?;
    assert_eq!(storage::schema_version(&conn)?, 8);
    let state = Mutex::new(EncryptionState::default());
    let disposable = uuid::Uuid::new_v4().to_string();
    security::set_master_password(&conn, &state, &disposable)?;
    {
        let guard = state.lock().unwrap();
        populate(&conn, size, guard.derived_key.as_deref().unwrap())?;
    }
    security::lock(&state)?;
    security::unlock(&conn, &state, &disposable)?;
    let snapshot = digest(&conn, state.lock().unwrap().derived_key.as_deref().unwrap())?;
    security::lock(&state)?;
    assert!(security::status(&conn, &state)?.is_locked);
    let locked = prompt::get_secure(&conn, &state, "PH00011")?;
    assert!(locked.is_locked && locked.description.is_none() && locked.user_prompt.is_empty());
    let prefix = SearchQuery {
        keyword: Some("nohi".into()),
        ..Default::default()
    };
    assert_eq!(prompt::search_secure(&conn, &state, prefix)?.total, 1);
    let manifest = json!({
        "version":1, "schema":8, "seed":SEED.to_string(), "size":size,
        "snapshotSha256":snapshot, "cases":cases(&conn, &state)?
    });
    fs::write(root.join("manifest.json"), serde_json::to_vec(&manifest)?)?;
    Ok(())
}

#[test]
fn native_fixture() -> Result<()> {
    let requests: Vec<(std::path::PathBuf, usize)> =
        serde_json::from_str(&env::var("PROMPTHUB_NATIVE_FIXTURES")?)?;
    for (root, size) in requests {
        assert!(matches!(size, 25 | 10000));
        generate(&root, size)?;
    }
    Ok(())
}
