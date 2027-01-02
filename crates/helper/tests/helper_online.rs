//! The console helper talks to the process that owns this isolated desktop store.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;

use prompthub_core::commands::data_path::maintenance::{Action, Preview};
use prompthub_core::commands::startup::{run_startup, state_from_base};
use prompthub_core::commands::sync::sync_backup_create;
use prompthub_core::helper::ipc::DesktopEndpoint;
use prompthub_core::models::SearchQuery;
use prompthub_core::services::{data_path, prompt, version};
use prompthub_core::state::AppState;
use serde_json::{json, Value};
use tempfile::TempDir;

fn invoke(root: &Path, request: &Value) -> (i32, Value) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_prompthub-helper"))
        .env("PROMPTHUB_TEST_APP_DATA_ROOT", root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    serde_json::to_writer(child.stdin.as_mut().unwrap(), request).unwrap();
    child.stdin.take().unwrap().flush().unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(result.stderr.is_empty());
    (
        result.status.code().unwrap(),
        serde_json::from_slice(&result.stdout).unwrap(),
    )
}

#[test]
fn helper_reports_online_while_desktop_owns_library() {
    let root = TempDir::new().unwrap();
    let (_state, _endpoint) = managed_desktop(root.path());
    let sample = fixtures();
    let case = &sample["actions"][0];
    let mut expected = case["response"].clone();
    expected["data"]["mode"] = json!("online");
    expected["data"]["helperVersion"] = json!(env!("CARGO_PKG_VERSION"));
    assert_eq!(invoke(root.path(), &case["request"]), (0, expected));
}

fn fixtures() -> Value {
    serde_json::from_str(include_str!(
        "../../../skills/prompthub/references/protocol-v1.json"
    ))
    .unwrap()
}

fn managed_desktop(root: &Path) -> (Arc<AppState>, DesktopEndpoint) {
    let state = Arc::new(state_from_base(root));
    let endpoint = DesktopEndpoint::start(state.clone()).unwrap();
    run_startup(&state).unwrap();
    (state, endpoint)
}

#[test]
fn standalone_helper_reads_typed_desktop_writes_but_handoff_rejects_changes() {
    use prompthub_core::commands::prompt::{prompt_create, prompt_search, prompt_update};
    use prompthub_core::services::prompt::{PromptCreate, PromptUpdate};

    let root = TempDir::new().unwrap();
    let (state, _endpoint) = managed_desktop(root.path());
    let saved = prompt_create(
        PromptCreate {
            title: "Bilingual fixture".into(),
            user_prompt: "First draft".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let page = prompt_search(
        SearchQuery {
            keyword: Some("Bilingual".into()),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    assert_eq!(page.total, 1);
    assert_eq!(page.items[0].id, saved.id);

    let update = |body: &str| {
        prompt_update(
            saved.id.clone(),
            PromptUpdate {
                user_prompt: Some(body.into()),
                ..Default::default()
            },
            &state,
        )
    };
    update("Second draft").unwrap();
    let get = json!({"protocolVersion":1, "action":"get", "input":{"id":saved.id}});
    let (code, reply) = invoke(root.path(), &get);
    assert_eq!(code, 0);
    assert_eq!(reply["data"]["userPrompt"], "Second draft");

    let handoff = state.begin_handoff(std::time::Duration::ZERO).unwrap();
    assert_eq!(update("Lost write").unwrap_err().code_str(), "CONFLICT");
    drop(handoff);
    assert_eq!(invoke(root.path(), &get), (0, reply));
}

fn verify_library(directory: &Path, id: &str) {
    let db = rusqlite::Connection::open_with_flags(
        directory.join(data_path::DATABASE_FILE_NAME),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let page = prompt::search(&db, SearchQuery::default()).unwrap();
    assert_eq!(page.total, 1);
    assert_eq!(page.items[0].id, id);
    assert_eq!(
        prompt::get(&db, id).unwrap().user_prompt,
        "Draft a {{topic}} outline."
    );
    assert_eq!(version::list(&db, id).unwrap().len(), 1);
}

fn assert_blocked(base: &Path, request: &Value) {
    let (exit, rejected) = invoke(base, request);
    assert_eq!(exit, 1, "{rejected}");
    assert_eq!(rejected["error"]["code"], "CONFLICT");
}

fn migrate(state: &AppState, target: &Path, action: Action) {
    let preview = Preview::path(state, target, action == Action::Overwrite).unwrap();
    assert_eq!(preview.action(), action);
    preview.confirm(state, true).unwrap();
}

#[test]
fn online_writes_share_backup_restore_recovery_and_return_to_default_admission() {
    let root = TempDir::new().unwrap();
    let custom = TempDir::new().unwrap();
    let base = root.path();
    let default = base.join("data");
    let samples = fixtures();
    let case = &samples["actions"][1];
    let create = &case["request"];
    let status = &samples["actions"][0]["request"];
    let id;
    let backup_id;
    {
        let (state, _endpoint) = managed_desktop(base);
        let (exit, response) = invoke(base, create);
        assert_eq!(exit, 0, "{response}");
        id = response["data"]["id"].as_str().unwrap().to_owned();
        let mut receipt = case["response"].clone();
        receipt["data"]["id"] = json!(id);
        assert_eq!(response, receipt);
        backup_id = sync_backup_create(&state).unwrap().id;
        let snapshot = state.paths.backup.join(&backup_id).join("data");
        verify_library(&snapshot, &id);
        for file in std::fs::read_dir(snapshot).unwrap() {
            let name = file.unwrap().file_name();
            assert!(
                !name.to_string_lossy().ends_with(".lock")
                    && !name.to_string_lossy().ends_with(".sock")
            );
        }
        // Hold a real admitted operation while the ordinary migration waits.
        let lease = state.admit(false).unwrap();
        let active = state.clone();
        let path = custom.path().to_owned();
        let moving = std::thread::spawn(move || migrate(&active, &path, Action::Migrate));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while state.access_phase() == prompthub_core::state::AccessPhase::Running {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_blocked(base, create);
        drop(lease);
        moving.join().unwrap();
        assert_blocked(base, create);
        for mut write in [
            samples["actions"][4]["request"].clone(),
            samples["actions"][5]["request"].clone(),
            samples["actions"][6]["request"].clone(),
            samples["actions"][7]["request"].clone(),
        ] {
            write["input"]["id"] = json!(id);
            assert_blocked(base, &write);
        }
        assert_eq!(invoke(base, status).0, 0);
        let search = &samples["actions"][2]["request"];
        let (exit, page) = invoke(base, search);
        assert_eq!(exit, 0, "{page}");
        assert_eq!(page["data"]["items"][0]["id"], id);
        let mut get = samples["actions"][3]["request"].clone();
        get["input"]["id"] = json!(id);
        let (exit, stored) = invoke(base, &get);
        assert_eq!(exit, 0, "{stored}");
        assert_eq!(stored["data"]["userPrompt"], "Draft a {{topic}} outline.");
        verify_library(custom.path(), &id);
        verify_library(&default, &id);
    }
    {
        let (state, _endpoint) = managed_desktop(base);
        assert_eq!(state.paths.data, custom.path().canonicalize().unwrap());
        assert_eq!(invoke(base, create).0, 0);
        Preview::backup(&state, &backup_id, Action::Restore)
            .unwrap()
            .confirm(&state, false)
            .unwrap();
        assert_blocked(base, create);
        verify_library(custom.path(), &id);
    }
    {
        let (state, _endpoint) = managed_desktop(base);
        Preview::recovery(&state, &default, true)
            .unwrap()
            .confirm(&state, true)
            .unwrap();
        assert_blocked(base, create);
        verify_library(custom.path(), &id);
    }
    {
        let (state, _endpoint) = managed_desktop(base);
        migrate(&state, &default, Action::Overwrite);
        assert_blocked(base, create);
        verify_library(&default, &id);
    }
    let (state, _endpoint) = managed_desktop(base);
    assert_eq!(state.paths.data, default.canonicalize().unwrap());
    verify_library(&default, &id);
    verify_library(custom.path(), &id);
}

#[test]
fn startup_shutdown_and_failed_closed_requests_do_not_replay_offline() {
    let root = TempDir::new().unwrap();
    let state = Arc::new(state_from_base(root.path()));
    let endpoint = DesktopEndpoint::start(state.clone()).unwrap();
    let cases = fixtures();
    let create = &cases["actions"][1]["request"];
    let (exit, startup) = invoke(root.path(), create);
    assert_eq!(exit, 1);
    assert_eq!(startup["error"]["code"], "INTERNAL");
    run_startup(&state).unwrap();
    state.set_init_error(prompthub_core::error::AppError::io(
        "fixture rollback failure",
    ));
    let (exit, failed) = invoke(root.path(), create);
    assert_eq!(exit, 1);
    assert_eq!(failed["error"]["code"], "IO");
    assert_eq!(failed["error"]["message"], "fixture rollback failure");
    drop(endpoint);
    let (exit, unavailable) = invoke(root.path(), create);
    assert_eq!(exit, 1);
    assert_eq!(
        unavailable["error"]["details"]["reason"],
        "desktopUnavailable"
    );
    drop(state);
    let db = rusqlite::Connection::open(root.path().join("data/prompthub.db")).unwrap();
    assert_eq!(
        prompt::search(&db, SearchQuery::default()).unwrap().total,
        0
    );
}

#[test]
fn packaged_actions_return_matching_online_and_offline_results() {
    let online = TempDir::new().unwrap();
    let offline = TempDir::new().unwrap();
    let (_state, _endpoint) = managed_desktop(online.path());
    run_startup(&state_from_base(offline.path())).unwrap();
    let samples = fixtures();
    let cases = samples["actions"].as_array().unwrap();
    let sample_id = cases[1]["response"]["data"]["id"].as_str().unwrap();
    let run = |root: &Path, mode: &str| {
        let mut id = String::new();
        let mut results = Vec::new();
        for case in cases {
            let mut wire = case["request"].clone();
            if wire["input"].get("id").is_some() {
                wire["input"]["id"] = json!(id);
            }
            let (exit, mut reply) = invoke(root, &wire);
            if wire["action"] == "status" {
                assert_eq!(reply["data"]["mode"], mode);
                reply["data"]["mode"] = json!("offline");
            }
            if wire["action"] == "create" {
                id = reply["data"]["id"].as_str().unwrap().to_owned();
                assert!(uuid::Uuid::parse_str(&id).is_ok());
            }
            assert_eq!(exit, 0, "{wire}: {reply}");
            if !id.is_empty() {
                reply = serde_json::from_str(&reply.to_string().replace(&id, sample_id)).unwrap();
            }
            let mut expected = case["response"].clone();
            if wire["action"] == "status" {
                expected["data"]["helperVersion"] = json!(env!("CARGO_PKG_VERSION"));
            }
            assert_eq!(reply, expected);
            results.push((exit, reply));
        }
        results
    };
    assert_eq!(run(online.path(), "online"), run(offline.path(), "offline"));
}

#[test]
fn helper_hides_private_rows_online_unlocked_locked_and_after_exit() {
    let root = TempDir::new().unwrap();
    let (state, endpoint) = managed_desktop(root.path());
    let private = {
        let _lease = state.admit(true).unwrap();
        let db = rusqlite::Connection::open(state.paths.data.join(data_path::DATABASE_FILE_NAME))
            .unwrap();
        prompthub_core::services::security::set_master_password(
            &db,
            &state.encryption,
            "synthetic-passphrase",
        )
        .unwrap();
        prompt::create_secure(
            &db,
            &state.encryption,
            prompt::PromptCreate {
                title: "Private fixture".into(),
                user_prompt: "private-body".into(),
                tags: Some(vec!["private-only".into()]),
                agents: Some(vec!["Codex".into()]),
                models: Some(vec!["GPT-5.4".into()]),
                is_private: Some(true),
                ..Default::default()
            },
        )
        .unwrap()
    };
    let check = || {
        let request = |action: &str, input: Value| json!({"protocolVersion":1, "action":action, "input":input});
        for filter in [
            json!({}),
            json!({"tags":["private-only"]}),
            json!({"agents":["Codex"]}),
            json!({"models":["GPT-5.4"]}),
            json!({"unassignedAgents":true}),
            json!({"unassignedModels":true}),
        ] {
            assert_eq!(
                invoke(root.path(), &request("search", filter)),
                (
                    0,
                    json!({"ok":true,"data":{
                        "items":[],"total":0,"limit":50,"offset":0,"hasMore":false
                    }})
                )
            );
        }
        for (action, input) in [
            ("get", json!({})),
            ("tags.add", json!({"tags":["absent"]})),
            (
                "tags.set",
                json!({"tags":[],"expectedVersion":private.current_version}),
            ),
            ("classification.add", json!({"agents":["Cursor"]})),
            (
                "classification.set",
                json!({"agents":[],"expectedVersion":private.current_version}),
            ),
        ] {
            let mut hidden = input.clone();
            hidden["id"] = json!(private.id);
            let mut missing = input;
            missing["id"] = json!("missing");
            let rejected = invoke(root.path(), &request(action, hidden));
            assert_eq!(
                rejected,
                (
                    1,
                    json!({"ok":false,"error":{"code":"NOT_FOUND","message":"Prompt not found."}})
                )
            );
            assert_eq!(rejected, invoke(root.path(), &request(action, missing)));
        }
    };
    check();
    prompthub_core::services::security::lock(&state.encryption).unwrap();
    check();
    drop(endpoint);
    drop(state);
    check();
}

#[test]
fn online_classification_workflows_and_tri_state_validation_match_offline() {
    let root = TempDir::new().unwrap();
    let base = root.path();
    let (state, _endpoint) = managed_desktop(base);
    let req = |action: &str, input: Value| json!({"protocolVersion": 1, "action": action, "input": input});

    // Legacy create omitting classification fields still works over IPC.
    let (exit, legacy) = invoke(
        base,
        &req(
            "create",
            json!({"title": "Legacy Online", "userPrompt": "legacy"}),
        ),
    );
    assert_eq!(exit, 0, "{legacy}");
    let legacy_id = legacy["data"]["id"].as_str().unwrap().to_owned();
    assert_eq!(legacy["data"]["agents"], json!([]));
    assert_eq!(legacy["data"]["models"], json!([]));

    // Create with normalized agents/models over IPC.
    let (exit, created) = invoke(
        base,
        &req(
            "create",
            json!({
                "title": "Online Classified",
                "userPrompt": "online body",
                "agents": [" codex ", "CODEX"],
                "models": ["gpt-5.4"]
            }),
        ),
    );
    assert_eq!(exit, 0, "{created}");
    let id = created["data"]["id"].as_str().unwrap().to_owned();
    assert_eq!(created["data"]["agents"], json!(["Codex"]));
    assert_eq!(created["data"]["models"], json!(["GPT-5.4"]));

    // Search OR/AND/unassigned over IPC.
    let (exit, found) = invoke(
        base,
        &req(
            "search",
            json!({"agents": ["CODEX", "Cursor"], "models": ["GPT-5.4"]}),
        ),
    );
    assert_eq!(exit, 0, "{found}");
    assert_eq!(found["data"]["total"], 1);
    assert_eq!(found["data"]["items"][0]["id"], id);
    assert_eq!(found["data"]["items"][0]["agents"], json!(["Codex"]));
    assert_eq!(found["data"]["items"][0]["models"], json!(["GPT-5.4"]));

    let (exit, unassigned) = invoke(base, &req("search", json!({"unassignedAgents": true})));
    assert_eq!(exit, 0, "{unassigned}");
    assert_eq!(unassigned["data"]["total"], 1);
    assert_eq!(unassigned["data"]["items"][0]["id"], legacy_id);

    // Mutual exclusion rejected with VALIDATION.
    let (exit, bad_search) = invoke(
        base,
        &req(
            "search",
            json!({"agents": ["Codex"], "unassignedAgents": true}),
        ),
    );
    assert_eq!(exit, 1);
    assert_eq!(bad_search["error"]["code"], "VALIDATION");

    // classification.add single-dimension + no-op skip over IPC.
    let (exit, added) = invoke(
        base,
        &req(
            "classification.add",
            json!({"id": id, "agents": ["claude code"]}),
        ),
    );
    assert_eq!(exit, 0, "{added}");
    assert_eq!(added["data"]["currentVersion"], 2);
    assert_eq!(added["data"]["agents"], json!(["Codex", "Claude Code"]));
    assert_eq!(added["data"]["models"], json!(["GPT-5.4"]));

    let (exit, noop) = invoke(
        base,
        &req("classification.add", json!({"id": id, "agents": ["CODEX"]})),
    );
    assert_eq!(exit, 0, "{noop}");
    assert_eq!(noop["data"]["currentVersion"], 2);

    // classification.set tri-state: partial clear models=[] preserves agents over IPC!
    let (exit, cleared_models) = invoke(
        base,
        &req(
            "classification.set",
            json!({"id": id, "models": [], "expectedVersion": 2}),
        ),
    );
    assert_eq!(exit, 0, "{cleared_models}");
    assert_eq!(cleared_models["data"]["currentVersion"], 3);
    assert_eq!(
        cleared_models["data"]["agents"],
        json!(["Codex", "Claude Code"])
    );
    assert_eq!(cleared_models["data"]["models"], json!([]));

    // Stale expectedVersion -> CONFLICT; null/empty -> VALIDATION.
    let (exit, conflict) = invoke(
        base,
        &req(
            "classification.set",
            json!({"id": id, "agents": [], "expectedVersion": 2}),
        ),
    );
    assert_eq!(exit, 1);
    assert_eq!(conflict["error"]["code"], "CONFLICT");

    for bad in [
        req("classification.add", json!({"id": id})),
        req("classification.add", json!({"id": id, "agents": null})),
        req(
            "classification.set",
            json!({"id": id, "expectedVersion": 3}),
        ),
        req(
            "classification.set",
            json!({"id": id, "agents": ["Codex"], "models": null, "expectedVersion": 3}),
        ),
    ] {
        let (exit, err) = invoke(base, &bad);
        assert_eq!(exit, 1, "{bad}: {err}");
        assert_eq!(err["error"]["code"], "VALIDATION", "{bad}: {err}");
    }

    // Trashed prompt is rejected identically to absent over IPC.
    prompthub_core::commands::prompt::prompt_trash_at(
        legacy_id.clone(),
        state.authorization_snapshot().unwrap(),
        &state,
    )
    .unwrap();
    for action in ["get", "classification.add", "classification.set"] {
        let mut input = json!({"id": legacy_id});
        if action != "get" {
            input["agents"] = json!(["Cursor"]);
        }
        if action == "classification.set" {
            input["expectedVersion"] = json!(1);
        }
        let (exit, err) = invoke(base, &req(action, input));
        assert_eq!(exit, 1, "{action}: {err}");
        assert_eq!(err["error"]["code"], "NOT_FOUND", "{action}: {err}");
    }
}
