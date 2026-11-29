use super::*;
use crate::commands::startup::{run_startup, state_from_base};
use crate::models::SearchQuery;
use crate::services::prompt;
use std::io::Write;
use std::process::{Command, ExitCode, Stdio};
use tempfile::TempDir;

// Run the console entry point in another process. A separate stdout file
// keeps libtest's own banners out of the one-envelope protocol.
#[test]
fn console_child() {
    let Some(path) = std::env::var_os("PROMPTHUB_CHILD_RECEIPT") else {
        return;
    };
    let expected: u8 = std::env::var("PROMPTHUB_CHILD_EXIT")
        .unwrap()
        .parse()
        .unwrap();
    let code = crate::helper::run(
        std::io::stdin().lock(),
        std::fs::File::create(path).unwrap(),
    );
    assert_eq!(code, ExitCode::from(expected));
}

#[test]
fn incompatible_peer_and_lost_write_acknowledgement_never_replay_after_owner_exits() {
    let samples: Value = serde_json::from_str(include_str!(
        "../../../../skills/prompthub/references/protocol-v1.json"
    ))
    .unwrap();
    let request = &samples["actions"][1]["request"];
    for (version, expected_exit, expected_code, expected_reason) in [
        (
            protocol::VERSION + 1,
            1,
            "CAPABILITY_UNAVAILABLE",
            "versionMismatch",
        ),
        (protocol::VERSION, 2, "IO", "outcomeUnknown"),
    ] {
        let dir = TempDir::new().unwrap();
        let root = dir.path();
        let state = state_from_base(root);
        run_startup(&state).unwrap();
        let runtime = Builder::new_current_thread().enable_all().build().unwrap();
        let mut peer = {
            let _entered = runtime.enter();
            platform::Listener::bind(&state.root_owner().unwrap().identity).unwrap()
        };
        let receipt = root.join("receipt.json");
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "helper::ipc::tests::console_child",
                "--nocapture",
            ])
            .env("PROMPTHUB_CHILD_RECEIPT", &receipt)
            .env("PROMPTHUB_CHILD_EXIT", expected_exit.to_string())
            .env("PROMPTHUB_TEST_APP_DATA_ROOT", root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(&serde_json::to_vec(request).unwrap())
            .unwrap();
        runtime.block_on(async {
            let mut stream = timeout(HANDSHAKE, peer.accept()).await.unwrap().unwrap();
            stream.write_all(MAGIC).await.unwrap();
            stream.write_u64(version).await.unwrap();
            stream.flush().await.unwrap();
            if version == protocol::VERSION {
                let bytes = read_frame(&mut stream).await.unwrap();
                execute_on_desktop(&state, protocol::read(bytes.as_slice()).unwrap()).unwrap();
            } else {
                // The helper must withhold the mutation until it accepts the version.
                let mut byte = [0];
                assert!(!matches!(
                    timeout(HANDSHAKE, stream.read(&mut byte)).await.unwrap(),
                    Ok(1)
                ));
            }
            drop(peer);
            drop(state);
            // The offline route is now possible. Losing this stream after the
            // commit must return outcomeUnknown, even when the lock is free.
            #[cfg(windows)]
            if version == protocol::VERSION {
                stream.disconnect().unwrap();
            }
            drop(stream);
        });
        drop(runtime);
        let result = child.wait_with_output().unwrap();
        assert!(result.status.success(), "{result:?}");
        let received: Value = serde_json::from_slice(&std::fs::read(receipt).unwrap()).unwrap();
        assert_eq!(received["error"]["code"], expected_code);
        assert_eq!(received["error"]["details"]["reason"], expected_reason);
        let db = rusqlite::Connection::open(root.join("data/prompthub.db")).unwrap();
        let page = prompt::search(&db, SearchQuery::default()).unwrap();
        assert_eq!(page.total, u64::from(version == protocol::VERSION));
    }
}
