use std::io::Write;
use std::sync::Mutex;

use prompthub_core::models::SearchQuery;
use prompthub_core::services::{data_path, folder, prompt, reference, security, version};
use prompthub_core::state::EncryptionState;
use rusqlite::Connection;
use serde_json::{json, Value};
use tempfile::TempDir;

use super::{helper, initialize, invoke, read_store, request};

fn receipt(
    id: &str,
    version: i64,
    tags: &[&str],
    agents: &[&str],
    models: &[&str],
) -> (i32, Value) {
    (
        0,
        json!({
            "ok": true,
            "data": {
                "id": id,
                "currentVersion": version,
                "tags": tags,
                "agents": agents,
                "models": models
            }
        }),
    )
}

#[test]
fn offline_create_and_search_classification_filters_and_legacy_requests_work() {
    let root = TempDir::new().unwrap();
    let base = root.path();
    initialize(base);
    let data = base.join("data");

    // Legacy create omitting agents/models keeps working and returns empty arrays.
    let (code, legacy) = invoke(
        base,
        &request(
            "create",
            json!({
                "title": "Legacy Prompt",
                "userPrompt": "legacy body",
                "tags": ["legacy"]
            }),
        ),
    );
    assert_eq!(code, 0, "{legacy}");
    let legacy_id = legacy["data"]["id"].as_str().unwrap().to_owned();
    assert_eq!(
        (code, legacy),
        receipt(&legacy_id, 1, &["legacy"], &[], &[])
    );

    // Create with agents/models normalizes whitespace, case-insensitive duplicates, and preset casing.
    let (code, created) = invoke(
        base,
        &request(
            "create",
            json!({
                "title": "Classified Prompt",
                "userPrompt": "classified body",
                "tags": ["dev"],
                "agents": [" codex ", "", "CODEX", "MyBot", "mybot", "   "],
                "models": [" gpt-5.4 ", "GPT-5.4", "Local-Qwen", "local-qwen"]
            }),
        ),
    );
    assert_eq!(code, 0, "{created}");
    let classified_id = created["data"]["id"].as_str().unwrap().to_owned();
    assert_eq!(
        (code, created),
        receipt(
            &classified_id,
            1,
            &["dev"],
            &["Codex", "MyBot"],
            &["GPT-5.4", "Local-Qwen"],
        )
    );

    // Create with only agents (models unassigned) and another with Claude Code.
    let (code, codex_only) = invoke(
        base,
        &request(
            "create",
            json!({
                "title": "Codex No Model",
                "userPrompt": "codex only",
                "tags": ["dev"],
                "agents": ["Codex"]
            }),
        ),
    );
    assert_eq!(code, 0, "{codex_only}");
    let codex_only_id = codex_only["data"]["id"].as_str().unwrap().to_owned();

    let (code, claude_prompt) = invoke(
        base,
        &request(
            "create",
            json!({
                "title": "Claude Helper",
                "userPrompt": "claude body",
                "tags": ["dev"],
                "agents": ["claude code"],
                "models": ["claude opus 4.6"]
            }),
        ),
    );
    assert_eq!(code, 0, "{claude_prompt}");
    let claude_id = claude_prompt["data"]["id"].as_str().unwrap().to_owned();

    // Seed private and trashed prompts with matching classification to ensure isolation.
    let db = Connection::open(data.join(data_path::DATABASE_FILE_NAME)).unwrap();
    let encryption = Mutex::new(EncryptionState::default());
    security::set_initial_master_password(&db, &encryption, "fixture-password").unwrap();
    let private = prompt::create_secure(
        &db,
        &encryption,
        prompt::PromptCreate {
            title: "Private Codex".into(),
            user_prompt: "secret".into(),
            tags: Some(vec!["dev".into()]),
            agents: Some(vec!["Codex".into()]),
            models: Some(vec!["GPT-5.4".into()]),
            is_private: Some(true),
            ..Default::default()
        },
    )
    .unwrap();
    let private_unassigned = prompt::create_secure(
        &db,
        &encryption,
        prompt::PromptCreate {
            title: "Private Unassigned".into(),
            user_prompt: "secret-2".into(),
            is_private: Some(true),
            ..Default::default()
        },
    )
    .unwrap();
    let trashed = prompt::create(
        &db,
        prompt::PromptCreate {
            title: "Trashed Codex".into(),
            user_prompt: "trashed".into(),
            tags: Some(vec!["dev".into()]),
            agents: Some(vec!["Codex".into()]),
            models: Some(vec!["GPT-5.4".into()]),
            ..Default::default()
        },
    )
    .unwrap();
    prompt::move_to_trash(&db, &trashed.id, true).unwrap();
    let trashed_unassigned = prompt::create(
        &db,
        prompt::PromptCreate {
            title: "Trashed Unassigned".into(),
            user_prompt: "trashed-2".into(),
            ..Default::default()
        },
    )
    .unwrap();
    prompt::move_to_trash(&db, &trashed_unassigned.id, true).unwrap();

    // Deterministic ordering for paging assertions.
    for (ts, id) in [
        (400_i64, classified_id.as_str()),
        (300, codex_only_id.as_str()),
        (200, claude_id.as_str()),
        (100, legacy_id.as_str()),
        (500, private.id.as_str()),
        (450, trashed.id.as_str()),
        (350, private_unassigned.id.as_str()),
        (250, trashed_unassigned.id.as_str()),
    ] {
        db.execute("UPDATE prompts SET updated_at = ?1 WHERE id = ?2", (ts, id))
            .unwrap();
    }
    drop(db);

    // Within-dimension OR on agents + paging excludes private/trashed before total/offset.
    let (code, page1) = invoke(
        base,
        &request(
            "search",
            json!({
                "agents": ["CODEX", "claude code"],
                "tags": ["dev"],
                "limit": 2,
                "offset": 0
            }),
        ),
    );
    assert_eq!(code, 0, "{page1}");
    assert_eq!(page1["data"]["total"], 3);
    assert_eq!(page1["data"]["hasMore"], true);
    assert_eq!(
        page1["data"]["items"],
        json!([
            {
                "id": classified_id,
                "title": "Classified Prompt",
                "tags": ["dev"],
                "agents": ["Codex", "MyBot"],
                "models": ["GPT-5.4", "Local-Qwen"],
                "currentVersion": 1
            },
            {
                "id": codex_only_id,
                "title": "Codex No Model",
                "tags": ["dev"],
                "agents": ["Codex"],
                "models": [],
                "currentVersion": 1
            }
        ])
    );

    let (code, page2) = invoke(
        base,
        &request(
            "search",
            json!({
                "agents": ["CODEX", "claude code"],
                "tags": ["dev"],
                "limit": 2,
                "offset": 2
            }),
        ),
    );
    assert_eq!(code, 0, "{page2}");
    assert_eq!(page2["data"]["total"], 3);
    assert_eq!(page2["data"]["hasMore"], false);
    assert_eq!(page2["data"]["items"][0]["id"], claude_id);
    assert_eq!(page2["data"]["items"][0]["agents"], json!(["Claude Code"]));
    assert_eq!(
        page2["data"]["items"][0]["models"],
        json!(["Claude Opus 4.6"])
    );

    // Cross-dimension AND: agents + models.
    let (code, and_hit) = invoke(
        base,
        &request(
            "search",
            json!({
                "agents": ["mybot"],
                "models": ["LOCAL-QWEN", "DeepSeek R1"]
            }),
        ),
    );
    assert_eq!(code, 0, "{and_hit}");
    assert_eq!(and_hit["data"]["total"], 1);
    assert_eq!(and_hit["data"]["items"][0]["id"], classified_id);

    // Cross-dimension AND: specific agents + unassignedModels.
    let (code, cross_unassigned) = invoke(
        base,
        &request(
            "search",
            json!({
                "agents": ["codex"],
                "unassignedModels": true
            }),
        ),
    );
    assert_eq!(code, 0, "{cross_unassigned}");
    assert_eq!(cross_unassigned["data"]["total"], 1);
    assert_eq!(cross_unassigned["data"]["items"][0]["id"], codex_only_id);

    // Unassigned agents returns only active non-private legacy prompt.
    let (code, unassigned_agents) =
        invoke(base, &request("search", json!({"unassignedAgents": true})));
    assert_eq!(code, 0, "{unassigned_agents}");
    assert_eq!(unassigned_agents["data"]["total"], 1);
    assert_eq!(unassigned_agents["data"]["items"][0]["id"], legacy_id);

    // Per-dimension mutual exclusion returns VALIDATION.
    for invalid in [
        request(
            "search",
            json!({"agents": ["Codex"], "unassignedAgents": true}),
        ),
        request(
            "search",
            json!({"models": ["GPT-5.4"], "unassignedModels": true}),
        ),
        request(
            "create",
            json!({"title": "NullAgents", "userPrompt": "body", "agents": null}),
        ),
        request(
            "create",
            json!({"title": "NullModels", "userPrompt": "body", "models": null}),
        ),
    ] {
        let (code, err) = invoke(base, &invalid);
        assert_eq!(code, 1, "{invalid}: {err}");
        assert_eq!(err["error"]["code"], "VALIDATION", "{invalid}: {err}");
    }

    // get returns agents and models without mutating usage or history.
    let (code, fetched) = invoke(base, &request("get", json!({"id": classified_id})));
    assert_eq!(code, 0, "{fetched}");
    assert_eq!(fetched["data"]["agents"], json!(["Codex", "MyBot"]));
    assert_eq!(fetched["data"]["models"], json!(["GPT-5.4", "Local-Qwen"]));
    let db = read_store(&data);
    assert_eq!(prompt::get(&db, &classified_id).unwrap().usage_count, 0);
    assert_eq!(version::list(&db, &classified_id).unwrap().len(), 1);
}

#[test]
fn offline_classification_edits_support_tri_state_semantics_revisions_and_fts_sync() {
    let root = TempDir::new().unwrap();
    let base = root.path();
    initialize(base);
    let db = Connection::open(base.join("data").join(data_path::DATABASE_FILE_NAME)).unwrap();
    let anchor = prompt::create(
        &db,
        prompt::PromptCreate {
            title: "Anchor".into(),
            user_prompt: "anchor".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let folder = folder::create(
        &db,
        folder::CreateFolderInput {
            name: "Shelf".into(),
            parent_id: None,
            icon: None,
        },
    )
    .unwrap();
    let target = prompt::create(
        &db,
        prompt::PromptCreate {
            title: "Draft".into(),
            user_prompt: "@@Anchor".into(),
            system_prompt: Some("Fixture".into()),
            tags: Some(vec!["写作".into()]),
            agents: Some(vec!["CustomBot".into()]),
            models: Some(vec!["GPT-5.4".into()]),
            folder_id: Some(folder.id),
            usage_count: Some(5),
            ..Default::default()
        },
    )
    .unwrap();
    let id = &target.id;
    let references = reference::list(&db, id).unwrap();
    let initial = version::list(&db, id).unwrap().remove(0);

    // classification.add: agents-only appends normalized values, preserves custom casing and models.
    let add_agents = request(
        "classification.add",
        json!({"id": id, "agents": [" custombot ", "codex", "", "CODEX", "Cursor"]}),
    );
    for _ in 0..2 {
        assert_eq!(
            invoke(base, &add_agents),
            receipt(
                id,
                2,
                &["写作"],
                &["CustomBot", "Codex", "Cursor"],
                &["GPT-5.4"],
            )
        );
    }

    // classification.add: models-only appends normalized values and preserves agents.
    let add_models = request(
        "classification.add",
        json!({"id": id, "models": ["gpt-5.4", "deepseek r1", "LocalModel"]}),
    );
    assert_eq!(
        invoke(base, &add_models),
        receipt(
            id,
            3,
            &["写作"],
            &["CustomBot", "Codex", "Cursor"],
            &["GPT-5.4", "DeepSeek R1", "LocalModel"],
        )
    );

    // classification.add: empty array on one dimension is a no-op (no revision bump).
    assert_eq!(
        invoke(
            base,
            &request("classification.add", json!({"id": id, "agents": []}))
        ),
        receipt(
            id,
            3,
            &["写作"],
            &["CustomBot", "Codex", "Cursor"],
            &["GPT-5.4", "DeepSeek R1", "LocalModel"],
        )
    );

    // classification.add: both dimensions in one request produce ONE revision snapshot.
    assert_eq!(
        invoke(
            base,
            &request(
                "classification.add",
                json!({
                    "id": id,
                    "agents": ["claude code"],
                    "models": ["claude opus 4.6"]
                }),
            ),
        ),
        receipt(
            id,
            4,
            &["写作"],
            &["CustomBot", "Codex", "Cursor", "Claude Code"],
            &["GPT-5.4", "DeepSeek R1", "LocalModel", "Claude Opus 4.6"],
        )
    );

    // FTS5 keyword search reflects newly added agent/model names immediately.
    let fts_hit = prompt::search(
        &db,
        SearchQuery {
            keyword: Some("LocalModel".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(fts_hit.total, 1);
    assert_eq!(fts_hit.items[0].id, *id);

    // classification.set: partial single-dimension replacement (models omitted -> preserved).
    assert_eq!(
        invoke(
            base,
            &request(
                "classification.set",
                json!({
                    "id": id,
                    "agents": ["  cursor ", "CODEX", "Cursor"],
                    "expectedVersion": 4
                }),
            ),
        ),
        receipt(
            id,
            5,
            &["写作"],
            &["Cursor", "Codex"],
            &["GPT-5.4", "DeepSeek R1", "LocalModel", "Claude Opus 4.6"],
        )
    );

    // classification.set: exact normalized no-op preserves version; stale version returns CONFLICT.
    assert_eq!(
        invoke(
            base,
            &request(
                "classification.set",
                json!({
                    "id": id,
                    "agents": ["cursor", "codex"],
                    "expectedVersion": 5
                }),
            ),
        ),
        receipt(
            id,
            5,
            &["写作"],
            &["Cursor", "Codex"],
            &["GPT-5.4", "DeepSeek R1", "LocalModel", "Claude Opus 4.6"],
        )
    );
    let (code, stale) = invoke(
        base,
        &request(
            "classification.set",
            json!({
                "id": id,
                "agents": ["Cursor", "Codex"],
                "expectedVersion": 4
            }),
        ),
    );
    assert_eq!(code, 1);
    assert_eq!(stale["error"]["code"], "CONFLICT");

    // classification.set: explicit [] clears models while omitted agents stay preserved!
    assert_eq!(
        invoke(
            base,
            &request(
                "classification.set",
                json!({
                    "id": id,
                    "models": [],
                    "expectedVersion": 5
                }),
            ),
        ),
        receipt(id, 6, &["写作"], &["Cursor", "Codex"], &[])
    );

    // FTS5 no longer matches cleared LocalModel.
    assert_eq!(
        prompt::search(
            &db,
            SearchQuery {
                keyword: Some("LocalModel".into()),
                ..Default::default()
            },
        )
        .unwrap()
        .total,
        0
    );

    // classification.set: clearing an already-empty dimension is a no-op.
    assert_eq!(
        invoke(
            base,
            &request(
                "classification.set",
                json!({"id": id, "models": [], "expectedVersion": 6}),
            ),
        ),
        receipt(id, 6, &["写作"], &["Cursor", "Codex"], &[])
    );

    // classification.set: explicit [] clears agents while setting models in one revision.
    assert_eq!(
        invoke(
            base,
            &request(
                "classification.set",
                json!({
                    "id": id,
                    "agents": [],
                    "models": ["gemini 2.5 pro"],
                    "expectedVersion": 6
                }),
            ),
        ),
        receipt(id, 7, &["写作"], &[], &["Gemini 2.5 Pro"])
    );

    // Validation rejections: null, omitting both dimensions, missing expectedVersion, extra fields.
    let secret = "redacted-classification-secret";
    for bad in [
        request("classification.add", json!({"id": id})),
        request("classification.add", json!({"id": id, "agents": null})),
        request("classification.add", json!({"id": id, "models": null})),
        request(
            "classification.add",
            json!({"id": id, "agents": ["Codex"], "models": null}),
        ),
        request(
            "classification.add",
            json!({"id": id, "agents": ["Codex"], "expectedVersion": 7}),
        ),
        request("classification.add", json!({"id": id, "agents": [123]})),
        request(
            "classification.set",
            json!({"id": id, "expectedVersion": 7}),
        ),
        request(
            "classification.set",
            json!({"id": id, "agents": null, "expectedVersion": 7}),
        ),
        request(
            "classification.set",
            json!({"id": id, "models": null, "expectedVersion": 7}),
        ),
        request(
            "classification.set",
            json!({"id": id, "agents": [], "models": null, "expectedVersion": 7}),
        ),
        request(
            "classification.set",
            json!({"id": id, "agents": ["Codex"], "models": null, "expectedVersion": 7}),
        ),
        request("classification.set", json!({"id": id, "agents": ["Codex"]})),
        request(
            "classification.set",
            json!({"id": secret, "agents": [secret], "models": null, "expectedVersion": 7}),
        ),
    ] {
        let (code, err) = invoke(base, &bad);
        assert_eq!(code, 1, "{bad}: {err}");
        assert_eq!(err["error"]["code"], "VALIDATION", "{bad}: {err}");
        assert!(!err.to_string().contains(secret));
    }

    // All unrelated fields, references, other prompt, and exact revision history preserved.
    let saved = prompt::get(&db, id).unwrap();
    assert_eq!(saved.user_prompt, target.user_prompt);
    assert_eq!(saved.system_prompt, target.system_prompt);
    assert_eq!(saved.tags, ["写作"]);
    assert_eq!(saved.agents, Vec::<String>::new());
    assert_eq!(saved.models, ["Gemini 2.5 Pro"]);
    assert_eq!(saved.folder_id, target.folder_id);
    assert_eq!(saved.usage_count, 5);
    assert_eq!(saved.current_version, 7);
    assert_eq!(reference::list(&db, id).unwrap(), references);
    assert_eq!(prompt::get(&db, &anchor.id).unwrap(), anchor);

    let history = version::list(&db, id).unwrap();
    assert_eq!(history.len(), 7);
    assert_eq!(history[0], initial);
    assert_eq!(history[1].agents, ["CustomBot", "Codex", "Cursor"]);
    assert_eq!(history[1].models, ["GPT-5.4"]);
    assert_eq!(history[2].models, ["GPT-5.4", "DeepSeek R1", "LocalModel"]);
    assert_eq!(
        history[3].agents,
        ["CustomBot", "Codex", "Cursor", "Claude Code"]
    );
    assert_eq!(
        history[3].models,
        ["GPT-5.4", "DeepSeek R1", "LocalModel", "Claude Opus 4.6"]
    );
    assert_eq!(history[4].agents, ["Cursor", "Codex"]);
    assert_eq!(history[5].agents, ["Cursor", "Codex"]);
    assert!(history[5].models.is_empty());
    assert!(history[6].agents.is_empty());
    assert_eq!(history[6].models, ["Gemini 2.5 Pro"]);
}

#[test]
fn offline_classification_edits_hide_private_and_trashed_and_rollback_on_snapshot_failure() {
    let root = TempDir::new().unwrap();
    let base = root.path();
    initialize(base);
    let db = Connection::open(base.join("data").join(data_path::DATABASE_FILE_NAME)).unwrap();
    let unlocked = Mutex::new(EncryptionState::default());
    security::set_initial_master_password(&db, &unlocked, "fixture-password").unwrap();

    let public = prompt::create(
        &db,
        prompt::PromptCreate {
            title: "Public".into(),
            user_prompt: "body".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let private = prompt::create_secure(
        &db,
        &unlocked,
        prompt::PromptCreate {
            title: "Private".into(),
            user_prompt: "secret-body".into(),
            agents: Some(vec!["Codex".into()]),
            is_private: Some(true),
            ..Default::default()
        },
    )
    .unwrap();
    let trashed = prompt::create(
        &db,
        prompt::PromptCreate {
            title: "Trashed".into(),
            user_prompt: "trashed-body".into(),
            agents: Some(vec!["Codex".into()]),
            ..Default::default()
        },
    )
    .unwrap();
    prompt::move_to_trash(&db, &trashed.id, true).unwrap();

    for action in ["classification.add", "classification.set"] {
        let make_req = |id: &str| {
            let mut input = json!({"id": id, "agents": ["Cursor"]});
            if action == "classification.set" {
                input["expectedVersion"] = json!(1);
            }
            request(action, input)
        };
        let missing = invoke(base, &make_req("missing"));
        assert_eq!(missing.0, 1);
        assert_eq!(missing.1["error"]["code"], "NOT_FOUND");
        assert_eq!(invoke(base, &make_req(&private.id)), missing);
        assert_eq!(invoke(base, &make_req(&trashed.id)), missing);
    }

    // Failing revision snapshot rolls back the entire classification mutation atomically.
    let before = prompt::get(&db, &public.id).unwrap();
    let history = version::list(&db, &public.id).unwrap();
    db.execute_batch(
        "CREATE TRIGGER fail_classification_snapshot BEFORE INSERT ON prompt_versions
         BEGIN SELECT RAISE(ABORT, 'sensitive-classification-snapshot'); END;",
    )
    .unwrap();
    let (exit, failure) = invoke(
        base,
        &request(
            "classification.add",
            json!({"id": public.id, "agents": ["Codex"]}),
        ),
    );
    assert_eq!(exit, 1);
    assert_eq!(failure["error"]["code"], "INTERNAL");
    assert!(!failure
        .to_string()
        .contains("sensitive-classification-snapshot"));
    assert_eq!(prompt::get(&db, &public.id).unwrap(), before);
    assert_eq!(version::list(&db, &public.id).unwrap(), history);
}

#[test]
fn loss_of_classification_write_receipt_returns_exit_2_while_reads_and_rejected_mutations_return_exit_1(
) {
    let root = TempDir::new().unwrap();
    let base = root.path();
    initialize(base);
    let data = base.join("data");
    let db = Connection::open(data.join(data_path::DATABASE_FILE_NAME)).unwrap();
    let target = prompt::create(
        &db,
        prompt::PromptCreate {
            title: "Receipt Target".into(),
            user_prompt: "synthetic".into(),
            ..Default::default()
        },
    )
    .unwrap();
    drop(db);

    let run_closed_stdout = |wire: &Value| -> i32 {
        let mut child = helper(base);
        drop(child.stdout.take());
        child
            .stdin
            .take()
            .unwrap()
            .write_all(&serde_json::to_vec(wire).unwrap())
            .unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.stderr.is_empty());
        output.status.code().unwrap()
    };

    // Committed classification.add -> exit 2, committed once.
    assert_eq!(
        run_closed_stdout(&request(
            "classification.add",
            json!({"id": target.id, "agents": ["Codex"]}),
        )),
        2
    );
    let saved = prompt::get(&read_store(&data), &target.id).unwrap();
    assert_eq!(saved.agents, ["Codex"]);
    assert_eq!(saved.current_version, 2);

    // Committed classification.set -> exit 2, committed once.
    assert_eq!(
        run_closed_stdout(&request(
            "classification.set",
            json!({"id": target.id, "models": ["GPT-5.4"], "expectedVersion": 2}),
        )),
        2
    );
    let saved = prompt::get(&read_store(&data), &target.id).unwrap();
    assert_eq!(saved.agents, ["Codex"]);
    assert_eq!(saved.models, ["GPT-5.4"]);
    assert_eq!(saved.current_version, 3);

    // Reads and rejected mutations with broken stdout still return exit 1 and make no write.
    for wire in [
        request("status", json!({})),
        request("search", json!({"agents": ["Codex"]})),
        request("get", json!({"id": target.id})),
        request(
            "classification.set",
            json!({"id": target.id, "agents": [], "expectedVersion": 1}),
        ),
        request(
            "classification.add",
            json!({"id": target.id, "agents": null}),
        ),
        request(
            "classification.add",
            json!({"id": "absent", "agents": ["Cursor"]}),
        ),
    ] {
        assert_eq!(run_closed_stdout(&wire), 1, "{wire}");
    }
    let after = prompt::get(&read_store(&data), &target.id).unwrap();
    assert_eq!(after.current_version, 3);
    assert_eq!(after.agents, ["Codex"]);
    assert_eq!(after.models, ["GPT-5.4"]);
}
