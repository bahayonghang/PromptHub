use super::*;
use ed25519_dalek::{Signer, SigningKey};
use serde_json::{Value, json};
use sha2::Digest;

fn signer() -> SigningKey {
    let mut seed = [0; 32];
    getrandom::fill(&mut seed).unwrap();
    SigningKey::from_bytes(&seed)
}

fn manifest(version: &str) -> Value {
    let parts = ["desktop", "helper", "launcher"].map(|role| {
        json!({"role":role, "version":version, "size":1, "sha256":hex::encode(sha2::Sha256::digest(b"x"))})
    });
    json!({"app":"com.prompthub.desktop", "version":version, "channel":"stable", "os":"windows", "arch":"x86_64", "package":"windows-x86_64-pair-v1", "protocol":1,"size":3, "sha256":hex::encode(sha2::Sha256::digest(b"xxx")), "parts":parts})
}

fn signed(key: &SigningKey, value: &Value) -> Vec<u8> {
    let bytes = serde_json::to_vec(value).unwrap();
    [key.sign(&bytes).to_bytes().as_slice(), &bytes].concat()
}

#[test]
fn rejects_invalid_build_inputs_before_requesting_a_manifest() {
    for bad in [
        None,
        Some(""),
        Some("PLACEHOLDER"),
        Some("junk"),
        Some("00".repeat(32).as_str()),
    ] {
        assert_eq!(public_key(bad), Err(Failure::Unavailable));
    }
    #[cfg(not(feature = "update-fixture"))]
    for host in [
        "updates.prompthub.example.com",
        "example.org",
        "localhost",
        "127.1",
        "::1",
        "user@feed.net",
        "feed.net/",
        "feed.net:443",
        "test.invalid",
    ] {
        assert!(matches!(feed(Some(host)), Err(Failure::Unavailable)));
    }
}

#[test]
fn check_trusts_only_local_signer_and_exact_target_and_release() {
    let dir = tempfile::tempdir().unwrap();
    let key = signer();
    let updater = Updater {
        root: dir.path().into(),
        source: Source::Fixture,
        key: key.verifying_key(),
    };
    let feed = dir.path().join("feed");
    std::fs::create_dir(&feed).unwrap();
    let check = |bytes| {
        std::fs::write(feed.join("stable.phs"), bytes).unwrap();
        updater
            .check(Channel::Stable)
            .map(|found| found.map(|r| r.version().to_owned()))
    };
    assert_eq!(
        check(signed(&key, &manifest(env!("CARGO_PKG_VERSION")))),
        Ok(None)
    );
    let good = manifest("2.0.0");
    assert_eq!(check(signed(&key, &good)), Ok(Some("2.0.0".to_owned())));
    assert_eq!(check(signed(&signer(), &good)), Err(Failure::Signature));
    for (field, value) in [
        ("app", json!("other")),
        ("os", json!("linux")),
        ("arch", json!("aarch64")),
        ("package", json!("msi")),
        ("channel", json!("preview")),
        ("size", json!(5)),
        ("sha256", json!("bad")),
        ("protocol", json!(2)),
        ("key", json!("new")),
    ] {
        let mut bad = good.clone();
        bad[field] = value;
        assert_eq!(check(signed(&key, &bad)), Err(Failure::Metadata), "{field}");
    }
    let mut mixed = good;
    mixed["parts"][1]["version"] = json!("1.0.0");
    assert_eq!(check(signed(&key, &mixed)), Err(Failure::Metadata));
    for version in ["0.1.0", "2.0.0-beta", "1.0.0+rebuilt", "../2"] {
        assert_eq!(
            check(signed(&key, &manifest(version))),
            Err(Failure::Metadata)
        );
    }
}

#[test]
fn receiving_all_bytes_never_authorizes_installation() {
    let dir = tempfile::tempdir().unwrap();
    let key = signer();
    let updater = Updater {
        root: dir.path().into(),
        source: Source::Fixture,
        key: key.verifying_key(),
    };
    let feed = dir.path().join("feed");
    std::fs::create_dir(&feed).unwrap();
    let good = manifest("2.0.0");
    std::fs::write(feed.join("stable.phs"), signed(&key, &good)).unwrap();
    let package = feed.join(format!("{}.phu", good["sha256"].as_str().unwrap()));
    for (data, failure) in [
        (b"xx".as_slice(), Failure::Transport),
        (b"xxy", Failure::Integrity),
        (b"xxxx", Failure::Integrity),
        (b"xxx", Failure::Integrity),
    ] {
        let mut progress = Vec::new();
        std::fs::write(&package, data).unwrap();
        let release = updater.check(Channel::Stable).unwrap().unwrap();
        let result = updater.download(release, |step| progress.push(step));
        assert_eq!(result.err(), Some(failure));
        if data.len() == 3 {
            assert_eq!(progress.last(), Some(&Progress::Verifying));
        }
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}

#[test]
fn busy_owner_and_unsigned_current_cannot_switch_program_files() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    std::fs::create_dir(&app).unwrap();
    let updater = Updater {
        root: dir.path().into(),
        source: Source::Fixture,
        key: signer().verifying_key(),
    };
    let current = dir.path().join("current.json");
    let invalid = br#"{"current":"../out","previous":null}"#;
    std::fs::write(&current, invalid).unwrap();
    let owner = ownership::try_acquire(&app).unwrap().unwrap();
    assert_eq!(updater.recover(&app).err(), Some(Failure::Busy));
    drop(owner);
    assert_eq!(updater.recover(&app).err(), Some(Failure::Install));
    assert_eq!(std::fs::read(&current).unwrap(), invalid);
}
