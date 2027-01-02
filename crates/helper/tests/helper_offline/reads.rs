use super::{initialize, invoke, read_store, request};
use prompthub_core::models::PromptMessage;
use prompthub_core::services::{data_path, prompt, reference, version};
use prompthub_core::state::EncryptionState;
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::sync::Mutex;
use tempfile::TempDir;

#[test]
fn offline_search_pages_only_visible_rows_and_get_returns_the_exact_stored_body() {
    let root = TempDir::new().unwrap();
    let base = root.path();
    initialize(base);
    let data = base.join("data");
    let db = Connection::open(data.join(data_path::DATABASE_FILE_NAME)).unwrap();
    let encryption = Mutex::new(EncryptionState::default());
    prompthub_core::services::security::set_initial_master_password(
        &db,
        &encryption,
        "fixture-password",
    )
    .unwrap();
    let body = "  ReadFixture\n{{topic}} @@Target  ";
    let messages = vec![PromptMessage {
        role: "user".into(),
        content: "  @@Target\n{{topic}}  ".into(),
    }];
    let mut ids = vec![String::new(); 5];
    for (index, (title, tags, private)) in [
        ("Duplicate", vec!["写作", "审校"], false),
        ("Private title", vec!["private-only", "写作", "审校"], true),
        ("Duplicate", vec!["写作"], false),
        ("Other private title", vec!["private-only"], true),
        ("Target", vec!["写作", "审校细则"], false),
    ]
    .into_iter()
    .enumerate()
    .rev()
    {
        let item = prompt::create_secure(
            &db,
            &encryption,
            prompt::PromptCreate {
                title: title.into(),
                user_prompt: match (private, title) {
                    (true, _) => "secret body",
                    (_, "Target") => "ReadFixture reference target",
                    _ => body,
                }
                .into(),
                system_prompt: Some("  System\n{{topic}}  ".into()),
                messages: if index == 0 {
                    Some(messages.clone())
                } else {
                    None
                },
                tags: Some(tags.into_iter().map(str::to_owned).collect()),
                is_private: Some(private),
                usage_count: Some(7),
                ..Default::default()
            },
        )
        .unwrap();
        // Fixed times make the private records occupy slots two and four before scoping.
        db.execute(
            "UPDATE prompts SET updated_at = ? WHERE id = ?",
            params![100 - index as i64, item.id],
        )
        .unwrap();
        ids[index] = item.id;
    }
    assert_eq!(
        reference::list(&db, &ids[0]).unwrap().outgoing[0]
            .target_prompt_id
            .as_ref(),
        Some(&ids[4])
    );
    drop(db);
    let search = |input| {
        let (code, response) = invoke(base, &request("search", input));
        assert_eq!(code, 0, "{response}");
        response["data"].clone()
    };
    let first = search(json!({"limit": 2}));
    let second = search(json!({"limit": 2, "offset": 2}));
    assert_eq!(
        first,
        json!({"items":[
        {"id":ids[0],"title":"Duplicate","tags":["写作","审校"],"agents":[],"models":[],"currentVersion":1},
        {"id":ids[2],"title":"Duplicate","tags":["写作"],"agents":[],"models":[],"currentVersion":1}
    ],"total":3,"limit":2,"offset":0,"hasMore":true})
    );
    assert_eq!(
        second,
        json!({"items":[
        {"id":ids[4],"title":"Target","tags":["写作","审校细则"],"agents":[],"models":[],"currentVersion":1}
    ],"total":3,"limit":2,"offset":2,"hasMore":false})
    );
    let intersection = search(json!({"keyword":"readfixture","tags":["写作","审校"],"limit":101}));
    assert_eq!(
        intersection,
        json!({"items":[first["items"][0]],"total":1,"limit":100,"offset":0,"hasMore":false})
    );
    for filter in [
        json!({"keyword":"absent"}),
        json!({"tags":["private-only"]}),
        json!({"tags":["细则"]}),
    ] {
        assert_eq!(
            search(filter),
            json!({"items":[],"total":0,"limit":50,"offset":0,"hasMore":false})
        );
    }
    let missing = invoke(base, &request("get", json!({"id":"missing"})));
    assert_eq!(missing.0, 1);
    assert_eq!(missing.1["error"]["code"], "NOT_FOUND");
    assert_eq!(invoke(base, &request("get", json!({"id":ids[1]}))), missing);
    assert!(!missing.1.to_string().contains("Private title"));
    assert!(!missing.1.to_string().contains("private-only"));
    assert!(!missing.1.to_string().contains("secret body"));
    for i in [0, 2] {
        let stored_messages = if i == 0 {
            json!(messages)
        } else {
            Value::Array(vec![])
        };
        assert_eq!(
            invoke(base, &request("get", json!({"id":ids[i]}))),
            (
                0,
                json!({"ok":true,"data":{
                    "id":ids[i],"title":"Duplicate","promptType":"text","systemPrompt":"  System\n{{topic}}  ",
                    "userPrompt":body,"messages":stored_messages,"tags":first["items"][i / 2]["tags"],
                    "agents":[],"models":[],"currentVersion":1
                }})
            )
        );
    }
    let db = read_store(&data);
    for id in &ids {
        assert_eq!(prompt::get(&db, id).unwrap().usage_count, 7);
        assert_eq!(version::list(&db, id).unwrap().len(), 1);
    }
}
