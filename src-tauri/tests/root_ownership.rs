//! Independent desktop processes must share ownership before inspecting the pointer.
use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};

use prompthub_lib::commands::startup::{run_startup, state_from_base};
use tempfile::TempDir;

#[test]
fn owner_child() {
    let Some(base) = std::env::var_os("PROMPTHUB_OWNER_CHILD_ROOT") else {
        return;
    };
    if std::env::var_os("PROMPTHUB_OWNER_CHILD_TRANSACTION").is_some() {
        let owner = prompthub_lib::ownership::try_acquire(base.as_ref())
            .unwrap()
            .unwrap();
        let mut db =
            rusqlite::Connection::open(Path::new(&base).join("data/prompthub.db")).unwrap();
        let tx = db.transaction().unwrap();
        tx.execute("INSERT INTO prompts(id,title,user_prompt,created_at,updated_at) VALUES ('pending','fixture','saved',1,1)", []).unwrap();
        let mut receipt = [0];
        signal_owner_ready();
        std::io::stdin().read_exact(&mut receipt).unwrap();
        tx.commit().unwrap();
        drop(db);
        drop(owner);
        return;
    }
    let state = state_from_base(base.as_ref());
    run_startup(&state).unwrap();
    signal_owner_ready();
    let _ = std::io::stdin().read(&mut [0; 1]);
}

fn signal_owner_ready() {
    println!("OWNER_READY");
    std::io::stdout().flush().unwrap();
}

fn spawn_owner(base: &Path, transaction: bool) -> Child {
    let mut command = Command::new(std::env::current_exe().unwrap());
    if transaction {
        command.env("PROMPTHUB_OWNER_CHILD_TRANSACTION", "1");
    }
    let mut child = command
        .args(["--exact", "owner_child", "--nocapture"])
        .env("PROMPTHUB_OWNER_CHILD_ROOT", base)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let ready = BufReader::new(child.stdout.as_mut().unwrap())
        .lines()
        .map_while(Result::ok)
        .any(|line| line.contains("OWNER_READY"));
    assert!(ready, "owner failed to initialize");
    child
}

#[test]
fn process_death_allows_takeover_and_competing_root_stays_independent() {
    let a = TempDir::new().unwrap();
    let b = TempDir::new().unwrap();
    let mut child = spawn_owner(a.path(), false);

    // A malformed pointer would yield VALIDATION if a contender read ahead.
    let pointer = a.path().join("data/data-path.json");
    std::fs::write(&pointer, b"{").unwrap();
    let contender = state_from_base(&a.path().join("."));
    assert_eq!(run_startup(&contender).unwrap_err().code_str(), "CONFLICT");
    #[cfg(feature = "helper-bin")]
    {
        let mut helper = Command::new(env!("CARGO_BIN_EXE_prompthub-helper"))
            .env("PROMPTHUB_TEST_APP_DATA_ROOT", a.path())
            .current_dir(b.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        helper
            .stdin
            .take()
            .unwrap()
            .write_all(br#"{"protocolVersion":1,"action":"status","input":{}}"#)
            .unwrap();
        let result = helper.wait_with_output().unwrap();
        assert_eq!(result.status.code(), Some(1));
        let response: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        assert_eq!(response["error"]["details"]["reason"], "desktopUnavailable");
    }
    let independent = state_from_base(b.path());
    run_startup(&independent).unwrap();
    assert_eq!(std::fs::read_dir(b.path()).unwrap().count(), 5);

    child.kill().unwrap();
    child.wait().unwrap();
    std::fs::remove_file(pointer).unwrap();
    run_startup(&state_from_base(a.path())).unwrap();
}

#[test]
fn desktop_starting_during_offline_transaction_leaves_commit_intact() {
    let root = TempDir::new().unwrap();
    run_startup(&state_from_base(root.path())).unwrap();
    let mut child = spawn_owner(root.path(), true);
    let contender = state_from_base(root.path());
    assert_eq!(run_startup(&contender).unwrap_err().code_str(), "CONFLICT");
    child.stdin.take().unwrap().write_all(&[1]).unwrap();
    assert!(child.wait().unwrap().success());

    let desktop = state_from_base(root.path());
    run_startup(&desktop).unwrap();
    let db = desktop
        .pool
        .lock()
        .unwrap()
        .as_ref()
        .unwrap()
        .get()
        .unwrap();
    let body: String = db
        .query_row(
            "SELECT user_prompt FROM prompts WHERE id='pending'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(body, "saved");
}
