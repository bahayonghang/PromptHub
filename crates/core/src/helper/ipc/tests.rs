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
        "../../../../../skills/prompthub/references/protocol-v1.json"
    ))
    .unwrap();
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Peer {
        Matching,
        OtherProtocol,
        OtherRelease,
        Legacy,
    }
    use Peer::*;
    for (peer_version, action, reply) in [
        (Legacy, "create", None),
        (OtherRelease, "create", None),
        (OtherProtocol, "create", None),
        (Matching, "create", None),
        (Matching, "create", Some(json!({}))),
        (
            Matching,
            "create",
            Some(json!({"id":"", "tags":[], "currentVersion":1})),
        ),
        (
            Matching,
            "create",
            Some(json!({"id":"some-id", "tags":[], "currentVersion":0})),
        ),
        (
            Matching,
            "create",
            Some(json!({"id":"some-id", "tags":[7], "currentVersion":1})),
        ),
        (
            Matching,
            "create",
            Some(json!({"id":"some-id", "tags":[], "currentVersion":1, "body":"unexpected"})),
        ),
        (
            Matching,
            "tags.add",
            Some(json!({"id":"another-id", "tags":["tag"], "currentVersion":2})),
        ),
        (
            Matching,
            "tags.set",
            Some(json!({"id":"another-id", "tags":["tag"], "currentVersion":2})),
        ),
    ] {
        let compatible = peer_version == Matching;
        let (expected_exit, expected_code, expected_reason) = if compatible {
            (2, "IO", "outcomeUnknown")
        } else {
            (1, "CAPABILITY_UNAVAILABLE", "versionMismatch")
        };
        let dir = TempDir::new().unwrap();
        let root = dir.path();
        let state = state_from_base(root);
        run_startup(&state).unwrap();
        let mut request = samples["actions"][1]["request"].clone();
        if action != "create" {
            let seed = execute_on_desktop(
                &state,
                protocol::read(request.to_string().as_bytes()).unwrap(),
            )
            .unwrap();
            request["action"] = json!(action);
            request["input"] = json!({"id": seed["id"], "tags":["tag"]});
            if action == "tags.set" {
                request["input"]["expectedVersion"] = json!(1);
            }
        }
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
            .write_all(&serde_json::to_vec(&request).unwrap())
            .unwrap();
        runtime.block_on(async {
            let mut stream = timeout(HANDSHAKE, peer.accept()).await.unwrap().unwrap();
            let magic = if peer_version == Legacy {
                b"PHLP"
            } else {
                MAGIC
            };
            let version = if peer_version == OtherProtocol { 2 } else { 1 };
            let mut greeting = magic.to_vec();
            greeting.extend_from_slice(&u64::to_be_bytes(version));
            if peer_version != Legacy {
                let release = if peer_version == OtherRelease {
                    "9.9.9"
                } else {
                    env!("CARGO_PKG_VERSION")
                };
                greeting.extend_from_slice(&(release.len() as u16).to_be_bytes());
                greeting.extend_from_slice(release.as_bytes());
            }
            stream.write_all(&greeting).await.unwrap();
            stream.flush().await.unwrap();
            if compatible {
                let mut hello = vec![0; 14 + env!("CARGO_PKG_VERSION").len()];
                stream.read_exact(&mut hello).await.unwrap();
                assert_eq!(&hello[..4], MAGIC);
                assert_eq!(&hello[14..], env!("CARGO_PKG_VERSION").as_bytes());
                stream.write_u8(1).await.unwrap();
                stream.flush().await.unwrap();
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
            if let Some(data) = &reply {
                let bytes = serde_json::to_vec(&json!({"ok":true, "data":data})).unwrap();
                write_frame(&mut stream, &bytes).await.unwrap();
            }
            drop(peer);
            drop(state);
            // The offline route is now possible. Losing this stream after the
            // commit must return outcomeUnknown, even when the lock is free.
            #[cfg(windows)]
            if compatible && reply.is_none() {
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
        assert_eq!(page.total, u64::from(compatible));
    }
}

#[test]
fn desktop_rejects_a_helper_announcing_another_release() {
    let dir = TempDir::new().unwrap();
    let state = Arc::new(state_from_base(dir.path()));
    run_startup(&state).unwrap();
    let _endpoint = DesktopEndpoint::start(state.clone()).unwrap();
    let root = &state.root_owner().unwrap().identity;
    let runtime = Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(async {
        let mut stream = platform::connect(root).await.unwrap();
        assert!(compatible_hello(&mut stream).await.unwrap());
        stream.write_all(MAGIC).await.unwrap();
        stream.write_u64(protocol::VERSION).await.unwrap();
        stream.write_u16(5).await.unwrap();
        stream.write_all(b"9.9.9").await.unwrap();
        stream.flush().await.unwrap();
        assert_eq!(stream.read_u8().await.unwrap(), 0);
    });
}
