use super::*;
use nsh_core::desktop::{WindowMode, WindowState};

#[test]
fn general_and_system_opens_as_one_destination_with_local_save_receipts() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let mut window = workbench(state.state.clone());
    window.press("nav-settings");
    assert_eq!(window.label("nav-general"), "General & System");
    assert!(
        window.nodes[&window.id("nav-general")]
            .accessibility
            .state
            .selected
    );
    assert!(window.find("nav-system").is_none());
    assert!(window.find("nav-updates").is_none());
    window.until(|w| w.find("cache-clear").is_some());
    assert!(window.find("icon-notices").is_some());
    let saved = settings_get(&state).unwrap();
    let initial = saved.auto_save;
    let viewport = window.core.measure(window.id("settings-scroll")).unwrap();
    window.type_text("settings-search", "Launch at startup", 1);
    window.press("settings-result-launch");
    assert_eq!(window.focus, Some(window.id("settings-launch")));
    assert_eq!(settings_get(&state).unwrap(), saved);
    window.press("settings-launch");
    window.until(|w| w.text.values().any(|s| s == "Saved"));
    assert_eq!(
        settings_get(&state).unwrap().launch_at_startup,
        Some(!saved.launch_at_startup.unwrap_or(false))
    );
    assert!(window.find("autosave-saved-on").is_none());
    assert!(window.find("autosave-saved-off").is_none());
    for value in [!initial, initial] {
        let (receipt, stale, checked) = if value {
            ("autosave-saved-on", "autosave-saved-off", Checked::True)
        } else {
            ("autosave-saved-off", "autosave-saved-on", Checked::False)
        };
        assert!(window.find(receipt).is_none());
        window.press("settings-auto-save");
        window.until(|w| w.find(receipt).is_some());
        assert_eq!(window.text[&window.id(receipt)], "Saved");
        assert!(window.find(stale).is_none());
        let switch = &window.nodes[&window.id("settings-auto-save")].accessibility;
        assert_eq!(switch.role, AccessibilityRole::Switch);
        assert_eq!(switch.label.as_deref(), Some("Auto-save"));
        assert!(!switch.state.disabled);
        assert_eq!(switch.state.checked, Some(checked));
        for name in ["settings-auto-save", receipt] {
            let control = window.core.measure(window.id(name)).unwrap();
            assert!(control.frame.size.height.0 > 0.);
            assert!(control.page.y >= viewport.page.y);
            assert!(
                control.page.y + control.frame.size.height
                    <= viewport.page.y + viewport.frame.size.height,
                "{name}: {control:?} {viewport:?}"
            );
        }
        assert_eq!(settings_get(&state).unwrap().auto_save, value);
    }
}

#[test]
fn kubai_notices_are_complete_and_keyboard_readable_without_an_update_source() {
    use sha2::{Digest, Sha256};

    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let mut window = workbench(state.state.clone());
    window.press("nav-settings");
    window.press("nav-appearance");
    window.type_text("settings-search", "Installed", 1);
    window.press("settings-result-version");
    assert_eq!(window.focus, Some(window.id("installed-version")));
    assert!(
        window.nodes[&window.id("nav-general")]
            .accessibility
            .state
            .selected
    );
    assert!(
        window
            .label("installed-version")
            .contains(env!("CARGO_PKG_VERSION"))
    );
    window.type_text("settings-search", "Kubai Icons", 2);
    window.command("enter");
    let toggle = window.id("icon-notices");
    assert_eq!(window.focus, Some(toggle));
    assert!(window.find("icon-reader").is_none());
    assert!(window.nodes[&toggle].focus_stop(true));
    assert_eq!(window.label("icon-notices"), "Kubai Icons licenses");
    window.press("icon-notices");
    let reader = window.id("icon-reader");
    assert_eq!(window.focus, Some(reader));
    assert_eq!(
        window.nodes[&toggle].accessibility.state.expanded,
        Some(true)
    );

    // Published kubai-icons-nsh 0.36.0 LICENSE and THIRD-PARTY-NOTICES.txt (LF).
    for (id, digest) in [
        (
            "icon-license",
            "c9daa1ee13a93e317b7c8a28fe36bcb9960365cd5a01662c215801c38a8b414e",
        ),
        (
            "icon-third-party",
            "4248a1980fafc19e1b67541718ee0810e441727ba8c29981d83c178f39b9b981",
        ),
    ] {
        let visible = window.text[&window.id(id)].replace("\r\n", "\n");
        assert_eq!(hex::encode(Sha256::digest(visible.as_bytes())), digest);
    }
    let viewport = window.id("icon-notices-scroll");
    window.key("icon-reader", "PageDown");
    assert!(window.scroll[&viewport] > 0.);
    window.key("icon-reader", "Home");
    assert_eq!(window.scroll[&viewport], 0.);
    window.press("icon-notices");
    assert!(window.find("icon-reader").is_none());
    assert_eq!(window.focus, Some(toggle));
    assert_eq!(
        window.nodes[&toggle].accessibility.state.expanded,
        Some(false)
    );
}

#[test]
fn data_inputs_keep_window_shortcuts_out_of_composition() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let before = settings_get(&state).unwrap();
    let mut window = workbench(state.state.clone());
    window.press("nav-settings");
    window.press("nav-data-backups");
    window.until(|w| w.find("path-destination").is_some());
    for (provider, fields) in [
        (
            "remote-webdav",
            [
                "remote-endpoint",
                "remote-username",
                "remote-secret",
                "path-destination",
            ],
        ),
        (
            "remote-s3",
            [
                "remote-region",
                "remote-bucket",
                "remote-accesskey",
                "remote-secretkey",
            ],
        ),
    ] {
        window.press(provider);
        for field in fields {
            window.compose_at(field, true);
            for key in ["mod+k", "mod+f", "escape", "mod+n", "mod+shift+l"] {
                assert!(window.binding(key, false).is_none(), "{field}: {key}");
            }
            window.compose_at(field, false);
            assert!(window.binding("mod+k", false).is_some());
        }
    }
    window.compose_at("remote-bucket", true);
    window.press("remote-webdav");
    window.command("mod+f");
    assert_eq!(window.focus, Some(window.id("settings-search")));
    assert_eq!(settings_get(&state).unwrap(), before);
}

#[test]
fn settings_search_focuses_the_matching_zoom_without_applying_it() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let mut window = workbench(state.state.clone());
    window.press("nav-settings");
    window.type_text("settings-search", "150%", 1);
    window.command("enter");
    let zoom = &window.nodes[&window.focus.unwrap()].accessibility;
    assert_eq!(zoom.label.as_deref(), Some("Zoom for this window: 150%"));
    assert!(!zoom.state.selected);
    window.type_text("settings-search", "Zoom for this window", 2);
    window.press("settings-result-zoom");
    let current = &window.nodes[&window.focus.unwrap()].accessibility;
    assert_eq!(current.label.as_deref(), Some("Zoom for this window: 100%"));
    assert!(current.state.selected);
}

#[test]
fn settings_search_focuses_the_matching_close_action_without_saving_it() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let before = settings_get(&state).unwrap().close_action;
    let mut window = workbench(state.state.clone());
    window.press("nav-settings");
    window.type_text("settings-search", "Quit", 1);
    window.press("settings-result-close");
    window.until(|w| w.find("cache-clear").is_some());
    let quit = &window.nodes[&window.focus.unwrap()].accessibility;
    assert_eq!(quit.label.as_deref(), Some("When closing the window: Quit"));
    assert_eq!(quit.state.pressed, Some(Checked::False));
    window.type_text("settings-search", "When closing the window", 2);
    window.command("enter");
    let current = &window.nodes[&window.focus.unwrap()].accessibility;
    assert_eq!(
        current.label.as_deref(),
        Some("When closing the window: Ask every time")
    );
    assert_eq!(current.state.pressed, Some(Checked::True));
    assert_eq!(settings_get(&state).unwrap().close_action, before);
}

fn report_mode(window: &mut Window, mode: WindowMode) {
    let mut state = WindowState::default();
    state.mode = mode;
    window.core.set_environment(nsh_core::element::Environment {
        os: nsh_core::platform::Os::Windows,
        idiom: nsh_core::platform::Idiom::Desktop,
        reduce_motion: true,
        screen_reader: true,
        window_state: Some(state),
        ..Default::default()
    });
    window.render();
}

#[test]
fn settings_search_replaces_stale_window_commands_when_the_mode_changes() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let mut window = workbench(state.state.clone());
    window.press("nav-settings");
    window.type_text("settings-search", "Restore window", 1);
    assert!(window.find("settings-result-windowmax").is_none());
    window.type_text("settings-search", "Maximize", 2);
    let stale = window.id("settings-result-windowmax");
    report_mode(&mut window, WindowMode::Maximized);
    assert!(window.find("settings-result-windowmax").is_none());
    window
        .core
        .component_event(stale, EventKind::Press, &EventPayload::None);
    window.render();
    assert!(
        window.nodes[&window.id("nav-general")]
            .accessibility
            .state
            .selected
    );
    window.type_text("settings-search", "Restore window", 3);
    window.command("enter");
    assert_eq!(window.focus, Some(window.id("window-maximize")));
    assert_eq!(window.label("window-maximize"), "Restore window");
    window.type_text("settings-search", "Exit full screen", 4);
    assert!(window.find("settings-result-fullscreen").is_none());
    report_mode(&mut window, WindowMode::FullScreen);
    assert!(
        window
            .label("settings-result-fullscreen")
            .contains("Exit full screen")
    );
    window.press("settings-result-fullscreen");
    assert_eq!(window.focus, Some(window.id("window-fullscreen")));
    assert_eq!(window.label("window-fullscreen"), "Exit full screen");
    window.type_text("settings-search", "Exit full screen", 5);
    report_mode(&mut window, WindowMode::Normal);
    assert!(window.find("settings-result-fullscreen").is_none());
    assert_eq!(window.label("window-fullscreen"), "Full screen");
}

#[test]
fn settings_search_waits_for_the_system_report_unless_focus_moved() {
    for (move_focus, maximize) in [(false, false), (true, false), (false, true)] {
        let root = tempfile::tempdir().unwrap();
        let state = startup::open(root.path()).unwrap();
        let mut window = workbench(state.state.clone());
        window.press("nav-settings");
        // Return from Appearance while the workspace still owns the write.
        // The new General & System mount cannot request its report yet.
        window.until(|w| w.find("cache-clear").is_some());
        let pool = state.pool.lock().unwrap().clone().unwrap();
        let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
        window.press("settings-auto-save");
        window.press("nav-appearance");
        window.type_text("settings-search", "Database", 1);
        window.press("settings-result-database");
        assert!(window.find("cache-clear").is_none());
        let button = window.id("window-maximize");
        if move_focus {
            window
                .core
                .set_states(button, nsh_core::tailwind::state::FOCUSED);
            window
                .core
                .component_event(button, EventKind::Focus, &EventPayload::None);
            window.focus = Some(button);
            window.render();
        }
        if maximize {
            report_mode(&mut window, WindowMode::Maximized);
            assert_eq!(window.label("window-maximize"), "Restore window");
        }
        drop(held);
        window.until(|w| w.find("cache-clear").is_some());
        if move_focus {
            assert_eq!(window.focus, Some(button));
        } else {
            assert_eq!(
                window.nodes[&window.focus.unwrap()]
                    .accessibility
                    .label
                    .as_deref(),
                Some("Show in folder: Database")
            );
        }
    }
}

#[test]
fn settings_search_opens_a_prerequisite_without_changing_the_theme() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let mut window = workbench(state.state.clone());
    let family = settings_get(&state).unwrap().theme_family;
    window.press("nav-settings");
    window.type_text("settings-search", "Dark variant", 1);
    let result = "settings-result-variant";
    assert!(window.label(result).contains("Catppuccin"));
    window.press(result);
    assert_eq!(window.focus, Some(window.id("settings-prerequisite")));
    assert!(window.label("settings-prerequisite").contains("Catppuccin"));
    assert!(
        window.nodes[&window.id("nav-appearance")]
            .accessibility
            .state
            .selected
    );
    assert_eq!(settings_get(&state).unwrap().theme_family, family);
}

#[test]
fn settings_search_navigates_committed_text_and_reveals_the_real_control() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let mut window = workbench(state.state.clone());
    window.press("nav-settings");
    window.command("mod+f");
    let input = window.id("settings-search");
    assert_eq!(window.focus, Some(input));
    window.compose_at("settings-search", true);
    window.type_text("settings-search", "no such preference", 1);
    assert!(window.find("settings-empty").is_none());
    assert!(window.binding("escape", false).is_none());
    assert!(window.binding("enter", false).is_none());
    window.compose_at("settings-search", false);
    assert!(window.find("settings-empty").is_some());
    window.press("settings-clear");
    assert_eq!(window.focus, Some(input));
    window.type_text("settings-search", "Fluent Blue", 2);
    window.command("escape");
    assert!(window.find("settings-results").is_none());
    assert!(window.find("nav-general").is_some());
    window.type_text("settings-search", "general", 3);
    let list = window.core.measure(window.id("settings-results")).unwrap();
    assert!(
        (56. ..=192.).contains(&list.frame.size.height.0),
        "{list:?}"
    );
    window.command("down");
    assert!(
        window.nodes[&window.id("settings-result-autosave")]
            .accessibility
            .state
            .selected
    );
    window.command("up");
    assert!(
        window.nodes[&window.id("settings-result-language")]
            .accessibility
            .state
            .selected
    );
    window.type_text("settings-search", "color mode", 4);
    window.command("enter");
    assert!(
        window.nodes[&window.focus.unwrap()]
            .accessibility
            .label
            .as_deref()
            .unwrap()
            .starts_with("Color mode:")
    );
    window.type_text("settings-search", "automatic", 1);
    window.command("enter");
    assert_eq!(window.focus, Some(window.id("settings-auto-save")));
    let original = settings_get(&state).unwrap().auto_save;
    window.press("settings-auto-save");
    window.until(|w| w.text.values().any(|s| s == "Saved"));
    assert_eq!(settings_get(&state).unwrap().auto_save, !original);
}

#[test]
fn settings_search_keyboard_reaches_categories_and_nested_controls() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let mut window = workbench(state.state.clone());
    window.press("nav-settings");
    let mut current = window.id("nav-general");
    for (key, target) in [
        ("end", "nav-commands"),
        ("home", "nav-general"),
        ("down", "nav-appearance"),
        ("down", "nav-security"),
        ("down", "nav-data-backups"),
        ("down", "nav-commands"),
        ("home", "nav-general"),
        ("down", "nav-appearance"),
    ] {
        // The mounted host records Focus requests without a platform
        // focus manager. Deliver each transition before the next key.
        window
            .core
            .set_states(current, nsh_core::tailwind::state::FOCUSED);
        window
            .core
            .component_event(current, EventKind::Focus, &EventPayload::None);
        window.render();
        window.command(key);
        window.core.set_states(current, 0);
        window
            .core
            .component_event(current, EventKind::Blur, &EventPayload::None);
        current = window.id(target);
        assert_eq!(window.focus, Some(current));
    }
    window.press("nav-appearance");
    let light = window
        .nodes
        .iter()
        .find(|(_, props)| props.accessibility.label.as_deref() == Some("Color mode: Light"))
        .unwrap()
        .0;
    let light = window.core.measure(*light).unwrap();
    assert!(
        light.page.y.0 + light.frame.size.height.0 <= 800.,
        "{light:?}"
    );
    window.type_text("settings-search", "Add font", 1);
    window.command("enter");
    assert_eq!(
        window.nodes[&window.focus.unwrap()]
            .accessibility
            .label
            .as_deref(),
        Some("Add font")
    );
    window.type_text("settings-search", "Secret access key", 2);
    window.command("enter");
    assert_eq!(window.focus, Some(window.id("settings-prerequisite")));
    assert!(window.label("settings-prerequisite").contains("S3"));
    window.press("nav-back");
    window.until(|w| w.find("search-input").is_some());
}

#[test]
fn settings_search_expands_language_and_rebuilds_hits_after_a_change() {
    let root = tempfile::tempdir().unwrap();
    let desktop = startup::open(root.path()).unwrap();
    let mut window = workbench(desktop.state.clone());
    window.press("nav-settings");
    window.type_text("settings-search", "Deutsch", 1);
    window.command("enter");
    assert_eq!(window.focus, Some(window.id("settings-language-de")));
    window.type_text("settings-search", "Dark variant", 2);
    let old = window.id("settings-result-variant");
    window.press("settings-language-de");
    window.until(|w| w.label("nav-general") == "Allgemein & System");
    window
        .core
        .component_event(old, EventKind::Press, &EventPayload::None);
    window.render();
    assert!(
        window.nodes[&window.id("nav-general")]
            .accessibility
            .state
            .selected
    );
    assert!(window.find("settings-prerequisite").is_none());
    drop(window);
    drop(desktop);
    let reopened = startup::open(root.path()).unwrap();
    assert_eq!(settings_get(&reopened).unwrap().language, "de");
}

#[test]
fn settings_search_finds_each_other_category_without_invoking_an_action() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let access = state.authorization_snapshot().unwrap();
    let mut window = workbench(state.state.clone());
    window.press("nav-settings");
    for (query, id, route, target) in [
        (
            "master password",
            "setup",
            "security",
            "Set master password",
        ),
        (
            "backup folder",
            "bundle",
            "data-backups",
            "Export .prompthub",
        ),
        ("create backup", "create", "data-backups", "Create backup"),
        (
            "absolute path",
            "destination",
            "data-backups",
            "New folder (absolute path)",
        ),
        (
            "notifications",
            "notifications",
            "general",
            "Send test notification",
        ),
        ("key combination", "keys", "commands", "Key combination"),
    ] {
        window.type_text("settings-search", query, 1);
        window.press(&format!("settings-result-{id}"));
        assert!(
            window.nodes[&window.id(&format!("nav-{route}"))]
                .accessibility
                .state
                .selected
        );
        window.until(|w| {
            w.focus
                .and_then(|id| w.nodes.get(&id))
                .is_some_and(|p| p.accessibility.label.as_deref() == Some(target))
        });
    }
    window.type_text("settings-search", "channel", 1);
    window.press("settings-result-channel");
    window.until(|w| w.find("settings-prerequisite").is_some());
    assert!(
        window
            .label("settings-prerequisite")
            .contains("trusted update source")
    );
    assert!(window.find("update-action").is_none());
    window.type_text("settings-search", "Clear cache", 2);
    window.press("settings-result-cache");
    window.until(|w| w.find("cache-clear").is_some());
    assert_eq!(window.focus, Some(window.id("cache-clear")));
    assert!(window.find("cache-confirmation").is_none());
    window.type_text("settings-search", &state.paths.data.to_string_lossy(), 3);
    assert!(window.find("settings-empty").is_some());
    assert_eq!(state.authorization_snapshot().unwrap(), access);
    assert_eq!(std::fs::read_dir(&state.paths.backup).unwrap().count(), 0);
}

#[test]
fn settings_search_discards_old_theme_and_lock_results() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    security_set_master_password("synthetic password".into(), &state).unwrap();
    let mut window = Window::with_context(
        state.state.clone(),
        SearchQuery::default(),
        desktop(nsh_core::platform::Os::Windows).with(WatchAccess),
    );
    window.press("nav-settings");
    window.press("nav-appearance");
    window.type_text("settings-search", "Dark variant", 1);
    let stale = window.id("settings-result-variant");
    press_label(&mut window, "Theme: Catppuccin");
    window.until(|w| !w.nodes.contains_key(&stale));
    window
        .core
        .component_event(stale, EventKind::Press, &EventPayload::None);
    window.render();
    assert!(window.find("settings-prerequisite").is_none());
    window.press("settings-result-variant");
    assert!(
        window.nodes[&window.focus.unwrap()]
            .accessibility
            .label
            .as_deref()
            .unwrap()
            .starts_with("Dark variant:")
    );
    window.type_text("settings-search", "Change password", 2);
    let stale = window.id("settings-result-change");
    security_lock(&state).unwrap();
    let locked = state.authorization_snapshot().unwrap();
    window
        .core
        .component_event(stale, EventKind::Press, &EventPayload::None);
    window.render();
    assert!(
        window.nodes[&window.id("nav-appearance")]
            .accessibility
            .state
            .selected
    );
    window.until(|w| !w.nodes.contains_key(&stale));
    window.press("settings-result-change");
    window.until(|w| w.find("security-unlock").is_some());
    assert_eq!(window.focus, Some(window.id("settings-prerequisite")));
    assert_eq!(state.authorization_snapshot().unwrap(), locked);
}

#[test]
fn settings_search_keeps_a_failed_language_change_recoverable_on_the_destination() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let mut window = workbench(state.state.clone());
    window.press("nav-settings");
    window.press("settings-language");
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let mut held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    let db = held.pop().unwrap();
    db.execute_batch("CREATE TEMP TRIGGER fail_language BEFORE INSERT ON settings BEGIN SELECT RAISE(ABORT, 'blocked'); END;").unwrap();
    window.press("settings-language-fr");
    window.type_text("settings-search", "Zoom for this window", 1);
    window.press("settings-result-zoom");
    let focus = window.focus;
    drop(db);
    window.until(|w| {
        w.text
            .values()
            .any(|s| s == "Change not saved. Previous setting still applies.")
    });
    assert!(window.text.values().any(|s| s == "Language"));
    assert_eq!(window.focus, focus);
    pool.get()
        .unwrap()
        .execute_batch("DROP TRIGGER fail_language")
        .unwrap();
    press_label(&mut window, "Retry saving this preference");
    window.until(|w| w.label("nav-appearance") == "Apparence");
    assert_eq!(settings_get(&state).unwrap().language, "fr");
}

#[test]
fn settings_long_controls_stack_before_clipping_at_double_text_size() {
    for tag in ["fr", "de", "zh-TW"] {
        let root = tempfile::tempdir().unwrap();
        let state = startup::open(root.path()).unwrap();
        let (send, reading) = tokio::sync::watch::channel(Reading::default());
        let mut w = Window::with_context(
            state.state.clone(),
            SearchQuery::default(),
            desktop(nsh_core::platform::Os::Windows)
                .with(tag)
                .with(reading),
        );
        w.core.set_viewport(size(px(1600.), px(900.)));
        w.press("nav-settings");
        w.until(|w| w.find("cache-clear").is_some());
        let first = w.id("settings-editing");
        let next = w.id("settings-version");
        let stacked = |w: &Window| {
            w.core.measure(next).unwrap().page.y > w.core.measure(first).unwrap().page.y
        };
        assert!(!stacked(&w));
        send.send_replace(Reading {
            percent: 200,
            contrast: false,
        });
        w.core.set_font_scale(2.);
        w.until(stacked);
        for width in [800., 761., 720.] {
            w.core.set_viewport(size(px(width), px(600.)));
            w.render();
            let mut pending = vec![
                ("settings-editing", "settings-language"),
                ("settings-editing", "settings-auto-save"),
                ("settings-version", "icon-notices"),
                ("settings-startup", "settings-launch"),
                ("settings-startup", "settings-minimized"),
                ("settings-startup", "window-minimize"),
                ("settings-startup", "window-maximize"),
                ("settings-startup", "window-fullscreen"),
                ("settings-startup", "window-close"),
                ("settings-startup", "window-quit"),
                ("settings-tools", "notification-test"),
                ("settings-tools", "cache-clear"),
            ];
            // NSH culls distant children. Compare in content coordinates as
            // the viewport travels through each enlarged group.
            let mut bounds = Vec::new();
            let detail = w.id("settings-detail");
            let height = w.core.measure(detail).unwrap().frame.size.height.0;
            for offset in (0..height.ceil() as usize).step_by(280) {
                w.scroll_to("settings-scroll", offset as f32);
                let top = w.core.measure(detail).unwrap().page.y;
                pending.retain(|&(group, name)| {
                    let Some(id) = w.find(name) else {
                        return true;
                    };
                    let parent = w.core.measure(w.id(group)).unwrap();
                    let control = w.core.measure(id).unwrap();
                    let rect = Bounds {
                        origin: point(control.page.x, control.page.y - top),
                        size: control.frame.size,
                    };
                    assert!(
                        rect.size.width.0 > 0.
                            && rect.size.height.0 >= 24.
                            && rect.origin.x >= parent.page.x
                            && rect.origin.x + rect.size.width
                                <= parent.page.x + parent.frame.size.width
                            && rect.origin.x + rect.size.width <= px(width)
                            && !bounds.iter().any(|other| rect.intersects(other)),
                        "{tag} {width}: {name} {control:?} in {parent:?}"
                    );
                    bounds.push(rect);
                    false
                });
            }
            assert!(pending.is_empty(), "{tag} {width}: {pending:?}");
            w.scroll_to("settings-scroll", 0.);
        }
    }
}

#[test]
fn settings_search_uses_rendered_catalogs_and_keeps_controls_in_the_client() {
    for tag in prompthub_native::locale::LANGUAGES {
        let root = tempfile::tempdir().unwrap();
        let state = startup::open(root.path()).unwrap();
        let mut window = Window::with_context(
            state.state.clone(),
            SearchQuery::default(),
            desktop(nsh_core::platform::Os::Windows).with(tag),
        );
        window.press("nav-settings");
        let search = window.id("settings-search");
        window.command("mod+f");
        for width in [720., 760., 761., 800., 1600., 720.] {
            window.core.set_viewport(size(px(width), px(600.)));
            window.render();
            assert_eq!(window.focus, Some(search));
            assert_eq!(window.id("settings-search"), search);
            let detail = window.core.measure(window.id("settings-detail")).unwrap();
            let edit = window.core.measure(window.id("settings-editing")).unwrap();
            let version = window.core.measure(window.id("settings-version")).unwrap();
            let startup = window.core.measure(window.id("settings-startup")).unwrap();
            let tools = window.core.measure(window.id("settings-tools")).unwrap();
            assert_eq!(edit.page.x, startup.page.x);
            assert_eq!(version.page.x, tools.page.x);
            assert!(startup.page.y >= edit.page.y + edit.frame.size.height);
            if width == 1600. {
                assert_eq!(version.page.y, edit.page.y);
                assert_eq!(tools.page.y, startup.page.y);
                assert!(version.page.x >= edit.page.x + edit.frame.size.width + px(24.));
                assert!(version.page.x + version.frame.size.width > px(width - 32.));
            } else {
                assert_eq!(version.page.x, edit.page.x);
                assert!(version.page.y >= edit.page.y + edit.frame.size.height);
                assert!(tools.page.y >= startup.page.y + startup.frame.size.height);
            }
            for id in [
                "settings-language",
                "settings-auto-save",
                "settings-launch",
                "notification-test",
                "icon-notices",
                "window-fullscreen",
                "settings-search",
                "nav-back",
            ] {
                let control = window.core.measure(window.id(id)).unwrap();
                assert!(
                    control.page.x.0 >= detail.page.x.0
                        && control.page.x.0 + control.frame.size.width.0 <= width
                        && control.frame.size.height.0 >= 24.,
                    "{tag} {width} {id} {control:?}"
                );
            }
        }
        let labels = crate::preferences::Words::for_tag(tag);
        let copy = prompthub_native::locale::LibraryText::for_tag(tag);
        assert_eq!(window.label("nav-general"), copy.general);
        window.type_text("settings-search", copy.quit_label, 1);
        window.press("settings-result-quit");
        assert_eq!(window.focus, Some(window.id("window-quit")));
        assert_eq!(window.label("window-quit"), copy.quit_label);
        assert!(window.find("window-dialog").is_none());
        for (query, item) in [
            (copy.editing, "autosave"),
            (copy.updates, "licenses"),
            (copy.startup, "launch"),
            (
                crate::preferences::index::CopyText::for_tag(tag).quit_hint,
                "quit",
            ),
            (copy.system, "database"),
            (copy.reading, "zoom"),
            (copy.style, "family"),
        ] {
            window.type_text("settings-search", query, 1);
            assert!(window.find(&format!("settings-result-{item}")).is_some());
        }
        window.type_text("settings-search", labels.solid, 2);
        assert!(window.find("settings-empty").is_some());
        for (count, query) in [labels.fluent_hint, labels.native_glass]
            .into_iter()
            .enumerate()
        {
            window.type_text("settings-search", query, count as u32 + 1);
            assert!(
                window.find("settings-result-glass").is_some(),
                "{tag}: {query}"
            );
        }
        window.press("settings-result-glass");
        assert_eq!(window.text[&window.id("window-material")], labels.solid);
        assert_eq!(
            window.nodes[&window.focus.unwrap()]
                .accessibility
                .label
                .as_deref(),
            Some(labels.solid)
        );
    }
}
