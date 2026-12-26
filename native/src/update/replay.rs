//! Driven only by migration/native/update/replay.mjs, never in shipped binaries.
use super::*;
use serde_json::{Value, json};
use std::{fs, process::Stdio};

fn invoke(slot: &Path, action: &str, input: Value) -> Value {
    let mut child = Command::new("python")
        .args(["-B", "-I"])
        .arg(slot.join("invoke.py"))
        .env("PROMPTHUB_TEST_INSTALL_ROOT", slot)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    serde_json::to_writer(
        child.stdin.take().unwrap(),
        &json!({"action":action,"input":input,"protocolVersion":1}),
    )
    .unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success(), "launcher failed: {action}");
    let mut reply: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(reply["ok"], true);
    reply["data"].take()
}

#[test]
#[ignore = "two real test-signed releases, disposable Windows tree only"]
fn disposable_windows_update() {
    let root = Path::new(option_env!("PROMPTHUB_FIXTURE_ROOT").unwrap());
    let updater = Updater::configured(root).unwrap();
    let base = crate::startup::base().unwrap();
    let feed = root.join("feed");
    let vectors = root.join("vectors");
    let (old, restored) = updater.recover(&base).unwrap();
    assert!(!restored);
    let old_slot = root.join(&old);
    assert_eq!(
        updater.slot(&old).unwrap().release.version(),
        identity::VERSION
    );
    let selected = || updater.read::<Selection>(CURRENT).unwrap().current;
    let check = |case: &str| {
        fs::copy(vectors.join(format!("{case}.phs")), feed.join("stable.phs")).unwrap();
        updater.check(Channel::Stable)
    };
    assert!(check("same").unwrap().is_none());
    for (case, expected) in [
        ("signature", Failure::Signature),
        ("malformed", Failure::Metadata),
        ("target", Failure::Metadata),
        ("downgrade", Failure::Metadata),
        ("untrusted-key", Failure::Metadata),
    ] {
        assert_eq!(check(case).err(), Some(expected), "{case}");
    }
    for (case, expected) in [
        ("interrupted", Failure::Transport),
        ("tampered", Failure::Integrity),
        ("swapped", Failure::Integrity),
        ("mixed", Failure::Integrity),
        ("launcher", Failure::Integrity),
        ("desktop", Failure::Integrity),
    ] {
        let release = check(case).unwrap().unwrap();
        let package = feed.join(format!("{}.phu", release.manifest.sha256));
        fs::copy(vectors.join(format!("{case}.phu")), &package).unwrap();
        assert_eq!(
            updater.download(release, |_| {}).err(),
            Some(expected),
            "{case}"
        );
        assert_eq!(selected(), old);
        fs::remove_file(package).unwrap();
    }
    let release = check("valid").unwrap().unwrap();
    let new = release.id();
    let version = release.version().to_owned();
    let package = feed.join(format!("{}.phu", release.manifest.sha256));
    fs::copy(vectors.join("valid.phu"), package).unwrap();
    let desktop = crate::startup::open(&base).unwrap();
    let status = invoke(&old_slot, "status", json!({}));
    assert_eq!(status["helperVersion"], identity::VERSION);
    assert_eq!(status["mode"], "online");
    let created = invoke(
        &old_slot,
        "create",
        json!({"title":"Update replay", "userPrompt":"Synthetic library record"}),
    );
    let input = json!({"id":created["id"]});
    let row = invoke(&old_slot, "get", input.clone());
    let mut last = 0;
    let mut verified = false;
    let staged = updater
        .download(release, |step| match step {
            crate::update::Progress::Downloading { received, total } => {
                assert!(received > last && received <= total);
                last = received;
            }
            crate::update::Progress::Verifying => verified = true,
        })
        .unwrap();
    assert!(verified && last > 0);
    updater.request(staged).unwrap();
    assert_eq!(updater.activate(&base, &old), Err(Failure::Busy));
    assert_eq!(selected(), old);
    desktop.shutdown();
    drop(desktop);
    assert_eq!(invoke(&old_slot, "status", json!({}))["mode"], "offline");
    let hold = pin(&root.join(CURRENT), false).unwrap();
    assert_eq!(updater.activate(&base, &old), Err(Failure::Install));
    assert_eq!(selected(), old);
    drop(hold);
    let new_slot = root.join(&new);
    let launcher = new_slot.join("invoke.py");
    let original = fs::read(&launcher).unwrap();
    fs::copy(old_slot.join("invoke.py"), &launcher).unwrap();
    assert_eq!(updater.activate(&base, &old), Err(Failure::Integrity));
    assert_eq!(selected(), old);
    fs::write(&launcher, original).unwrap();
    assert_eq!(updater.activate(&base, &old).unwrap(), new);
    assert_eq!(selected(), new);
    assert_eq!(
        invoke(&new_slot, "status", json!({}))["helperVersion"],
        version
    );
    assert!(invoke(&new_slot, "get", input.clone()) == row);
    // Simulate loss of the supervisor before the new desktop acknowledges readiness.
    assert_eq!(updater.recover(&base).unwrap(), (old.clone(), true));
    assert_eq!(selected(), old);
    assert!(invoke(&old_slot, "get", input) == row);
    fs::remove_file(root.join(REQUEST)).unwrap();
    println!(
        "Verified both release identities and launchers, rejected all vectors, restored the old slot and preserved the same library."
    );
}
