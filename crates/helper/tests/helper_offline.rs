//! The installed helper's stdin/stdout contract against disposable desktop stores.

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Child, Command, Stdio};

use prompthub_core::commands::startup;
use prompthub_core::models::{PromptType, SearchQuery};
use prompthub_core::services::{data_path, prompt, reference, version};
use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Value};
use tempfile::TempDir;

#[path = "helper_offline/classification_edits.rs"]
mod classification_edits;
#[path = "helper_offline/contract_examples.rs"]
mod contract_examples;
#[path = "helper_offline/reads.rs"]
mod reads;
#[path = "helper_offline/tag_edits.rs"]
mod tag_edits;

fn initialize(base: &Path) {
    startup::run_startup(&startup::state_from_base(base)).unwrap();
}

fn helper(base: &Path) -> Child {
    Command::new(env!("CARGO_BIN_EXE_prompthub-helper"))
        .current_dir(base)
        .env("PROMPTHUB_TEST_APP_DATA_ROOT", base)
        // Offline inspection must work without space for a second library.
        .env("TMPDIR", base.join("unavailable-temp-directory"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

fn invoke_bytes(base: &Path, wire: &[u8]) -> (i32, Value) {
    let mut child = helper(base);
    child.stdin.take().unwrap().write_all(wire).unwrap();
    finish_helper(child)
}

fn finish_helper(child: Child) -> (i32, Value) {
    let output = child.wait_with_output().unwrap();
    assert!(output.stderr.is_empty());
    (
        output.status.code().unwrap(),
        serde_json::from_slice(&output.stdout).unwrap(),
    )
}

fn invoke(base: &Path, wire: &Value) -> (i32, Value) {
    invoke_bytes(base, &serde_json::to_vec(wire).unwrap())
}

fn request(action: &str, input: Value) -> Value {
    json!({"protocolVersion": 1, "action": action, "input": input})
}

fn read_store(data: &Path) -> Connection {
    Connection::open_with_flags(
        data.join(data_path::DATABASE_FILE_NAME),
        OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap()
}

fn select(base: &Path, data: &Path) {
    fs::write(
        data_path::bootstrap_config_path(base),
        serde_json::to_vec(&json!({"dataPath": data, "updatedAt": "2026-01-01T00:00:00Z"}))
            .unwrap(),
    )
    .unwrap();
}

#[test]
fn compatible_helper_reports_an_initialized_offline_store() {
    let root = TempDir::new().unwrap();
    initialize(root.path());
    assert_eq!(
        invoke(root.path(), &request("status", json!({}))),
        (
            0,
            json!({"ok": true, "data": {
                "protocolVersion": 1, "helperVersion": env!("CARGO_PKG_VERSION"), "mode": "offline"
            }})
        )
    );
}

#[test]
fn both_path_layouts_refuse_an_old_database_without_upgrading_or_creating_sidecars() {
    for custom in [false, true] {
        let root = TempDir::new().unwrap();
        let other = TempDir::new().unwrap();
        initialize(root.path());
        let data = if custom {
            initialize(other.path());
            let selected = other.path().join("data");
            select(root.path(), &selected);
            selected
        } else {
            root.path().join("data")
        };
        let db = data.join(data_path::DATABASE_FILE_NAME);
        Connection::open(&db)
            .unwrap()
            .pragma_update(None, "user_version", 0)
            .unwrap();
        let before = fs::read(&db).unwrap();
        for req in [
            request("status", json!({})),
            request("create", json!({"title":"abc","userPrompt":"keep private"})),
        ] {
            let (code, result) = invoke(root.path(), &req);
            assert_eq!(code, 1);
            assert_eq!(result["ok"], false);
            assert!(result["error"]["message"]
                .as_str()
                .unwrap()
                .contains("Desktop"));
            assert!(!result.to_string().contains("keep private"));
        }
        assert_eq!(fs::read(db).unwrap(), before);
        assert!(!data.join("prompthub.db-wal").exists());
        assert!(!data.join("prompthub.db-shm").exists());
    }
}

#[test]
fn inspection_does_not_read_through_an_active_sqlite_writer() {
    let root = TempDir::new().unwrap();
    initialize(root.path());
    let data = root.path().join("data");
    let db = data.join(data_path::DATABASE_FILE_NAME);
    let writer = Connection::open(&db).unwrap();
    for journal in ["WAL", "DELETE"] {
        writer.pragma_update(None, "journal_mode", journal).unwrap();
        writer.execute_batch("BEGIN IMMEDIATE").unwrap();
        let before = fs::read(&db).unwrap();
        let wal = data.join("prompthub.db-wal");
        let shm = data.join("prompthub.db-shm");
        let sidecars = (fs::read(&wal).ok(), fs::read(&shm).ok());
        for action in ["status", "search"] {
            let (exit, reply) = invoke(root.path(), &request(action, json!({})));
            assert_eq!(exit, 1, "{journal} {action}");
            assert_eq!(reply["error"]["code"], "CONFLICT");
        }
        assert_eq!(fs::read(&db).unwrap(), before);
        assert_eq!((fs::read(&wal).ok(), fs::read(&shm).ok()), sidecars);
        writer.execute_batch("ROLLBACK").unwrap();
        assert_eq!(invoke(root.path(), &request("status", json!({}))).0, 0);
    }
}

#[test]
fn read_only_inspection_honors_committed_schema_changes_still_in_the_wal() {
    let root = TempDir::new().unwrap();
    initialize(root.path());
    let data = root.path().join("data");
    let writer = Connection::open(data.join(data_path::DATABASE_FILE_NAME)).unwrap();
    writer.pragma_update(None, "wal_autocheckpoint", 0).unwrap();
    writer.pragma_update(None, "user_version", 9999).unwrap();
    assert!(fs::metadata(data.join("prompthub.db-wal")).unwrap().len() > 0);
    let original_shm = fs::read(data.join("prompthub.db-shm")).unwrap();
    let (code, result) = invoke(root.path(), &request("status", json!({})));
    assert_eq!(code, 1, "{result}");
    assert_eq!(result["error"]["code"], "VALIDATION");
    assert_eq!(
        fs::read(data.join("prompthub.db-shm")).unwrap(),
        original_shm
    );
    assert_eq!(
        prompthub_core::storage::schema_version(&writer).unwrap(),
        9999
    );

    // An incomplete WAL fixture must not gain a newly rebuilt SHM index.
    let incomplete = TempDir::new().unwrap();
    let copy = incomplete.path().join("data");
    fs::create_dir(&copy).unwrap();
    for name in ["prompthub.db", "prompthub.db-wal"] {
        fs::copy(data.join(name), copy.join(name)).unwrap();
    }
    let (code, _) = invoke(incomplete.path(), &request("status", json!({})));
    assert_eq!(code, 1);
    assert!(!copy.join("prompthub.db-shm").exists());

    writer
        .pragma_update(
            None,
            "user_version",
            prompthub_core::storage::CURRENT_SCHEMA_VERSION,
        )
        .unwrap();
    let seed = prompt::create(
        &writer,
        prompt::PromptCreate {
            title: "Committed in WAL".into(),
            user_prompt: "fixture".into(),
            ..Default::default()
        },
    )
    .unwrap();
    fs::copy(data.join("prompthub.db-wal"), copy.join("prompthub.db-wal")).unwrap();
    let original_db = fs::read(copy.join("prompthub.db")).unwrap();
    let original_wal = fs::read(copy.join("prompthub.db-wal")).unwrap();
    let (code, status) = invoke(incomplete.path(), &request("status", json!({})));
    assert_eq!(code, 0, "{status}");
    let (code, found) = invoke(
        incomplete.path(),
        &request("search", json!({"keyword":"Committed"})),
    );
    assert_eq!(code, 0, "{found}");
    assert_eq!(found["data"]["items"][0]["id"], seed.id);
    let (code, retrieved) = invoke(incomplete.path(), &request("get", json!({"id":seed.id})));
    assert_eq!(code, 0, "{retrieved}");
    assert_eq!(retrieved["data"]["userPrompt"], "fixture");
    assert!(!copy.join("prompthub.db-shm").exists());
    assert_eq!(fs::read(copy.join("prompthub.db")).unwrap(), original_db);
    assert_eq!(
        fs::read(copy.join("prompthub.db-wal")).unwrap(),
        original_wal
    );
    let (code, receipt) = invoke(
        incomplete.path(),
        &request(
            "create",
            json!({"title":"Recovered","userPrompt":"fixture"}),
        ),
    );
    assert_eq!(code, 0, "{receipt}");
    let recovered = read_store(&copy);
    assert_eq!(
        prompt::get(&recovered, &seed.id).unwrap().current_version,
        1
    );
    assert_eq!(
        prompt::search(&recovered, SearchQuery::default())
            .unwrap()
            .total,
        2
    );
}

#[test]
fn inspection_leaves_rollback_recovery_to_desktop_and_accepts_a_cold_persist_journal() {
    let root = TempDir::new().unwrap();
    initialize(root.path());
    let data = root.path().join("data");
    let db = data.join(data_path::DATABASE_FILE_NAME);
    let journal = data.join("prompthub.db-journal");
    let writer = Connection::open(&db).unwrap();
    writer
        .execute_batch(
            "PRAGMA journal_mode=PERSIST;
             PRAGMA synchronous=FULL;
             CREATE TABLE spill_fixture(value INTEGER);
             INSERT INTO spill_fixture VALUES(1);
             BEGIN IMMEDIATE;
             UPDATE spill_fixture SET value=2;",
        )
        .unwrap();
    writer.cache_flush().unwrap();
    let crashed = TempDir::new().unwrap();
    let crashed_data = crashed.path().join("data");
    fs::create_dir(&crashed_data).unwrap();
    let crashed_db = crashed_data.join("prompthub.db");
    let crashed_journal = crashed_data.join("prompthub.db-journal");
    fs::copy(&db, &crashed_db).unwrap();
    fs::copy(&journal, &crashed_journal).unwrap();
    let before_db = fs::read(&crashed_db).unwrap();
    let before_journal = fs::read(&crashed_journal).unwrap();
    assert_ne!(before_journal[0], 0);
    let (code, result) = invoke(crashed.path(), &request("status", json!({})));
    assert_eq!(code, 1, "{result}");
    assert_eq!(result["error"]["code"], "VALIDATION");
    assert_eq!(fs::read(crashed_db).unwrap(), before_db);
    assert_eq!(fs::read(crashed_journal).unwrap(), before_journal);

    writer.execute_batch("ROLLBACK").unwrap();
    drop(writer);
    let cold = fs::read(&journal).unwrap();
    assert_eq!(cold[0], 0);
    let (code, result) = invoke(root.path(), &request("status", json!({})));
    assert_eq!(code, 0, "{result}");
    assert_eq!(fs::read(journal).unwrap(), cold);
}

#[test]
fn offline_create_is_visible_in_the_selected_desktop_store_with_history_references_and_search() {
    const BODY: &str = "  请检查 \"{{text}}\"。\n@@Target\nSearchFixture  ";
    for use_custom in [false, true] {
        let root = TempDir::new().unwrap();
        let other = TempDir::new().unwrap();
        initialize(root.path());
        initialize(other.path());
        let (selected, unselected) = if use_custom {
            select(root.path(), &other.path().join("data"));
            (other.path(), root.path())
        } else {
            (root.path(), other.path())
        };
        let paths = data_path::resolve_runtime_paths(selected);
        let desktop = Connection::open_with_flags(
            data_path::database_path(&paths),
            OpenFlags::SQLITE_OPEN_READ_WRITE,
        )
        .unwrap();
        let target = prompt::create(
            &desktop,
            prompt::PromptCreate {
                title: "Target".into(),
                user_prompt: "reference target".into(),
                ..Default::default()
            },
        )
        .unwrap();
        drop(desktop);
        let (code, receipt) = invoke(
            root.path(),
            &request(
                "create",
                json!({
                    "title": "中文标题", "userPrompt": BODY, "systemPrompt": "系统\n规则",
                    "tags": [" 写作 ", "", "审校", "写作", "审"]
                }),
            ),
        );
        assert_eq!(code, 0, "{receipt}");
        let id = receipt["data"]["id"].as_str().unwrap();
        assert!(uuid::Uuid::parse_str(id).is_ok());
        assert_eq!(
            receipt,
            json!({"ok": true, "data": {
                "id": id, "currentVersion": 1, "tags": ["写作","审校","审"],
                "agents": [], "models": []
            }})
        );
        let db = read_store(&paths.data);
        let saved = prompt::get(&db, id).unwrap();
        assert_eq!(saved.title, "中文标题");
        assert_eq!(saved.user_prompt, BODY);
        assert_eq!(saved.system_prompt.as_deref(), Some("系统\n规则"));
        assert_eq!(saved.prompt_type, PromptType::Text);
        assert!(!saved.is_private);
        let versions = version::list(&db, id).unwrap();
        assert_eq!(versions.len(), 1);
        assert_eq!(versions[0].version, 1);
        assert_eq!(versions[0].user_prompt, BODY);
        assert_eq!(versions[0].tags, ["写作", "审校", "审"]);
        let refs = reference::list(&db, id).unwrap();
        assert_eq!(
            refs.outgoing[0].target_prompt_id.as_deref(),
            Some(target.id.as_str())
        );
        let hits = prompt::search(
            &db,
            SearchQuery {
                keyword: Some("SearchFixture".into()),
                tags: Some(vec!["写作".into()]),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(hits.total, 1);
        assert_eq!(hits.items[0].id, id);
        assert_eq!(
            prompt::search(
                &read_store(&unselected.join("data")),
                SearchQuery::default()
            )
            .unwrap()
            .total,
            0
        );
    }
}

#[test]
fn errors_do_not_echo_prompt_content_or_change_prompt_history() {
    let root = TempDir::new().unwrap();
    initialize(root.path());
    let secret = "redacted-body-fixture";
    let cases = [
        request("create", json!({"userPrompt":secret})),
        request("create", json!({"title":secret,"userPrompt":" \n"})),
        request(
            "create",
            json!({"title":"x","userPrompt":secret,"isPrivate":true}),
        ),
        request(
            "create",
            json!({"title":"x","userPrompt":secret,"tags":[1]}),
        ),
        request(
            "create",
            json!({"title":secret,"userPrompt":secret,"databasePath":secret}),
        ),
        request("status", json!({"appDataRoot":secret})),
        request(secret, json!({})),
        request("tags.set", json!({"id":secret,"tags":[]})),
        request("status", json!([])),
        json!({"protocolVersion":1,"action":"status","input":{},"root":secret}),
    ];
    for wire in cases {
        let (code, result) = invoke(root.path(), &wire);
        assert_eq!(code, 1, "{result}");
        assert_eq!(result["error"]["code"], "VALIDATION");
        assert!(!result.to_string().contains(secret));
    }
    for bytes in [&[0xff, 0xfe][..], &b"{} {}"[..]] {
        let (code, result) = invoke_bytes(root.path(), bytes);
        assert_eq!(code, 1);
        assert_eq!(result["ok"], false);
    }
    let db = read_store(&root.path().join("data"));
    let count: i64 = db
        .query_row(
            "SELECT (SELECT count(*) FROM prompts)+(SELECT count(*) FROM prompt_versions)",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(count, 0);
}

#[test]
fn loss_of_write_receipt_signals_unknown_outcome_and_commits_only_once() {
    let root = TempDir::new().unwrap();
    initialize(root.path());
    let mut child = helper(root.path());
    drop(child.stdout.take());
    child
        .stdin
        .take()
        .unwrap()
        .write_all(
            &serde_json::to_vec(&request(
                "create",
                json!({
                    "title":"Lost receipt", "userPrompt":"synthetic"
                }),
            ))
            .unwrap(),
        )
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stderr.is_empty());
    let db = read_store(&root.path().join("data"));
    let page = prompt::search(&db, SearchQuery::default()).unwrap();
    assert_eq!(page.total, 1);
    assert_eq!(version::list(&db, &page.items[0].id).unwrap().len(), 1);
}

#[test]
fn a_bad_pointer_or_absent_target_never_falls_back_or_initializes_a_database() {
    let root = TempDir::new().unwrap();
    initialize(root.path());
    let missing = root.path().join("absent-target");
    for pointer in [
        b"not json".to_vec(),
        serde_json::to_vec(&json!({"dataPath": "relative", "updatedAt":"now"})).unwrap(),
        serde_json::to_vec(&json!({"dataPath": missing, "updatedAt":"now"})).unwrap(),
    ] {
        fs::write(data_path::bootstrap_config_path(root.path()), pointer).unwrap();
        let (code, result) = invoke(
            root.path(),
            &request(
                "create",
                json!({"title":"fixture", "userPrompt":"synthetic"}),
            ),
        );
        assert_eq!(code, 1);
        assert!(result["error"]["message"]
            .as_str()
            .unwrap()
            .contains("Desktop"));
        assert!(!missing.exists());
        assert_eq!(
            prompt::search(
                &read_store(&root.path().join("data")),
                SearchQuery::default()
            )
            .unwrap()
            .total,
            0
        );
    }
    let empty = TempDir::new().unwrap();
    let (code, _) = invoke(empty.path(), &request("status", json!({})));
    assert_eq!(code, 1);
    assert!(!empty.path().join("data").exists());
}

#[test]
fn incomplete_foreign_future_and_readonly_databases_are_rejected_without_repair() {
    for fault in [
        "foreign",
        "future",
        "prompt_versions",
        "prompts_fts",
        "prompt_references",
        "malformed-references",
        "fts-trigger",
        "noop-fts-trigger",
        "readonly",
        "corrupt",
    ] {
        let root = TempDir::new().unwrap();
        initialize(root.path());
        let db = root.path().join("data").join(data_path::DATABASE_FILE_NAME);
        let original_permissions = fs::metadata(&db).unwrap().permissions();
        if fault == "foreign" || fault == "corrupt" {
            fs::remove_file(&db).unwrap();
        }
        match fault {
            "foreign" => Connection::open(&db)
                .unwrap()
                .execute_batch("CREATE TABLE external_store (id INTEGER)")
                .unwrap(),
            "corrupt" => fs::write(&db, b"synthetic corrupt database").unwrap(),
            "future" => Connection::open(&db)
                .unwrap()
                .pragma_update(None, "user_version", 9999)
                .unwrap(),
            "readonly" => {
                let mut permissions = fs::metadata(&db).unwrap().permissions();
                permissions.set_readonly(true);
                fs::set_permissions(&db, permissions).unwrap();
            }
            "fts-trigger" => Connection::open(&db)
                .unwrap()
                .execute_batch("DROP TRIGGER prompts_ai")
                .unwrap(),
            "noop-fts-trigger" => Connection::open(&db)
                .unwrap()
                .execute_batch(
                    "DROP TRIGGER prompts_ai;
                     CREATE TRIGGER prompts_ai AFTER INSERT ON prompts BEGIN SELECT 1; END;",
                )
                .unwrap(),
            "malformed-references" => Connection::open(&db).unwrap()
                .execute_batch("DROP TABLE prompt_references; CREATE TABLE prompt_references (source_prompt_id TEXT)")
                .unwrap(),
            table => Connection::open(&db)
                .unwrap()
                .execute_batch(&format!("DROP TABLE {table}"))
                .unwrap(),
        }
        let before = fs::read(&db).unwrap();
        let (code, result) = invoke(
            root.path(),
            &request(
                "create",
                json!({"title":"fixture", "userPrompt":"synthetic"}),
            ),
        );
        assert_eq!(code, 1, "{fault}: {result}");
        assert!(
            result["error"]["message"]
                .as_str()
                .unwrap()
                .contains("Desktop"),
            "{fault}: {result}"
        );
        assert_eq!(fs::read(&db).unwrap(), before);
        assert_eq!(fs::read_dir(root.path().join("backup")).unwrap().count(), 0);
        fs::set_permissions(db, original_permissions).unwrap();
    }
}

#[test]
fn offline_operations_leave_desktop_evaluation_recovery_to_the_next_startup() {
    let root = TempDir::new().unwrap();
    initialize(root.path());
    let data = root.path().join("data");
    let db = Connection::open(data.join(data_path::DATABASE_FILE_NAME)).unwrap();
    let prompt = prompt::create(
        &db,
        prompt::PromptCreate {
            title: "Seed".into(),
            user_prompt: "seed".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let revision = &version::list(&db, &prompt.id).unwrap()[0].id;
    db.execute(
        "INSERT INTO prompt_runs (id,prompt_revision_id,profile_revision_id,status,started_at)
                VALUES ('fixture',?1,'profile','running',0)",
        [revision],
    )
    .unwrap();
    drop(db);
    let (code, result) = invoke(
        root.path(),
        &request("create", json!({"title":"probe","userPrompt":"synthetic"})),
    );
    assert_eq!(code, 0, "{result}");
    let status: String = read_store(&data)
        .query_row(
            "SELECT status FROM prompt_runs WHERE id='fixture'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(status, "running");
}

#[test]
fn offline_helper_isolates_trashed_prompts_and_checks_active_docsize() {
    let root = TempDir::new().unwrap();
    initialize(root.path());
    let data = root.path().join("data");
    let db = data.join(data_path::DATABASE_FILE_NAME);
    let conn = Connection::open(&db).unwrap();
    let active = prompt::create(
        &conn,
        prompt::PromptCreate {
            title: "LiveHelper".into(),
            user_prompt: "active token".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let trashed = prompt::create(
        &conn,
        prompt::PromptCreate {
            title: "TrashedHelper".into(),
            user_prompt: "hidden token".into(),
            ..Default::default()
        },
    )
    .unwrap();
    prompt::move_to_trash(&conn, &trashed.id, true).unwrap();
    drop(conn);

    let (code, found) = invoke(root.path(), &request("search", json!({})));
    assert_eq!(code, 0, "{found}");
    assert_eq!(found["data"]["total"], 1);
    assert_eq!(found["data"]["items"][0]["id"], active.id);

    let (code, missing) = invoke(root.path(), &request("get", json!({"id": trashed.id})));
    assert_eq!(code, 1, "{missing}");
    assert_eq!(missing["error"]["code"], "NOT_FOUND");

    let (code, add_err) = invoke(
        root.path(),
        &request("tags.add", json!({"id": trashed.id, "tags": ["x"]})),
    );
    assert_eq!(code, 1, "{add_err}");
    assert_eq!(add_err["error"]["code"], "NOT_FOUND");

    let (code, set_err) = invoke(
        root.path(),
        &request(
            "tags.set",
            json!({"id": trashed.id, "tags": ["x"], "expectedVersion": trashed.current_version}),
        ),
    );
    assert_eq!(code, 1, "{set_err}");
    assert_eq!(set_err["error"]["code"], "NOT_FOUND");

    // A stale docsize row counting the trashed prompt must fail preflight.
    let conn = Connection::open(&db).unwrap();
    conn.execute_batch(
        "INSERT INTO prompts_fts(rowid, title, description, system_prompt, user_prompt, tags, agents, models)
         SELECT rowid, title, description, system_prompt, user_prompt, tags, agents, models
         FROM prompts WHERE deleted_at IS NOT NULL;",
    )
    .unwrap();
    drop(conn);
    let (code, rejected) = invoke(root.path(), &request("search", json!({})));
    assert_eq!(code, 1, "{rejected}");
    assert!(rejected["error"]["message"]
        .as_str()
        .unwrap()
        .contains("Desktop"));
}
