#[cfg(windows)]
#[path = "../src/system/windows.rs"]
pub mod platform;
#[path = "../src/system/work.rs"]
pub mod work;

use std::{fs, path::Path, time::Duration};

use prompthub_core::{
    commands::{
        settings::{settings_get, settings_update},
        startup::{run_startup, state_from_base},
    },
    error::AppError,
    services::window::CloseAction,
    state::AppState,
};

fn library() -> (tempfile::TempDir, AppState) {
    let root = tempfile::tempdir().unwrap();
    let state = state_from_base(root.path());
    run_startup(&state).unwrap();
    (root, state)
}

#[test]
fn shell_only_receives_admitted_canonical_runtime_folders() {
    let (root, state) = library();
    let open = |path: &Path| {
        work::open(&state, path, |_| panic!("unauthorized dispatch"))
            .unwrap_err()
            .code_str()
    };
    let outside = root.path().join("outside");
    fs::create_dir(&outside).unwrap();
    let executable = state.paths.media.join("unsafe.CmD");
    fs::write(&executable, "fixture").unwrap();
    assert_eq!(open(&outside), "VALIDATION");
    assert_eq!(open(&outside.join("..").join("media")), "VALIDATION");
    assert_eq!(open(&executable), "VALIDATION");
    assert_eq!(open(&state.paths.log.join("absent")), "NOT_FOUND");
    let mut dispatched = None;
    work::open(&state, &state.paths.media, |path| {
        assert!(state.begin_handoff(Duration::ZERO).is_err());
        dispatched = Some(path.to_owned());
        Ok(())
    })
    .unwrap();
    assert_eq!(dispatched, Some(state.paths.media.canonicalize().unwrap()));
    let _handoff = state.begin_handoff(Duration::ZERO).unwrap();
    assert_eq!(open(&state.paths.log), "CONFLICT");
}

#[test]
fn login_registration_and_close_action_do_not_change_general_startup_preferences() {
    let (_root, state) = library();
    let original = settings_update(
        &serde_json::json!({"launchAtStartup": false, "minimizeOnLaunch": true}),
        &state,
    )
    .unwrap();
    let mut registered = false;
    work::set_login(&state, true, |enabled| {
        assert!(state.begin_handoff(Duration::ZERO).is_err());
        registered = enabled;
        Ok(registered)
    })
    .unwrap();
    assert!(registered);
    assert_eq!(settings_get(&state).unwrap(), original);
    let saved = work::set_close(&state, CloseAction::Minimize).unwrap();
    assert_eq!(saved.close_action.as_deref(), Some("minimize"));
    assert_eq!(saved.minimize_on_launch, Some(true));
    assert_eq!(saved.launch_at_startup, Some(false));
    let conflict = work::set_login(&state, false, |_| Err(AppError::conflict("foreign entry")));
    assert_eq!(conflict.unwrap_err().code_str(), "CONFLICT");
    assert_eq!(settings_get(&state).unwrap(), saved);
    state
        .begin_handoff(Duration::ZERO)
        .unwrap()
        .pending_restart();
    let denied = work::set_login(&state, false, |_| panic!("read-only"));
    assert_eq!(denied.unwrap_err().code_str(), "CONFLICT");
}

#[test]
fn unverified_login_change_does_not_report_success() {
    let (_root, state) = library();
    let result = work::set_login(&state, true, |_| Ok(false));
    assert_eq!(result.unwrap_err().code_str(), "CONFLICT");
}

#[cfg(windows)]
#[test]
fn login_owns_only_the_exact_quoted_command() {
    use windows::Win32::System::Registry::{REG_EXPAND_SZ, REG_SZ};
    let command = platform::login_command(Path::new(r"C:\Program Files\PromptHub.exe")).unwrap();
    let bytes = |text: &str| {
        text.encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect::<Vec<_>>()
    };
    assert_eq!(command, bytes("\"C:\\Program Files\\PromptHub.exe\"\0"));
    for (kind, value) in [
        (REG_SZ, bytes("\"C:\\another.exe\"\0")),
        (REG_SZ, bytes("\"C:\\Program Files\\PromptHub.exe\"\0other")),
        (REG_EXPAND_SZ, command.clone()),
    ] {
        let error = platform::check_login(&command, kind, &value).unwrap_err();
        assert_eq!(error.code_str(), "CONFLICT");
    }
    platform::check_login(&command, REG_SZ, &command).unwrap();
}

#[test]
fn notification_checks_admission_and_limits_before_delivery() {
    let state = AppState::default();
    let notify = |title: &str| {
        work::notify(&state, title, "body", |_| panic!("unexpected OS request"))
            .unwrap_err()
            .code_str()
    };
    assert_eq!(notify("test"), "INTERNAL");
    state.set_ready(true);
    assert_eq!(notify(&"a".repeat(257)), "VALIDATION");
    let _handoff = state.begin_handoff(Duration::ZERO).unwrap();
    assert_eq!(notify("test"), "CONFLICT");
}

#[cfg(windows)]
#[test]
fn disabled_toasts_are_denials_and_missing_manifest_is_unavailable() {
    use windows::UI::Notifications::NotificationSetting as Setting;
    let (_root, state) = library();
    let denied = |setting| {
        work::notify(&state, "PromptHub", "test", |_| {
            platform::permission(setting)
        })
        .unwrap_err()
        .code_str()
    };
    assert_eq!(denied(Setting::DisabledForApplication), "UNAUTHORIZED");
    assert_eq!(denied(Setting::DisabledForUser), "UNAUTHORIZED");
    assert_eq!(denied(Setting::DisabledByGroupPolicy), "UNAUTHORIZED");
    assert_eq!(
        denied(Setting::DisabledByManifest),
        "CAPABILITY_UNAVAILABLE"
    );
}

#[test]
fn cache_confirmation_cannot_move_between_libraries_or_survive_handoff() {
    let (_root, state) = library();
    let (_other_root, other) = library();
    let consent = state.authorization_snapshot().unwrap();
    let deny = |state: &AppState| {
        work::with_cache(state, Some(consent), |_| {
            panic!("unexpected cache operation")
        })
        .unwrap_err()
        .code_str()
    };
    assert_eq!(deny(&other), "UNAUTHORIZED");
    state
        .begin_handoff(Duration::ZERO)
        .unwrap()
        .pending_restart();
    assert_eq!(deny(&state), "CONFLICT");
}

#[test]
fn cache_operations_are_scoped_and_hold_admission_until_completion() {
    let (_root, state) = library();
    let dir = state.paths.data.join("cache");
    fs::create_dir(&dir).unwrap();
    let consent = state.authorization_snapshot().unwrap();
    for intent in [None, Some(consent)] {
        let mut target = None;
        work::with_cache(&state, intent, |path| {
            assert!(state.begin_handoff(Duration::ZERO).is_err());
            target = Some(path.to_owned());
            Ok(0)
        })
        .unwrap();
        assert_eq!(target.as_ref(), Some(&dir));
    }
}

#[cfg(windows)]
#[test]
fn junctions_cannot_redirect_cache_or_escape_open_path_checks() {
    let (root, state) = library();
    fs::create_dir(root.path().join("outside")).unwrap();
    fs::create_dir(state.paths.media.join("blocked.EXE")).unwrap();
    for (alias, target) in [
        ("data\\cache", "outside"),
        ("data\\link", "media\\blocked.EXE"),
        ("data\\escape", "outside"),
        ("outside\\in", "media"),
    ] {
        let result = std::process::Command::new("cmd.exe")
            .args(["/d", "/c", "mklink", "/J", alias, target])
            .current_dir(root.path())
            .output()
            .unwrap();
        assert!(result.status.success());
    }
    for alias in ["data\\link", "data\\escape", "outside\\in"] {
        let result = work::open(&state, &root.path().join(alias), |_| {
            panic!("unexpected open")
        });
        assert_eq!(result.unwrap_err().code_str(), "VALIDATION");
    }
    let consent = state.authorization_snapshot().unwrap();
    for intent in [None, Some(consent)] {
        let result = work::with_cache(&state, intent, |_| panic!("redirected cache"));
        assert_eq!(result.unwrap_err().code_str(), "VALIDATION");
    }
}
