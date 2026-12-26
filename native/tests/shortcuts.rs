#[path = "../src/shortcuts/globals.rs"]
pub mod globals;
#[path = "../src/shortcuts/plan.rs"]
pub mod plan;
#[cfg(windows)]
#[path = "../src/shortcuts/windows.rs"]
pub mod platform;
#[path = "../src/shortcuts/words.rs"]
pub mod words;

use nsh_core::keymap::{KeyBinding, Keymap, Keystroke};
use plan::{Action, Binding, Plan};
use prompthub_core::{
    error::ErrorCode,
    services::window::ShortcutMode::{Global, Local},
};

#[test]
fn editor_commands_cannot_be_shadowed_in_either_scope() {
    for accelerator in [
        " S + mod ",
        "CmdOrCtrl+S",
        "Mod+Mod+s",
        "Mod+F",
        "mod+N",
        "KeyS+CmdOrControl",
        "CommandOrCtrl+KeyN",
        "CommandOrControl+KeyK",
        "Mod+Enter",
        "Return+CmdOrControl",
        "Shift+Mod+L",
    ] {
        for scope in [Local, Global] {
            let error = Binding::parse(Action::Show, scope, accelerator).unwrap_err();
            assert_eq!(error.code, ErrorCode::Conflict, "{accelerator}");
        }
    }
}

#[test]
fn both_scopes_share_the_same_aliases_and_fifty_user_slots() {
    for (first, second) in [
        ("Ctrl+Shift+K", " k + CONTROL + Shift "),
        ("Alt+Enter", "Return+Option"),
        ("Windows+Up", "arrowup+Meta"),
        ("command+J", "Win+J"),
        ("CommandOrControl+J", "j+Mod"),
        ("Ctrl+Digit1", "1+Control"),
        ("Ctrl+Comma", "Ctrl+,"),
    ] {
        let rows = vec![
            Binding::parse(Action::Dashboard, Local, first).unwrap(),
            Binding::parse(Action::Show, Global, second).unwrap(),
        ];
        assert_eq!(Plan::new(rows).unwrap_err().code, ErrorCode::Conflict);
    }
    let mut rows = Vec::new();
    for modifier in ["Ctrl+Alt", "Ctrl+Shift"] {
        for letter in 'A'..='Z' {
            if letter == 'L' {
                continue;
            }
            rows.push(
                Binding::parse(Action::Show, Local, &format!("{modifier}+{letter}")).unwrap(),
            );
        }
    }
    assert_eq!(Plan::new(rows.clone()).unwrap().bindings().len(), 50);
    rows.push(Binding::parse(Action::NewPrompt, Global, "Alt+F9").unwrap());
    assert_eq!(Plan::new(rows).unwrap_err().code, ErrorCode::Validation);
}

#[test]
fn invalid_combinations_cannot_steal_typing_or_window_controls() {
    for key in ["A", "Shift+B", "Ctrl+", "Alt+Shift", "Ctrl+K+L", "Alt+F25"] {
        let error = Binding::parse(Action::NewPrompt, Global, key).unwrap_err();
        assert_eq!(error.code, ErrorCode::Validation, "{key}");
    }
    let reserved = if cfg!(target_os = "macos") {
        ["Cmd+H", "Cmd+M", "Cmd+Q"]
    } else {
        ["Alt+F4", "F11", "Ctrl+Q"]
    };
    for key in reserved {
        let error = Binding::parse(Action::Dashboard, Local, key).unwrap_err();
        assert_eq!(error.code, ErrorCode::Conflict, "{key}");
    }
}

#[test]
fn only_a_focused_non_editing_window_receives_the_first_local_press() {
    let plan = Plan::new(vec![
        Binding::parse(Action::Dashboard, Local, "K + Control + shift").unwrap(),
        Binding::parse(Action::Show, Global, "Alt+F8").unwrap(),
    ])
    .unwrap();
    for enabled in [true, false, true] {
        let options = plan::local_options();
        let local: Vec<_> = plan.local(enabled).collect();
        let keymap = Keymap::new(
            local
                .iter()
                .enumerate()
                .map(|(i, row)| KeyBinding::new(i as u32, row.stroke, options.when, options.repeat))
                .collect(),
        );
        let press = |key: &str, typing, repeat| {
            keymap
                .find(Keystroke::parse_with(key, false).unwrap(), typing, repeat)
                .fired()
                .map(|i| local[i as usize].action)
        };
        assert_eq!(
            press("ctrl+shift+k", false, false),
            enabled.then_some(Action::Dashboard)
        );
        assert_eq!(press("ctrl+shift+k", true, false), None);
        assert_eq!(press("ctrl+shift+k", false, true), None);
        assert_eq!(press("ctrl+k", false, false), None);
        assert_eq!(press("alt+f8", false, false), None);
    }
}

#[test]
fn global_replacement_reuses_live_keys_and_rolls_back_a_partial_failure() {
    use std::{cell::RefCell, collections::HashSet};

    use prompthub_core::error::AppError;

    struct Lease<'a>(i32, &'a RefCell<HashSet<i32>>);

    impl Drop for Lease<'_> {
        fn drop(&mut self) {
            assert!(self.1.borrow_mut().remove(&self.0));
        }
    }

    let live = RefCell::new(HashSet::new());
    let register = |id, stroke: Keystroke| {
        if stroke == Keystroke::parse_with("alt+f5", false).unwrap() {
            return Err(AppError::conflict("Owned by another process"));
        }
        assert!(live.borrow_mut().insert(id), "double registration");
        Ok(Lease(id, &live))
    };
    let local = Binding::parse(Action::Dashboard, Local, "Ctrl+J").unwrap();
    let show = Binding::parse(Action::Show, Global, "Alt+F7").unwrap();
    let mut keys = globals::Hotkeys::default();
    let original = Plan::new(vec![local, show]).unwrap();
    keys.replace(&original, register).unwrap();
    keys.replace(&original, register).unwrap();
    assert_eq!(live.borrow().len(), 1);
    let id = *live.borrow().iter().next().unwrap();
    assert_eq!(keys.action(id), Some(Action::Show));

    let blocked = Plan::new(vec![
        Binding::parse(Action::NewPrompt, Global, "Alt+F6").unwrap(),
        Binding::parse(Action::Dashboard, Global, "Alt+F5").unwrap(),
    ])
    .unwrap();
    assert_eq!(
        keys.replace(&blocked, register).unwrap_err().code,
        ErrorCode::Conflict
    );
    assert_eq!(*live.borrow(), HashSet::from([id]));
    assert_eq!(keys.action(id), Some(Action::Show));

    let remap = Plan::new(vec![
        Binding::parse(Action::Dashboard, Global, "F7+Option").unwrap(),
    ])
    .unwrap();
    keys.replace(&remap, register).unwrap();
    assert_eq!(keys.action(id), Some(Action::Dashboard));
    keys.replace(&Plan::new(vec![local]).unwrap(), register)
        .unwrap();
    assert_eq!(keys.action(id), None);
    assert!(live.borrow().is_empty());
    keys.replace(&original, register).unwrap();
    drop(keys);
    assert!(live.borrow().is_empty());
}

#[cfg(windows)]
#[test]
fn windows_registration_preserves_conflict_permission_and_capability_codes() {
    use windows::Win32::Foundation::{
        ERROR_ACCESS_DENIED, ERROR_HOTKEY_ALREADY_REGISTERED, ERROR_NOT_SUPPORTED,
    };

    for (error, code) in [
        (ERROR_HOTKEY_ALREADY_REGISTERED, ErrorCode::Conflict),
        (ERROR_ACCESS_DENIED, ErrorCode::Unauthorized),
        (ERROR_NOT_SUPPORTED, ErrorCode::CapabilityUnavailable),
    ] {
        assert_eq!(platform::registration_error(error.to_hresult()).code, code);
    }
}

#[test]
fn settings_retain_the_error_code_and_localize_the_recovery() {
    for language in prompthub_native::locale::LANGUAGES {
        let words = words::Words::for_tag(language);
        let conflict = words.failure(ErrorCode::Conflict);
        let unavailable = words.failure(ErrorCode::CapabilityUnavailable);
        assert!(conflict.contains("CONFLICT") && conflict.contains(words.conflict));
        assert!(unavailable.contains("CAPABILITY_UNAVAILABLE"));
        assert!(unavailable.contains(words.unavailable));
        assert_ne!(words.local, words.global);
    }
}
