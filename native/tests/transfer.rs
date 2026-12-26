#[path = "../src/transfer/provider.rs"]
mod provider;

use std::time::Duration;

use prompthub_core::{
    commands::{
        security::{security_lock, security_set_master_password},
        settings::{settings_get, settings_update},
    },
    error::ErrorCode,
};
use prompthub_native::startup::open;
use provider::{Draft, Provider, TestOutcome};
use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

fn draft(provider: Provider, endpoint: String) -> Draft {
    Draft {
        provider,
        endpoint,
        username: "fixture-user".into(),
        secret: "fixture-only".into(),
        region: "test-region".into(),
        bucket: "archive".into(),
    }
}

#[test]
fn transfer_redacted_edit_restart_and_rejected_replacement_preserve_other_settings() {
    let root = tempfile::tempdir().unwrap();
    let state = open(root.path()).unwrap();
    let endpoint = "https://storage.invalid";
    let provider = Provider::S3;
    settings_update(
        &json!({
            "language": "fr", "theme": "dark", "closeAction": "minimize",
            "sync": {"enabled": false, "provider": "s3", "autoSync": false,
                     "remotePath": "weekly", "lastSyncAt": "2026-01-01T00:00:00Z"}
        }),
        &state,
    )
    .unwrap();
    assert!(draft(provider, endpoint.into()).save(&state).is_err());
    security_set_master_password("fixture-master".into(), &state).unwrap();
    let saved = draft(provider, endpoint.into()).save(&state).unwrap();
    assert_eq!(saved.has_sync_password, Some(true));
    assert!(saved.sync.as_ref().unwrap().password.is_none());
    let mut edit = Draft::load(provider, &saved);
    assert!(edit.secret.is_empty());
    assert_eq!(edit.bucket, "archive");
    edit.bucket = "second".into();
    security_lock(&state).unwrap();
    let updated = edit.save(&state).unwrap();
    assert_eq!(updated.has_sync_password, Some(true));
    let mut rejected = draft(provider, endpoint.into());
    rejected.secret = "rejected-replacement".into();
    assert_eq!(rejected.save(&state).unwrap_err().code, ErrorCode::Locked);
    let mut switched = draft(Provider::WebDav, "https://dav.invalid".into());
    switched.secret.clear();
    assert!(switched.save(&state).is_err());
    drop(state);
    let state = open(root.path()).unwrap();
    let restored = settings_get(&state).unwrap();
    assert_eq!(restored.language, "fr");
    assert_eq!(restored.theme, "dark");
    assert_eq!(restored.close_action.as_deref(), Some("minimize"));
    assert_eq!(restored.has_sync_password, Some(true));
    let fields = Draft::load(provider, &restored);
    assert_eq!(fields.region, "test-region");
    assert_eq!(fields.endpoint, endpoint);
    assert_eq!(fields.bucket, "second");
    assert!(fields.secret.is_empty());
    let sync = restored.sync.unwrap();
    assert_eq!(sync.remote_path.as_deref(), Some("weekly"));
    assert_eq!(sync.auto_sync, Some(false));
    assert!(!sync.enabled);
    assert!(sync.password.is_none());
    assert_eq!(sync.last_sync_at.as_deref(), Some("2026-01-01T00:00:00Z"));
}

#[test]
fn transfer_webdav_keeps_masked_secret_for_path_edit_not_another_origin() {
    let root = tempfile::tempdir().unwrap();
    let state = open(root.path()).unwrap();
    security_set_master_password("fixture-master".into(), &state).unwrap();
    let saved = draft(Provider::WebDav, "https://dav.invalid/first".into())
        .save(&state)
        .unwrap();
    let mut form = Draft::load(Provider::WebDav, &saved);
    assert!(form.secret.is_empty());
    assert_eq!(form.username, "fixture-user");
    form.endpoint = "https://dav.invalid:443/second".into();
    security_lock(&state).unwrap();
    let edited = form.save(&state).unwrap();
    assert_eq!(edited.has_sync_password, Some(true));
    let mut invalid = Draft::load(Provider::WebDav, &edited);
    invalid.endpoint = "https://other.invalid/third".into();
    assert_eq!(
        invalid.save(&state).unwrap_err().code,
        ErrorCode::Unauthorized
    );
    drop(state);
    let reopened = open(root.path()).unwrap();
    let saved = settings_get(&reopened).unwrap();
    assert_eq!(saved.has_sync_password, Some(true));
    let form = Draft::load(Provider::WebDav, &saved);
    assert_eq!(form.endpoint, "https://dav.invalid:443/second");
    assert!(form.secret.is_empty());
}

#[tokio::test]
async fn transfer_connections_fail_closed_before_io_and_reject_redirects() {
    let root = tempfile::tempdir().unwrap();
    let state = open(root.path()).unwrap();
    let source = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", source.local_addr().unwrap());
    let timeout = Duration::from_secs(2);
    let providers = [Provider::WebDav, Provider::S3];
    for provider in providers {
        let mut missing = draft(provider, url.clone());
        missing.secret.clear();
        assert_eq!(missing.test(&state, timeout).await, TestOutcome::Invalid);
        let mut forged = draft(provider, url.clone());
        forged.secret = "ENC::fixture".into();
        assert_eq!(forged.test(&state, timeout).await, TestOutcome::Invalid);
        for invalid in ["", "file:///private", "https://name:secret@127.0.0.1"] {
            let config = draft(provider, invalid.into());
            assert_eq!(config.test(&state, timeout).await, TestOutcome::Invalid);
        }
        let config = draft(provider, url.clone());
        assert_eq!(config.test(&state, timeout).await, TestOutcome::Blocked);
    }
    // Only the synthetic library opts into loopback for the controlled I/O peer.
    settings_update(&json!({"allowPrivateNetwork": true}), &state).unwrap();
    let redirect = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let target = redirect.local_addr().unwrap();
    for provider in providers {
        for (status, expected) in [
            (403, TestOutcome::Denied),
            (307, TestOutcome::Redirect),
            (0, TestOutcome::Timeout),
            (200, TestOutcome::Connected),
        ] {
            let config = draft(provider, url.clone());
            let deadline = if status == 0 {
                Duration::from_millis(250)
            } else {
                timeout
            };
            let server = async {
                let (stream, _) = source.accept().await.unwrap();
                let mut stream = BufReader::new(stream);
                let mut line = String::new();
                stream.read_line(&mut line).await.unwrap();
                match provider {
                    Provider::WebDav => assert!(line.starts_with("PROPFIND ")),
                    Provider::S3 => assert!(line.starts_with("HEAD /archive")),
                }
                let mut length = 0;
                loop {
                    line.clear();
                    assert_ne!(stream.read_line(&mut line).await.unwrap(), 0);
                    if line == "\r\n" {
                        break;
                    }
                    if let Some(size) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                        length = size.trim().parse().unwrap();
                    }
                }
                stream.read_exact(&mut vec![0; length]).await.unwrap();
                if status != 0 {
                    let (status, body) = if status == 200 && provider == Provider::WebDav {
                        (
                            207,
                            r#"<multistatus xmlns="DAV:"><response><href>/</href><propstat><status>HTTP/1.1 200 OK</status><prop><resourcetype><collection/></resourcetype></prop></propstat></response></multistatus>"#,
                        )
                    } else {
                        (status, "")
                    };
                    let response = format!(
                        "HTTP/1.1 {status} Fixture\r\nLocation: http://{target}/reject\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    stream.write_all(response.as_bytes()).await.unwrap();
                }
                // Keep the socket open without responding in the timeout case.
                stream
            };
            let run = async { tokio::join!(config.test(&state, deadline), server) };
            tokio::select! {
                (outcome, _) = run => assert_eq!(outcome, expected),
                _ = redirect.accept() => panic!("redirect reached the second origin"),
                _ = tokio::time::sleep(Duration::from_secs(3)) => panic!("fixture deadline elapsed"),
            }
        }
    }
}
