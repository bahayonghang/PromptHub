use std::cell::RefCell;
use std::path::Path;
use std::sync::{mpsc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use prompthub_core::models::SearchQuery;
use prompthub_core::services::{agent_tags, data_path, folder, prompt, reference, version};
use prompthub_core::state::EncryptionState;
use rusqlite::{Connection, TransactionBehavior};
use serde_json::{json, Value};
use tempfile::TempDir;

use super::{finish_helper, helper, initialize, invoke, request};

fn receipt(id: &str, version: i64, tags: &[&str]) -> (i32, Value) {
    (
        0,
        json!({"ok":true, "data":{"id":id, "currentVersion":version, "tags":tags, "agents":[], "models":[]}}),
    )
}

fn seed(db: &Connection) -> String {
    prompt::create(
        db,
        prompt::PromptCreate {
            title: "Anchor".into(),
            user_prompt: "Synthetic anchor".into(),
            ..Default::default()
        },
    )
    .unwrap()
    .id
}

#[test]
fn concurrent_offline_helpers_serialize_appends_or_report_a_bounded_conflict() {
    for hold_until_refused in [false, true] {
        let root = TempDir::new().unwrap();
        initialize(root.path());
        let mut db =
            Connection::open(root.path().join("data").join(data_path::DATABASE_FILE_NAME)).unwrap();
        let id = seed(&db);
        let reserved = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .unwrap();

        // Both real consoles are started before dispatch. The third connection
        // keeps the winning helper inside its offline operation until released.
        let mut left = helper(root.path());
        let mut right = helper(root.path());
        for (child, tag) in [(&mut left, "left"), (&mut right, "right")] {
            let add = request("tags.add", json!({"id": id, "tags": [tag]}));
            serde_json::to_writer(child.stdin.take().unwrap(), &add).unwrap();
        }
        if hold_until_refused {
            let deadline = Instant::now() + Duration::from_secs(4);
            while Instant::now() < deadline
                && left.try_wait().unwrap().is_none()
                && right.try_wait().unwrap().is_none()
            {
                thread::sleep(Duration::from_millis(10));
            }
        } else {
            thread::sleep(Duration::from_millis(400));
        }
        reserved.commit().unwrap();
        let results = [finish_helper(left), finish_helper(right)];
        let mut tags = prompt::get(&db, &id).unwrap().tags;
        tags.sort();
        let history = version::list(&db, &id).unwrap();
        if hold_until_refused {
            let rejected: Vec<_> = results.iter().filter(|(exit, _)| *exit == 1).collect();
            assert_eq!(rejected.len(), 1, "{results:?}");
            assert_eq!(rejected[0].1["error"]["code"], "CONFLICT");
            assert_eq!(results.iter().filter(|(exit, _)| *exit == 0).count(), 1);
            assert_eq!(tags.len(), 1);
            assert_eq!(history.len(), 2);
        } else {
            assert!(results.iter().all(|(exit, _)| *exit == 0), "{results:?}");
            assert_eq!(tags, ["left", "right"]);
            assert_eq!(history.len(), 3);
            assert_eq!(history.last().unwrap().version, 3);
        }
    }
}

#[test]
fn offline_tag_edits_preserve_prompt_fields_and_history_and_update_desktop_filters() {
    let root = TempDir::new().unwrap();
    initialize(root.path());
    let db =
        Connection::open(root.path().join("data").join(data_path::DATABASE_FILE_NAME)).unwrap();
    let other = prompt::get(&db, &seed(&db)).unwrap();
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
            folder_id: Some(folder.id),
            usage_count: Some(7),
            ..Default::default()
        },
    )
    .unwrap();
    let id = &target.id;
    let references = reference::list(&db, id).unwrap();
    let initial = version::list(&db, id).unwrap().remove(0);
    let add = request(
        "tags.add",
        json!({"id":id,"tags":[" 审校 ","","审","审校","写作"]}),
    );
    for _ in 0..2 {
        assert_eq!(
            invoke(root.path(), &add),
            receipt(id, 2, &["写作", "审校", "审"])
        );
    }
    let reordered = ["审", "审校", "写作"];
    let set = |v| {
        request(
            "tags.set",
            json!({"id":id,"tags":[" 审","审校","写作 ","审", " "],"expectedVersion":v}),
        )
    };
    assert_eq!(invoke(root.path(), &set(2)), receipt(id, 3, &reordered));
    assert_eq!(invoke(root.path(), &set(3)), receipt(id, 3, &reordered));
    let (exit, stale) = invoke(root.path(), &set(2));
    assert_eq!(exit, 1);
    assert_eq!(stale["error"]["code"], "CONFLICT");
    assert!(stale["error"]["message"].as_str().unwrap().contains("Read"));
    for missing in [
        request("tags.add", json!({"id":id})),
        request("tags.set", json!({"id":id,"expectedVersion":3})),
    ] {
        assert_eq!(
            invoke(root.path(), &missing).1["error"]["code"],
            "VALIDATION"
        );
    }
    let filtered = || {
        prompt::search(
            &db,
            SearchQuery {
                tags: Some(vec!["审校".into()]),
                ..Default::default()
            },
        )
        .unwrap()
    };
    assert_eq!(filtered().items[0].id, *id);
    let clear = request("tags.set", json!({"id":id,"tags":[],"expectedVersion":3}));
    assert_eq!(invoke(root.path(), &clear), receipt(id, 4, &[]));
    assert_eq!(filtered().total, 0);
    let saved = prompt::get(&db, id).unwrap();
    assert_eq!(saved.user_prompt, target.user_prompt);
    assert_eq!(saved.system_prompt, target.system_prompt);
    assert_eq!(saved.folder_id, target.folder_id);
    assert_eq!(saved.usage_count, 7);
    assert_eq!(saved.current_version, 4);
    assert!(saved.tags.is_empty());
    assert_eq!(reference::list(&db, id).unwrap(), references);
    assert_eq!(prompt::get(&db, &other.id).unwrap(), other);
    let history = version::list(&db, id).unwrap();
    assert_eq!(history.len(), 4);
    assert_eq!(history[0], initial);
    assert_eq!(history[1].tags, ["写作", "审校", "审"]);
    assert_eq!(history[2].tags, reordered);
    assert!(history[3].tags.is_empty());
    assert!(history
        .iter()
        .all(|v| v.user_prompt == target.user_prompt && v.folder_id == target.folder_id));
}

#[test]
fn failing_snapshot_rolls_back_the_entire_edit_and_redacts_database_errors() {
    let root = TempDir::new().unwrap();
    initialize(root.path());
    let db =
        Connection::open(root.path().join("data").join(data_path::DATABASE_FILE_NAME)).unwrap();
    let id = seed(&db);
    let before = prompt::get(&db, &id).unwrap();
    let history = version::list(&db, &id).unwrap();
    db.execute_batch(
        "CREATE TRIGGER fail_snapshot BEFORE INSERT ON prompt_versions
        BEGIN SELECT RAISE(ABORT, 'sensitive-snapshot-fixture'); END;",
    )
    .unwrap();
    let (exit, failure) = invoke(
        root.path(),
        &request("tags.add", json!({"id":id,"tags":["fixture"]})),
    );
    assert_eq!(exit, 1);
    assert_eq!(failure["error"]["code"], "INTERNAL");
    assert!(!failure.to_string().contains("sensitive-snapshot-fixture"));
    assert_eq!(prompt::get(&db, &id).unwrap(), before);
    assert_eq!(version::list(&db, &id).unwrap(), history);
}

// A third connection reserves the writer lock. When the pending operation reaches
// SQLite's busy handler, hold it there so the other operation can commit first.
thread_local! {
    static WRITER_WAIT: RefCell<Option<(mpsc::Sender<()>, mpsc::Receiver<()>)>> = const { RefCell::new(None) };
}

fn wait_for_other_commit(_: i32) -> bool {
    WRITER_WAIT.with(|wait| {
        let Some((blocked, resume)) = wait.take() else {
            return false;
        };
        blocked.send(()).is_ok() && resume.recv_timeout(Duration::from_secs(10)).is_ok()
    })
}

fn interleave<T: Send>(
    path: &Path,
    first: impl FnOnce(&Connection),
    pending: impl FnOnce(&Connection) -> T + Send,
) -> T {
    let mut owner = Connection::open(path).unwrap();
    let reservation = owner
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .unwrap();
    let (blocked, reached_lock) = mpsc::channel();
    let (resume, committed) = mpsc::channel();
    thread::scope(|scope| {
        let worker = scope.spawn(move || {
            let conn = Connection::open(path).unwrap();
            WRITER_WAIT.with(|wait| wait.replace(Some((blocked, committed))));
            conn.busy_handler(Some(wait_for_other_commit)).unwrap();
            pending(&conn)
        });
        reached_lock
            .recv_timeout(Duration::from_secs(10))
            .expect("operation must wait for the writer");
        reservation.commit().unwrap();
        first(&Connection::open(path).unwrap());
        resume.send(()).unwrap();
        worker.join().unwrap()
    })
}

#[test]
fn racing_agent_appends_and_desktop_body_edits_keep_both_commits() {
    let root = TempDir::new().unwrap();
    initialize(root.path());
    let path = root.path().join("data").join(data_path::DATABASE_FILE_NAME);
    let db = Connection::open(&path).unwrap();
    let id = seed(&db);
    let second = interleave(
        &path,
        |db| {
            agent_tags::add(db, &id, &["first".into()]).unwrap();
        },
        |db| agent_tags::add(db, &id, &["second".into()]).unwrap(),
    );
    assert_eq!(second.tags, ["first", "second"]);
    assert_eq!(second.current_version, 3);
    let saved = interleave(
        &path,
        |db| {
            agent_tags::add(db, &id, &["third".into()]).unwrap();
        },
        |db| {
            prompt::update_secure(
                db,
                &Mutex::new(EncryptionState::default()),
                &id,
                prompt::PromptUpdate {
                    user_prompt: Some("Desktop edit".into()),
                    ..Default::default()
                },
            )
            .unwrap()
        },
    );
    assert_eq!(saved.tags, ["first", "second", "third"]);
    let appended = interleave(
        &path,
        |db| {
            prompt::update_secure(
                db,
                &Mutex::new(EncryptionState::default()),
                &id,
                prompt::PromptUpdate {
                    user_prompt: Some("Second desktop edit".into()),
                    ..Default::default()
                },
            )
            .unwrap();
        },
        |db| agent_tags::add(db, &id, &["fourth".into()]).unwrap(),
    );
    assert_eq!(appended.current_version, 7);
    assert_eq!(
        version::list(&db, &id).unwrap()[6].user_prompt,
        "Second desktop edit"
    );
}

#[test]
fn agent_waiting_on_a_desktop_privacy_change_observes_the_private_scope() {
    let root = TempDir::new().unwrap();
    initialize(root.path());
    let path = root.path().join("data").join(data_path::DATABASE_FILE_NAME);
    let db = Connection::open(&path).unwrap();
    let id = seed(&db);
    let unlocked = Mutex::new(EncryptionState::default());
    prompthub_core::services::security::set_initial_master_password(
        &db,
        &unlocked,
        "fixture-password",
    )
    .unwrap();
    let rejected = interleave(
        &path,
        |db| {
            prompt::update_secure(
                db,
                &unlocked,
                &id,
                prompt::PromptUpdate {
                    is_private: Some(true),
                    user_prompt: Some("private-body-fixture".into()),
                    tags: Some(vec!["private-tag-fixture".into()]),
                    ..Default::default()
                },
            )
            .unwrap();
        },
        |db| agent_tags::set(db, &id, &[], 1).unwrap_err(),
    );
    assert_eq!(rejected.code_str(), "NOT_FOUND");
    for action in ["tags.add", "tags.set"] {
        let wire = |id: &str| {
            let mut input = json!({"id":id,"tags":["attempt"]});
            if action == "tags.set" {
                input["expectedVersion"] = json!(1);
            }
            request(action, input)
        };
        let (exit, hidden) = invoke(root.path(), &wire(&id));
        assert_eq!(exit, 1);
        assert_eq!(hidden["error"]["code"], "NOT_FOUND");
        assert_eq!(
            (exit, hidden.clone()),
            invoke(root.path(), &wire("missing"))
        );
        assert!(!hidden.to_string().contains("fixture"));
    }
    let saved = prompt::get_secure(&db, &unlocked, &id).unwrap();
    assert_eq!(saved.user_prompt, "private-body-fixture");
    assert_eq!(saved.tags, ["private-tag-fixture"]);
    assert_eq!(version::list(&db, &id).unwrap().len(), 2);
}

#[test]
fn racing_classification_edits_with_desktop_body_and_privacy_changes() {
    let root = TempDir::new().unwrap();
    initialize(root.path());
    let path = root.path().join("data").join(data_path::DATABASE_FILE_NAME);
    let db = Connection::open(&path).unwrap();
    let id = seed(&db);

    // Concurrent classification.add and desktop body edit both survive.
    let saved = interleave(
        &path,
        |db| {
            agent_tags::add_classification(db, &id, Some(&["codex".into()]), None).unwrap();
        },
        |db| {
            prompt::update_secure(
                db,
                &Mutex::new(EncryptionState::default()),
                &id,
                prompt::PromptUpdate {
                    user_prompt: Some("Desktop body update".into()),
                    ..Default::default()
                },
            )
            .unwrap()
        },
    );
    assert_eq!(saved.agents, ["Codex"]);
    assert_eq!(saved.user_prompt, "Desktop body update");
    assert_eq!(saved.current_version, 3);

    // classification.set waiting on a desktop privacy change observes private scope (NOT_FOUND).
    let unlocked = Mutex::new(EncryptionState::default());
    prompthub_core::services::security::set_initial_master_password(
        &db,
        &unlocked,
        "fixture-password",
    )
    .unwrap();
    let rejected = interleave(
        &path,
        |db| {
            prompt::update_secure(
                db,
                &unlocked,
                &id,
                prompt::PromptUpdate {
                    is_private: Some(true),
                    ..Default::default()
                },
            )
            .unwrap();
        },
        |db| agent_tags::set_classification(db, &id, Some(&[]), None, 3).unwrap_err(),
    );
    assert_eq!(rejected.code_str(), "NOT_FOUND");
    assert_eq!(
        prompt::get_secure(&db, &unlocked, &id).unwrap().agents,
        ["Codex"]
    );
}
