use std::fs;
use std::path::{Path, PathBuf};

use prompthub_core::commands::evaluation::run_get;
use prompthub_core::commands::prompt::{prompt_create, prompt_search};
use prompthub_core::commands::sync::sync_backup_list;
use prompthub_core::error::ErrorCode;
use prompthub_core::models::SearchQuery;
use prompthub_core::services::data_path::{DATABASE_FILE_NAME, bootstrap_config_path};
use prompthub_core::services::prompt::PromptCreate;
use prompthub_core::storage::{self, CURRENT_SCHEMA_VERSION};
use prompthub_native::locale::LibraryText;
use prompthub_native::startup::{Launch, open};
use rusqlite::{Connection, OpenFlags};
use tempfile::TempDir;

#[path = "../../scripts/tests/desktop_probe.rs"]
mod probe;

#[test]
#[ignore = "driven by desktop_pair.py with an isolated application root"]
fn desktop_probe() {
    use prompthub_native::startup;
    if !probe::should_start(&startup::base().unwrap()) {
        return;
    }
    let Some(claim) = startup::claim().unwrap() else {
        return probe::report("activated");
    };
    let launch = startup::Launch::new(claim);
    let desktop = launch.open().unwrap();
    let mut events = desktop.activations();
    probe::serve(
        &desktop,
        || {
            let changed = events.has_changed().unwrap();
            events.borrow_and_update();
            changed
        },
        || desktop.shutdown(),
    );
    launch.shutdown();
    assert!(events.has_changed().is_err());
    drop(desktop);
    probe::released();
}

#[test]
fn native_owner_serves_the_console_until_shutdown() {
    const PROBE: &str = "PROMPTHUB_NATIVE_PROBE";
    if let Ok(expected) = std::env::var(PROBE) {
        let mut reply = Vec::new();
        let code = prompthub_core::helper::run(
            &br#"{"protocolVersion":1,"action":"status","input":{}}"#[..],
            &mut reply,
        );
        let response: serde_json::Value = serde_json::from_slice(&reply).unwrap();
        assert_eq!(code, std::process::ExitCode::SUCCESS, "{response}");
        assert_eq!(response["data"]["mode"], expected);
        assert_eq!(response["data"]["helperVersion"], env!("CARGO_PKG_VERSION"));
        return;
    }
    let root = TempDir::new().unwrap();
    let probe = |mode: &str| {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "native_owner_serves_the_console_until_shutdown"])
            .env("PROMPTHUB_TEST_APP_DATA_ROOT", root.path())
            .env(PROBE, mode)
            .current_dir(root.path())
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    };
    let desktop = open(root.path()).unwrap();
    let mut activation = desktop.activations();
    probe("online");
    assert!(!activation.has_changed().unwrap());
    let contender = prompthub_core::commands::startup::claim_desktop(root.path().join("."));
    assert!(matches!(contender, Ok(None)));
    assert!(activation.has_changed().unwrap());
    activation.borrow_and_update();
    drop(desktop);
    assert!(activation.has_changed().is_err());
    probe("offline");
}

#[test]
fn missing_pointer_opens_an_empty_library_and_saved_titles_survive_restart() {
    let root = TempDir::new().unwrap();
    let state = std::thread::scope(|s| s.spawn(|| open(root.path())).join().unwrap()).unwrap();
    let first = prompt_search(SearchQuery::default(), &state).unwrap();
    assert!(first.items.is_empty());
    assert_eq!(first.total, 0);

    let saved = prompt_create(
        PromptCreate {
            title: "Travel notes".into(),
            user_prompt: "Plan a route".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    drop(state);

    let reopened = open(root.path()).unwrap();
    let page = prompt_search(SearchQuery::default(), &reopened).unwrap();
    assert_eq!(page.total, 1);
    assert_eq!(page.items[0].id, saved.id);
    assert_eq!(page.items[0].title, "Travel notes");
}

fn assert_failure(base: &Path, code: ErrorCode, reason: &str, summary: &str) {
    let error = open(base).err().expect("startup should fail");
    assert_eq!(error.code, code, "{error}");
    assert!(error.message.contains(reason), "{error}");
    let message = LibraryText::for_tag("en").failure_message(&error);
    assert!(message.contains(summary), "{message}");
    assert!(!message.contains(base.to_string_lossy().as_ref()));
}

#[test]
fn ownership_precedes_pointer_validation_and_is_released_on_drop() {
    let root = TempDir::new().unwrap();
    let state = open(root.path()).unwrap();
    let pointer = bootstrap_config_path(root.path());
    fs::write(&pointer, "{").unwrap();
    assert_failure(
        root.path(),
        ErrorCode::Conflict,
        "owns this library",
        "Another process is using this library",
    );
    drop(state);
    assert_failure(
        root.path(),
        ErrorCode::Validation,
        "invalid data-path config",
        "The data directory setting is invalid",
    );
    fs::remove_file(pointer).unwrap();
    let reopened = open(root.path()).unwrap();
    let page = prompt_search(SearchQuery::default(), &reopened).unwrap();
    assert!(page.items.is_empty());
}

#[test]
fn malformed_pointer_never_creates_a_default_library() {
    let root = TempDir::new().unwrap();
    let pointer = bootstrap_config_path(root.path());
    fs::create_dir(pointer.parent().unwrap()).unwrap();
    fs::write(&pointer, "{").unwrap();
    assert_failure(
        root.path(),
        ErrorCode::Validation,
        "invalid data-path config",
        "The data directory setting is invalid",
    );
    assert_eq!(fs::read_to_string(pointer).unwrap(), "{");
    assert!(!root.path().join("data/prompthub.db").exists());
}

#[test]
fn failed_claim_cannot_open_the_library_even_after_the_owner_exits() {
    let root = TempDir::new().unwrap();
    let owner = prompthub_core::ownership::try_acquire(root.path())
        .unwrap()
        .unwrap();
    let claim = prompthub_core::commands::startup::claim_desktop(root.path().into());
    let error = claim
        .err()
        .expect("offline ownership must block desktop startup");
    assert_eq!(error.code, ErrorCode::Conflict);
    let launch = Launch::failed(error);
    drop(owner);
    let error = launch
        .open()
        .err()
        .expect("must not retry the failed claim");
    assert!(
        LibraryText::for_tag("en")
            .failure_message(&error)
            .contains("Another process")
    );
    assert!(!root.path().join("data").exists());
    launch.shutdown();
    drop(open(root.path()).unwrap());
}

#[test]
fn a_missing_directory_is_not_a_missing_database_or_a_first_run() {
    let root = TempDir::new().unwrap();
    let missing = root.path().join("private-location");
    select_library(root.path(), &missing);
    assert_failure(
        root.path(),
        ErrorCode::Validation,
        "directory is unavailable",
        "The data directory is unavailable",
    );
    assert!(!missing.exists());
    assert!(!root.path().join("data/prompthub.db").exists());
}

fn foreign_database(db: &Path) {
    Connection::open(db)
        .unwrap()
        .execute_batch("CREATE TABLE notes (body TEXT); INSERT INTO notes VALUES ('keep');")
        .unwrap();
}

#[test]
fn missing_pointer_does_not_turn_a_foreign_default_database_into_a_library() {
    let root = TempDir::new().unwrap();
    fs::create_dir(root.path().join("data")).unwrap();
    let db = root.path().join("data/prompthub.db");
    foreign_database(&db);
    let original = fs::read(&db).unwrap();
    let error = open(root.path()).err().expect("foreign database accepted");
    assert_eq!(error.code, ErrorCode::Validation);
    assert!(fs::read(&db).unwrap() == original);
    let conn = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let extra_tables: u32 = conn
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE type = 'table' AND name <> 'notes'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(extra_tables, 0);
}

fn select_library(base: &Path, selected: &Path) -> PathBuf {
    let pointer = bootstrap_config_path(base);
    fs::create_dir_all(pointer.parent().unwrap()).unwrap();
    let config = serde_json::json!({"dataPath": selected, "updatedAt": "2026-01-01T00:00:00Z"});
    fs::write(pointer, config.to_string()).unwrap();
    selected.join(DATABASE_FILE_NAME)
}

fn rejected_selection(seed: impl FnOnce(&Path), reason: &str, summary: &str) {
    let root = TempDir::new().unwrap();
    let selected = TempDir::new().unwrap();
    let db = select_library(root.path(), selected.path());
    seed(&db);
    let original = db.exists().then(|| fs::read(&db).unwrap());
    let pointer = bootstrap_config_path(root.path());
    let config = fs::read(&pointer).unwrap();
    assert_failure(root.path(), ErrorCode::Validation, reason, summary);
    assert_eq!(fs::read(pointer).unwrap(), config);
    assert!(!root.path().join("data/prompthub.db").exists());
    match original {
        Some(bytes) => assert!(fs::read(db).unwrap() == bytes),
        None => assert!(!db.exists()),
    }
}

#[test]
fn invalid_selected_databases_are_not_replaced_or_bypassed() {
    rejected_selection(
        |_| {},
        "database is missing",
        "The selected database is missing",
    );
    rejected_selection(
        foreign_database,
        "not a supported PromptHub library",
        "not a PromptHub library",
    );
    rejected_selection(
        |db| fs::write(db, b"not SQLite").unwrap(),
        "invalid selected database",
        "damaged",
    );
    rejected_selection(
        |db| {
            let conn = Connection::open(db).unwrap();
            storage::init_schema(&conn).unwrap();
            conn.pragma_update(None, "user_version", CURRENT_SCHEMA_VERSION + 1)
                .unwrap();
        },
        "unsupported selected database version",
        "newer version of PromptHub",
    );
}

fn seed_v7(db: &Path) {
    let conn = Connection::open(db).unwrap();
    storage::init_schema(&conn).unwrap();
    // Version 7 predates usage events. Leave FTS absent and a run in progress.
    conn.execute_batch(
        "DROP TABLE prompt_usage_events;
         PRAGMA user_version = 7;
         INSERT INTO prompts (id, title, user_prompt, created_at, updated_at)
           VALUES ('p', 'Orchid notes', 'body', 0, 0);
         INSERT INTO prompt_versions (id, prompt_id, version, user_prompt, created_at)
           VALUES ('v', 'p', 1, 'body', 0);
         INSERT INTO prompt_runs (id, prompt_revision_id, profile_revision_id, status, started_at)
           VALUES ('r', 'v', 'profile', 'running', 0);",
    )
    .unwrap();
}

fn version(db: &Path) -> u32 {
    let conn = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    storage::schema_version(&conn).unwrap()
}

#[test]
fn selected_library_is_backed_up_before_upgrade_and_ready_for_search_and_run_history() {
    let root = TempDir::new().unwrap();
    let selected = TempDir::new().unwrap();
    let db = select_library(root.path(), selected.path());
    seed_v7(&db);
    let state = open(root.path()).unwrap();
    let backups = sync_backup_list(&state).unwrap();
    let snapshot = root.path().join("backup").join(&backups[0].id);
    assert_eq!(version(&snapshot.join("data/prompthub.db")), 7);
    assert_eq!(version(&db), CURRENT_SCHEMA_VERSION);
    assert!(!root.path().join("data/prompthub.db").exists());

    let query = SearchQuery {
        keyword: Some("orchid".into()),
        ..Default::default()
    };
    let page = prompt_search(query, &state).unwrap();
    assert_eq!(page.items[0].title, "Orchid notes");
    let run = run_get("r".into(), &state).unwrap();
    assert_eq!(run.status, "error");
    assert!(run.completed_at.is_some());
    assert!(run.error.unwrap().contains("interrupted"));
}

#[test]
fn unavailable_backup_folder_blocks_upgrade_without_disclosing_the_path() {
    let root = TempDir::new().unwrap();
    let selected = TempDir::new().unwrap();
    let db = select_library(root.path(), selected.path());
    seed_v7(&db);
    let blocker = root.path().join("backup");
    fs::write(&blocker, b"keep").unwrap();
    assert_failure(
        root.path(),
        ErrorCode::Io,
        "backup directory",
        "The backup directory is unavailable",
    );
    assert_eq!(version(&db), 7);
    assert_eq!(fs::read(blocker).unwrap(), b"keep");
    assert!(!root.path().join("data/prompthub.db").exists());
}

#[cfg(windows)]
#[test]
fn failed_safety_backup_leaves_the_selected_library_untouched() {
    use std::os::windows::fs::OpenOptionsExt;

    let root = TempDir::new().unwrap();
    let selected = TempDir::new().unwrap();
    let db = select_library(root.path(), selected.path());
    seed_v7(&db);
    let original = fs::read(&db).unwrap();
    let pointer = bootstrap_config_path(root.path());
    let config = fs::read(&pointer).unwrap();
    // Deny copying a companion file, not the startup directory writability probe.
    let locked = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(selected.path().join("notes.txt"))
        .unwrap();
    assert_failure(
        root.path(),
        ErrorCode::Io,
        "requires a safety backup",
        "safety backup failed",
    );
    assert!(fs::read(&db).unwrap() == original);
    assert_eq!(fs::read(pointer).unwrap(), config);
    assert!(!root.path().join("data/prompthub.db").exists());
    drop(locked);
    let state = open(root.path()).unwrap();
    let page = prompt_search(SearchQuery::default(), &state).unwrap();
    assert_eq!(page.items[0].title, "Orchid notes");
}
