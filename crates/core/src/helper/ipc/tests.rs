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
            Some(json!({"id":"some-id", "tags":[], "currentVersion":1})),
        ),
        (
            Matching,
            "create",
            Some(json!({"id":"", "tags":[], "agents":[], "models":[], "currentVersion":1})),
        ),
        (
            Matching,
            "create",
            Some(json!({"id":"  ", "tags":[], "agents":[], "models":[], "currentVersion":1})),
        ),
        (
            Matching,
            "create",
            Some(json!({"id":"some-id", "tags":[], "agents":[], "models":[], "currentVersion":0})),
        ),
        (
            Matching,
            "create",
            Some(json!({"id":"some-id", "tags":[7], "agents":[], "models":[], "currentVersion":1})),
        ),
        (
            Matching,
            "create",
            Some(json!({"id":"some-id", "tags":[], "agents":[7], "models":[], "currentVersion":1})),
        ),
        (
            Matching,
            "create",
            Some(json!({"id":"some-id", "tags":[], "agents":[], "models":[7], "currentVersion":1})),
        ),
        (
            Matching,
            "create",
            Some(
                json!({"id":"some-id", "tags":[], "agents":[], "models":[], "currentVersion":1, "body":"unexpected"}),
            ),
        ),
        (
            Matching,
            "tags.add",
            Some(
                json!({"id":"another-id", "tags":["tag"], "agents":[], "models":[], "currentVersion":2}),
            ),
        ),
        (
            Matching,
            "tags.set",
            Some(
                json!({"id":"another-id", "tags":["tag"], "agents":[], "models":[], "currentVersion":2}),
            ),
        ),
        (OtherRelease, "classification.add", None),
        (Matching, "classification.add", None),
        (
            Matching,
            "classification.add",
            Some(
                json!({"id":"another-id", "tags":[], "agents":["Cursor"], "models":[], "currentVersion":2}),
            ),
        ),
        (Matching, "classification.set", None),
        (
            Matching,
            "classification.set",
            Some(
                json!({"id":"another-id", "tags":[], "agents":["Cursor"], "models":[], "currentVersion":2}),
            ),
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
        let mut seeded_id = None;
        if action != "create" {
            let seed = execute_on_desktop(
                &state,
                protocol::read(request.to_string().as_bytes()).unwrap(),
            )
            .unwrap();
            let id = seed["id"].as_str().unwrap().to_owned();
            seeded_id = Some(id.clone());
            request["action"] = json!(action);
            request["input"] = if action.starts_with("classification.") {
                json!({"id": id, "agents": ["Cursor"]})
            } else {
                json!({"id": id, "tags": ["tag"]})
            };
            if action == "tags.set" || action == "classification.set" {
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
        if let Some(id) = seeded_id {
            assert_eq!(page.total, 1);
            let saved = prompt::get(&db, &id).unwrap();
            assert_eq!(saved.current_version, if compatible { 2 } else { 1 });
        } else {
            assert_eq!(page.total, u64::from(compatible));
        }
    }
}

#[test]
fn frame_limit_rejects_oversized_headers_before_reading_or_dispatching() {
    let root = TempDir::new().unwrap();
    let state = Arc::new(state_from_base(root.path()));
    run_startup(&state).unwrap();
    let endpoint = DesktopEndpoint::start(state.clone()).unwrap();
    let events = endpoint.activations();
    let runtime = Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(async {
        const LIMIT: u32 = 16 * 1024 * 1024;
        let mut stream = platform::connect(&state.root_owner().unwrap().identity)
            .await
            .unwrap();
        assert!(compatible_hello(&mut stream).await.unwrap());
        send_hello(&mut stream).await.unwrap();
        assert_eq!(stream.read_u8().await.unwrap(), 1);
        stream.write_u32(LIMIT + 1).await.unwrap();
        stream.flush().await.unwrap();
        let read = timeout(HANDSHAKE, stream.read_u8()).await.unwrap();
        assert!(read.is_err(), "oversized body accepted");

        // An exact-limit header reaches payload decoding; no large fixture or
        // prompt needs to cross a process boundary for the inclusive edge.
        let mut header = &LIMIT.to_be_bytes()[..];
        assert_eq!(
            read_frame(&mut header).await.unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
    });
    assert!(!events.has_changed().unwrap());
    let result = crate::commands::prompt::prompt_search(SearchQuery::default(), &state).unwrap();
    assert_eq!(result.total, 0);
}

#[cfg(windows)]
#[test]
fn foreign_pipe_owner_is_rejected_before_the_greeting() {
    let root = TempDir::new().unwrap();
    let state = Arc::new(state_from_base(root.path()));
    let endpoint = DesktopEndpoint::start(state.clone()).unwrap();
    let owner = &state.root_owner().unwrap().identity;
    let runtime = Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(async {
        for mut address in [owner.clone(), activation_address(owner)] {
            // Compare the real kernel descriptor with the Windows null SID.
            // No other account, token, ACL change or elevation is needed.
            address.user = "S-1-0-0".into();
            let result = platform::connect(&address).await;
            assert_eq!(result.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        }
    });
    assert!(!endpoint.activations().has_changed().unwrap());
}

#[test]
fn helper_admission_expires_before_dispatch_even_when_desktop_is_ready() {
    let directory = TempDir::new().unwrap();
    let state = Arc::new(state_from_base(directory.path()));
    run_startup(&state).unwrap();
    let endpoint = DesktopEndpoint::start(state.clone()).unwrap();
    let gate = state.root_owner().unwrap().identity.admit_helper().unwrap();
    let receipt = directory.path().join("reply.json");
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "helper::ipc::tests::console_child"])
        .env("PROMPTHUB_CHILD_RECEIPT", &receipt)
        .env("PROMPTHUB_CHILD_EXIT", "1")
        .env("PROMPTHUB_TEST_APP_DATA_ROOT", directory.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let start = std::time::Instant::now();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(br#"{"protocolVersion":1,"action":"create","input":{"title":"Blocked","userPrompt":"fixture"}}"#)
        .unwrap();
    let output = child.wait_with_output().unwrap();
    let elapsed = start.elapsed();
    drop(gate);
    assert!(output.status.success(), "{output:?}");
    assert!((Duration::from_secs(2)..Duration::from_secs(4)).contains(&elapsed));
    let reply: Value = serde_json::from_slice(&std::fs::read(receipt).unwrap()).unwrap();
    assert_eq!(reply["error"]["code"], "CONFLICT");
    assert!(!endpoint.activations().has_changed().unwrap());
    let page = crate::commands::prompt::prompt_search(SearchQuery::default(), &state).unwrap();
    assert_eq!(page.total, 0);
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
