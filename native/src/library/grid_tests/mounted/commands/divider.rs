use super::*;
use nsh_core::TouchPhase;

const DIVIDER: &str = "workbench-divider";

// On Windows even a short-lived reader can prevent atomic replacement of the
// previous preference. Observe the window's shutdown barrier before opening it.
fn writing_window(state: Arc<AppState>) -> (Window, Arc<std::sync::atomic::AtomicBool>) {
    let busy = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let window = Window::with_context(
        state,
        by_title(),
        desktop(nsh_core::platform::Os::Windows).with(TrackWrites(busy.clone())),
    );
    (window, busy)
}

fn saved(
    window: &mut Window,
    busy: &std::sync::atomic::AtomicBool,
    path: &std::path::Path,
    expected: &str,
) {
    window.until(|_| !busy.load(std::sync::atomic::Ordering::Relaxed));
    assert!(window.find("navigation-width-error").is_none());
    assert_eq!(std::fs::read_to_string(path).unwrap(), expected);
}

fn width(window: &Window) -> f32 {
    window
        .core
        .measure(window.id("workbench-rail"))
        .unwrap()
        .frame
        .size
        .width
        .0
}

#[test]
fn divider_adjusts_the_main_rail_from_the_keyboard_and_accessibility_tree() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let mut window = workbench(state.state.clone());
    let id = window.id(DIVIDER);
    assert_eq!(window.label(DIVIDER), "Navigation width");
    let ax = &window.nodes[&id].accessibility;
    assert_eq!(ax.role, AccessibilityRole::Adjustable);
    let value = ax.value.as_ref().unwrap();
    assert_eq!(
        (value.min, value.now, value.max),
        (Some(184.), Some(232.), Some(719.))
    );
    window.key(DIVIDER, "ArrowRight");
    assert_eq!(width(&window), 240.);
    window.key(DIVIDER, "ArrowLeft");
    assert_eq!(width(&window), 232.);
    for (action, expected) in [
        ("decrement", 224.),
        ("increment", 232.),
        ("increment", 240.),
    ] {
        assert!(window.core.component_event(
            id,
            EventKind::AccessibilityAction,
            &EventPayload::Map(vec![("actionName", PayloadValue::Str(action.into()))])
        ));
        window.render();
        assert_eq!(width(&window), expected);
        assert_eq!(
            window.nodes[&id].accessibility.value.as_ref().unwrap().now,
            Some(expected)
        );
    }
    window.press("nav-dashboard");
    assert_eq!(width(&window), 240.);
    window.press("nav-settings");
    assert_eq!(width(&window), 240.);
    window.key(DIVIDER, "ArrowRight");
    assert_eq!(width(&window), 248.);
    window.key(DIVIDER, "Home");
    window.press("nav-back");
    assert_eq!(width(&window), 232.);
}

fn pointer(window: &mut Window, phase: TouchPhase, x: f32) {
    window.pointer(window.id(DIVIDER), phase, point(px(x), px(100.)));
}

#[test]
fn commands_drag_owns_escape_before_both_search_fields_and_never_saves() {
    use TouchPhase::*;
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let path = state.config_path.with_file_name("native-navigation-width");
    let (mut w, busy) = writing_window(state.state.clone());
    w.command("mod+k");
    let input = w.id("commands-input");
    w.type_text("commands-input", "Atlas", 1);
    for settings in [false, true] {
        if settings {
            w.command("mod+f");
            w.type_text("settings-search", "key combination", 1);
        }
        pointer(&mut w, Start, 232.);
        pointer(&mut w, Move, 308.);
        assert_eq!(width(&w), 308.);
        for key in ["mod+k", "mod+f", "enter", "down"] {
            assert!(w.binding(key, false).is_none(), "{key}");
        }
        w.command("escape");
        pointer(&mut w, End, 310.);
        assert_eq!(width(&w), 232.);
        assert_eq!(w.id("commands-input"), input);
        assert_eq!(w.find("settings-result-keys").is_some(), settings);
        assert!(!busy.load(std::sync::atomic::Ordering::Acquire));
        assert!(!path.exists());
    }
    w.command("escape");
    assert!(w.find("settings-results").is_none());
    w.command("mod+k");
    w.command("escape");
    assert_eq!(w.focus, Some(input));
    w.command("escape");
    assert!(w.find("search-input").is_some());
}

#[test]
fn divider_drag_follows_each_destination_and_reopens_at_the_settings_width() {
    use TouchPhase::*;
    let root = tempfile::tempdir().unwrap();
    {
        let state = startup::open(root.path()).unwrap();
        let path = state.config_path.with_file_name("native-navigation-width");
        let (mut window, busy) = writing_window(state.state.clone());
        for (route, start, end) in [
            ("nav-library", 232., 304.),
            ("nav-dashboard", 304., 190.),
            ("nav-settings", 190., 410.),
        ] {
            window.press(route);
            assert_eq!(width(&window), start, "{route}");
            let edge = window.core.measure(window.id(DIVIDER)).unwrap();
            assert_eq!(edge.frame.size.width.0, 12.);
            assert_eq!(edge.page.x.0, start - 6.);
            assert_eq!(edge.page.y.0, 0.);
            assert_eq!(edge.frame.size.height.0, 800.);
            pointer(&mut window, Start, start);
            pointer(&mut window, Move, end - 3.);
            assert_eq!(width(&window), end - 3.);
            pointer(&mut window, End, end);
            assert_eq!(width(&window), end);
            let content = window.core.measure(window.id("workbench-content")).unwrap();
            assert_eq!(content.page.x.0, end);
            assert_eq!(content.frame.size.width.0, 1200. - end);
        }
        saved(&mut window, &busy, &path, "410");
    }
    let state = startup::open(root.path()).unwrap();
    let mut window = workbench(state.state.clone());
    assert_eq!(width(&window), 410.);
    window.press("nav-settings");
    assert_eq!(width(&window), 410.);
}

#[test]
fn divider_tracks_the_captured_pointer_until_release_escape_or_interruption() {
    use TouchPhase::*;
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let mut window = workbench(state.state.clone());
    let search = window.id("search-input");
    window
        .core
        .set_states(search, nsh_core::tailwind::state::FOCUSED);
    window.focus = Some(search);
    let target = window.id(DIVIDER);
    let bounds = window.core.measure(target).unwrap();
    assert!(bounds.frame.size.width.0 >= 8.);
    assert_eq!(bounds.frame.size.height.0, 800.);
    assert!(bounds.page.x.0 < 232. && bounds.page.x.0 + bounds.frame.size.width.0 > 232.);
    pointer(&mut window, Start, 229.);
    for (x, expected) in [(270., 273.), (0., 184.), (1400., 719.), (498., 501.)] {
        pointer(&mut window, Move, x);
        assert_eq!(width(&window), expected);
        assert_eq!(window.focus, Some(search));
        assert_eq!(window.id(DIVIDER), target);
    }
    pointer(&mut window, End, 550.);
    assert_eq!(width(&window), 553.);
    for escape in [true, false] {
        pointer(&mut window, Start, 553.);
        pointer(&mut window, Move, 299.);
        assert_eq!(width(&window), 299.);
        if escape {
            window.command("escape");
            pointer(&mut window, Move, 337.);
            pointer(&mut window, End, 337.);
        } else {
            pointer(&mut window, Cancel, 299.);
        }
        assert_eq!(width(&window), 553.);
    }
}

// GPUI emits Touch before PressDown on grant, then Touch before PressUp
// and Press on release. Include a late Press even for a rejected drag.
fn divider_click(window: &mut Window, clicks: u32, moves: &[f32], end: f32) -> f32 {
    let start = width(window);
    let dispatch = |window: &mut Window, kind, x| {
        let press = PressEvent {
            clicks,
            page_position: point(px(x), px(100.)),
            ..Default::default()
        };
        window
            .core
            .component_event(window.id(DIVIDER), kind, &EventPayload::Press(press));
        window.render();
    };
    pointer(window, TouchPhase::Start, start);
    dispatch(window, EventKind::PressDown, start);
    for &x in moves {
        pointer(window, TouchPhase::Move, x);
        assert_eq!(width(window), x);
    }
    pointer(window, TouchPhase::End, end);
    dispatch(window, EventKind::PressUp, end);
    let released = width(window);
    dispatch(window, EventKind::Press, end);
    released
}

#[test]
fn divider_double_click_restores_default_despite_small_pointer_motion() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let path = state.config_path.with_file_name("native-navigation-width");
    let (mut window, busy) = writing_window(state.state.clone());
    pointer(&mut window, TouchPhase::Start, 232.);
    pointer(&mut window, TouchPhase::End, 319.);
    divider_click(&mut window, 1, &[], 319.);
    assert_eq!(width(&window), 319.);
    assert_eq!(divider_click(&mut window, 2, &[318.], 318.), 319.);
    assert_eq!(width(&window), 232.);
    saved(&mut window, &busy, &path, "232");
}

#[test]
fn divider_keeps_fine_drags_and_rejects_late_clicks_after_a_drag_returns() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let mut window = workbench(state.state.clone());
    divider_click(&mut window, 1, &[233.], 233.);
    assert_eq!(width(&window), 233.);
    divider_click(&mut window, 2, &[360., 233.], 233.);
    assert_eq!(width(&window), 233.);
    divider_click(&mut window, 2, &[380., 234.], 234.);
    assert_eq!(width(&window), 234.);
    divider_click(&mut window, 1, &[], 234.);
    divider_click(&mut window, 2, &[], 234.);
    assert_eq!(width(&window), 232.);
}

fn display_scale(window: &mut Window, scale: f32) {
    window.core.set_environment(nsh_core::element::Environment {
        os: nsh_core::platform::Os::Windows,
        idiom: nsh_core::platform::Idiom::Desktop,
        pixel_ratio: scale,
        reduce_motion: true,
        screen_reader: true,
        ..Default::default()
    });
    window.render();
}

#[test]
fn settings_groups_reflow_during_drag_without_replacing_a_composing_owner_or_its_save() {
    use TouchPhase::*;
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let initial = settings_get(&state).unwrap().auto_save;
    let (send, reading) = tokio::sync::watch::channel(Reading::default());
    let mut w = Window::with_context(
        state.state.clone(),
        by_title(),
        desktop(nsh_core::platform::Os::Windows).with(reading),
    );
    w.core.set_viewport(size(px(1600.), px(600.)));
    w.press("nav-settings");
    w.until(|w| w.find("cache-clear").is_some());
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    w.press("settings-auto-save");
    let control = w.id("settings-auto-save");
    let scroll = w.id("settings-scroll");
    let input = w.id("settings-search");
    w.command("mod+f");
    w.core.set_states(input, nsh_core::tailwind::state::FOCUSED);
    w.core
        .component_event(input, EventKind::Focus, &EventPayload::None);
    w.compose_at("settings-search", true);
    w.type_text("settings-search", "Kubai Icons", 1);
    w.scroll_to("settings-scroll", 48.);
    let applied = w.applied.get(&scroll).copied();
    let order = |w: &Window| {
        w.order
            .iter()
            .filter_map(|id| {
                let node = w.nodes.get(id)?;
                node.focus_stop(true).then_some(*id)
            })
            .collect::<Vec<_>>()
    };
    let tab = order(&w);
    let wide = |w: &Window| {
        let first = w.core.measure(w.id("settings-editing")).unwrap();
        let next = w.core.measure(w.id("settings-version")).unwrap();
        next.page.x > first.page.x && next.page.y == first.page.y
    };
    assert!(wide(&w));
    pointer(&mut w, Start, 232.);
    for (x, expected) in [(820., false), (232., true)] {
        pointer(&mut w, Move, x);
        assert_eq!(width(&w), x);
        assert_eq!(wide(&w), expected);
        assert_eq!(order(&w), tab);
        assert_eq!(w.id("settings-auto-save"), control);
        assert!(w.nodes[&control].accessibility.state.disabled);
        assert!(w.text.values().any(|s| s == "Saving…"));
        assert_eq!(w.id("settings-search"), input);
        assert_eq!(w.focus, Some(input));
        assert!(w.find("settings-results").is_none());
        assert_eq!(w.id("settings-scroll"), scroll);
        assert_eq!(w.applied.get(&scroll).copied(), applied);
    }
    pointer(&mut w, End, 232.);
    send.send_replace(Reading {
        percent: 200,
        contrast: true,
    });
    w.core.set_font_scale(2.);
    w.until(|w| !wide(w));
    assert!(w.binding("enter", false).is_none());
    assert_eq!(w.id("settings-search"), input);
    assert_eq!(w.focus, Some(input));
    w.press("settings-auto-save");
    drop(held);
    let receipt = if initial {
        "autosave-saved-off"
    } else {
        "autosave-saved-on"
    };
    w.until(|w| w.find(receipt).is_some());
    send.send_replace(Reading::default());
    w.core.set_font_scale(1.);
    w.until(wide);
    assert_eq!(w.id("settings-scroll"), scroll);
    assert_eq!(w.applied.get(&scroll).copied(), applied);
    assert_eq!(w.id("settings-search"), input);
    assert_eq!(w.focus, Some(input));
    assert_eq!(w.text[&w.id(receipt)], "Saved");
    assert!(w.find("settings-results").is_none());
    w.compose_at("settings-search", false);
    let background = w.fills[&w.id("workbench-content")];
    w.command("mod+shift+l");
    w.until(|w| w.fills[&w.id("workbench-content")] != background);
    assert_eq!(w.id("settings-search"), input);
    assert_eq!(w.focus, Some(input));
    assert_eq!(w.id("settings-scroll"), scroll);
    assert_eq!(w.applied.get(&scroll).copied(), applied);
    assert_eq!(w.text[&w.id(receipt)], "Saved");
    w.command("enter");
    assert_eq!(w.focus, Some(w.id("icon-notices")));
    assert_eq!(settings_get(&state).unwrap().auto_save, !initial);
}

#[test]
fn settings_confirmation_blocks_the_divider_and_survives_window_reflow() {
    use TouchPhase::*;
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let mut w = workbench(state.state.clone());
    w.core.set_viewport(size(px(1600.), px(900.)));
    w.press("nav-settings");
    w.until(|w| w.find("cache-clear").is_some());
    let origin = w.id("cache-clear");
    w.press("cache-clear");
    let panel = w.id("cache-confirmation");
    let cancel = w.focus.unwrap();
    assert_eq!(
        w.nodes[&cancel].accessibility.label.as_deref(),
        Some("Cancel")
    );
    pointer(&mut w, Start, 232.);
    pointer(&mut w, Move, 840.);
    assert_eq!(width(&w), 232.);
    pointer(&mut w, End, 840.);
    w.key(DIVIDER, "ArrowRight");
    assert_eq!(width(&w), 232.);
    assert!(w.nodes[&w.id(DIVIDER)].accessibility.state.disabled);
    for x in [800., 720., 1600.] {
        w.core.set_viewport(size(px(x), px(600.)));
        w.render();
        assert_eq!(w.id("cache-confirmation"), panel);
        assert_eq!(w.focus, Some(cancel));
        assert!(w.nodes.contains_key(&cancel));
        assert!(w.label("cache-confirmation").contains("cache folder"));
    }
    w.command("escape");
    assert!(w.find("cache-confirmation").is_none());
    assert_eq!(w.focus, Some(origin));
    assert!(!w.nodes[&w.id(DIVIDER)].accessibility.state.disabled);
}

#[test]
fn settings_security_keeps_masked_input_and_ime_through_zoom_and_contrast() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let (send, reading) = tokio::sync::watch::channel(Reading::default());
    let mut w = Window::with_context(
        state.state.clone(),
        by_title(),
        desktop(nsh_core::platform::Os::Windows).with(reading),
    );
    w.press("nav-settings");
    w.press("nav-security");
    w.until(|w| w.find("security-new").is_some());
    let input = w.id("security-new");
    let draft = "synthetic-draft";
    w.type_text("security-new", draft, 1);
    w.compose_at("security-new", true);
    let color = w.fills[&w.id("workbench-content")];
    send.send_replace(Reading {
        percent: 200,
        contrast: true,
    });
    w.core.set_font_scale(2.);
    w.until(|w| w.fills[&w.id("workbench-content")] != color);
    pointer(&mut w, TouchPhase::Start, 232.);
    pointer(&mut w, TouchPhase::End, 600.);
    assert_eq!(w.id("security-new"), input);
    assert_eq!(w.focus, Some(input));
    assert!(w.binding("mod+f", false).is_none());
    w.compose_at("security-new", false);
    w.press("security-setup");
    assert_eq!(w.focus, Some(w.id("security-confirm")));
    assert!(w.text[&w.id("security-feedback")].contains("match"));
    assert!(!w.nodes.values().any(|node| {
        node.accessibility
            .label
            .as_deref()
            .is_some_and(|label| label.contains(draft))
    }));
    w.type_text("settings-search", draft, 1);
    assert!(w.find("settings-empty").is_some());
}

#[test]
fn divider_aborts_an_interrupted_settings_drag_without_losing_the_search_draft() {
    use TouchPhase::*;
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let mut window = workbench(state.state.clone());
    window.press("nav-settings");
    window.command("mod+f");
    let input = window.id("settings-search");
    window
        .core
        .set_states(input, nsh_core::tailwind::state::FOCUSED);
    window.type_text("settings-search", "Zoom for this window", 1);
    for scale in [1.25, 1.5, 1.] {
        pointer(&mut window, Start, 232.);
        pointer(&mut window, Move, 460.);
        assert_eq!(width(&window), 460.);
        display_scale(&mut window, scale);
        assert_eq!(width(&window), 232.);
        pointer(&mut window, End, 460.);
        assert_eq!(width(&window), 232.);
        assert_eq!(window.id("settings-search"), input);
        assert_eq!(window.focus, Some(input));
        assert!(window.find("settings-result-zoom").is_some());
    }
    pointer(&mut window, Start, 232.);
    pointer(&mut window, Move, 342.);
    window.command("escape");
    pointer(&mut window, End, 342.);
    assert_eq!(width(&window), 232.);
    assert!(window.find("settings-result-zoom").is_some());
    window.command("enter");
    assert!(
        window.nodes[&window.id("nav-appearance")]
            .accessibility
            .state
            .selected
    );
    assert!(
        !state
            .config_path
            .with_file_name("native-navigation-width")
            .exists()
    );
}

#[test]
fn divider_keeps_settings_input_at_fractional_dpi_across_the_collapse_boundary() {
    use TouchPhase::*;
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let (send, reading) = tokio::sync::watch::channel(Reading::default());
    let mut window = Window::with_context(
        state.state.clone(),
        by_title(),
        desktop(nsh_core::platform::Os::Windows)
            .with("de")
            .with(reading),
    );
    window.press("nav-settings");
    pointer(&mut window, Start, 232.);
    pointer(&mut window, Move, 401.);
    pointer(&mut window, End, 401.);
    send.send(Reading {
        percent: 200,
        contrast: false,
    })
    .unwrap();
    window.core.set_font_scale(2.);
    window.render();
    window.command("mod+f");
    let input = window.id("settings-search");
    window.type_text("settings-search", "Entwurf 长文本 123", 1);
    for scale in [1., 1.25, 1.5] {
        display_scale(&mut window, scale);
        for nominal in [1200., 761., 760., 759., 720., 759., 760., 761., 1200.] {
            let client = (nominal * scale).round() / scale;
            window.core.set_viewport(size(px(client), px(600.)));
            window.render();
            let expected = if nominal <= 760. {
                56.
            } else {
                (client - 481.).min(401.)
            };
            assert!((width(&window) - expected).abs() < 1.);
            assert_eq!(window.find(DIVIDER).is_some(), nominal > 760.);
            assert_eq!(window.focus, Some(input));
            assert_eq!(window.id("settings-search"), input);
            assert!(window.find("settings-empty").is_some());
            let search = window.core.measure(input).unwrap();
            assert!(search.page.x.0 >= expected + 6.);
            assert!(search.page.x.0 + search.frame.size.width.0 <= client + 1.);
            let general = window.core.measure(window.id("nav-general")).unwrap();
            assert!(general.page.x.0 + general.frame.size.width.0 <= expected - 6. + 1.);
            assert!(!window.label("nav-general").is_empty());
        }
    }
}

#[test]
fn divider_cancels_on_client_resize_and_leaves_escape_to_the_right_view() {
    use TouchPhase::*;
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let mut window = workbench(state.state.clone());
    window.press("nav-dashboard");
    pointer(&mut window, Start, 232.);
    pointer(&mut window, Move, 480.);
    window.command("escape");
    pointer(&mut window, End, 482.);
    assert!(window.find("nav-back").is_some());
    assert_eq!(width(&window), 232.);
    pointer(&mut window, Start, 232.);
    pointer(&mut window, Move, 481.);
    window.core.set_viewport(size(px(800.), px(600.)));
    window.render();
    pointer(&mut window, End, 481.);
    assert_eq!(width(&window), 232.);
    window.command("escape");
    window.until(|w| w.find("search-input").is_some());
    pointer(&mut window, Start, 232.);
    pointer(&mut window, Move, 298.);
    window.request_close();
    pointer(&mut window, End, 298.);
    window.key(DIVIDER, "ArrowRight");
    assert_eq!(width(&window), 232.);
}

#[test]
fn divider_preserves_only_the_committed_preference_on_clamp_collapse_and_restart() {
    use TouchPhase::*;
    let root = tempfile::tempdir().unwrap();
    {
        let state = startup::open(root.path()).unwrap();
        let path = state.config_path.with_file_name("native-navigation-width");
        let original = settings_get(&state).unwrap();
        let (mut window, busy) = writing_window(state.state.clone());
        pointer(&mut window, Start, 232.);
        pointer(&mut window, Move, 637.);
        assert_eq!(width(&window), 637.);
        assert!(!path.exists());
        pointer(&mut window, End, 637.);
        window.key(DIVIDER, "ArrowLeft");
        window.key(DIVIDER, "ArrowLeft");
        saved(&mut window, &busy, &path, "621");
        pointer(&mut window, Start, 621.);
        pointer(&mut window, Move, 220.);
        pointer(&mut window, Cancel, 220.);
        window.press("nav-settings");
        assert_eq!(width(&window), 621.);
        window.press("nav-back");
        assert_eq!(settings_get(&state).unwrap(), original);
    }
    for _ in 0..2 {
        let state = startup::open(root.path()).unwrap();
        let (send, reading) = tokio::sync::watch::channel(Reading::default());
        let mut window = Window::with_context(
            state.state.clone(),
            by_title(),
            desktop(nsh_core::platform::Os::Windows).with(reading),
        );
        for percent in [100, 200] {
            send.send(Reading {
                percent,
                contrast: false,
            })
            .unwrap();
            for (client, nav) in [
                (1200., 621.),
                (800., 319.),
                (761., 280.),
                (760., 56.),
                (759., 56.),
                (720., 56.),
                (759., 56.),
                (760., 56.),
                (761., 280.),
                (800., 319.),
                (1200., 621.),
            ] {
                window.core.set_viewport(size(px(client), px(600.)));
                window.render();
                assert_eq!(width(&window), nav);
                let content = window.core.measure(window.id("workbench-content")).unwrap();
                assert_eq!(content.page.x.0, nav);
                assert_eq!(content.page.x.0 + content.frame.size.width.0, client);
                assert!(content.frame.size.width.0 >= 481.);
                assert_eq!(window.find(DIVIDER).is_some(), client > 760.);
                let search = window.core.measure(window.id("search-input")).unwrap();
                assert!(
                    search.page.x.0 >= nav + 1.
                        && search.page.x.0 + search.frame.size.width.0 <= client
                );
            }
        }
    }
}

#[test]
fn divider_reports_unreadable_and_unwritable_preferences_without_losing_the_session() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let path = state.config_path.with_file_name("native-navigation-width");
    std::fs::create_dir(&path).unwrap();
    let mut window = workbench(state.state.clone());
    assert_eq!(width(&window), 232.);
    assert_eq!(
        window.label("navigation-width-error"),
        "Could not read navigation width. Using the default."
    );
    window.key(DIVIDER, "ArrowRight");
    window.press("nav-settings");
    window.until(|w| {
        w.label("navigation-width-error")
            == "Could not save navigation width. This change applies only to this session."
    });
    window.press("nav-back");
    assert_eq!(width(&window), 240.);
    assert!(path.is_dir());
}

#[test]
fn divider_keeps_the_page_and_reading_anchor_across_successive_grid_reflows() {
    use TouchPhase::*;
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 84);
    let mut window = Window::with_context(
        state.state.clone(),
        SearchQuery {
            keyword: Some("Atlas".into()),
            tags: Some(vec!["alpha".into()]),
            limit: Some(42),
            offset: Some(42),
            ..by_title()
        },
        desktop(nsh_core::platform::Os::Windows),
    );
    window.key(&format!("prompt-row-{}", ids[42]), "Home");
    window.press("layout-grid");
    let search = window.id("search-input");
    window.command("mod+f");
    window
        .core
        .set_states(search, nsh_core::tailwind::state::FOCUSED);
    let grid = window.id("prompt-grid");
    let (_, cards, _, _) = window.core.scroll_listener(grid).unwrap();
    let band = cards.height.0 / 14.;
    window.scroll_to("prompt-grid", 5.25 * band);
    // The anchor is result 15 of this page (zero based). A 2-column band
    // also contains result 14. Rounding to its start loses 15 at one column.
    let anchor = format!("prompt-card-{}", ids[57]);
    let anchor_y = |w: &Window| {
        let grid = w.core.measure(w.id("prompt-grid")).unwrap();
        let item = w.core.measure(w.id(&anchor)).unwrap();
        item.page.y.0 - grid.page.y.0
    };
    let initial = anchor_y(&window);
    assert!(initial < 0. && initial > -band);
    let results = window.id("search-results");
    pointer(&mut window, Start, 232.);
    for x in [467., 710., 467., 232.] {
        pointer(&mut window, Move, x);
        assert_eq!(window.focus, Some(search));
        assert_eq!(window.text[&search], "Atlas");
        assert!(window.find("remove-tag-alpha").is_some());
        assert_eq!(window.id("search-results"), results);
        assert_eq!(
            window.text[&results],
            LibraryText::for_tag("en").page_range(43, 84, 84)
        );
        let position = anchor_y(&window);
        assert!(
            (position - initial).abs() < 1.,
            "anchor at {position} instead of {initial} with rail {x}"
        );
    }
    pointer(&mut window, End, 232.);
    window.scroll_to("prompt-grid", 0.);
    assert!(
        window
            .label(&format!("prompt-card-{}", ids[42]))
            .contains("Selected")
    );
}

#[test]
fn divider_reflows_the_same_focused_action_and_exposes_truncated_folder_names() {
    use TouchPhase::*;
    use nsh_core::{platform::InputModality, tailwind::state::FOCUSED};
    use prompthub_core::{commands::folder::folder_create, services::folder::CreateFolderInput};

    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 25);
    let name = "Project 42 跨语言 · 長いフォルダー名 · 123 次";
    let folder = folder_create(
        CreateFolderInput {
            name: name.into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let mut window = Window::with_context(
        state.state.clone(),
        by_title(),
        desktop(nsh_core::platform::Os::Windows),
    );
    window.core.set_input_modality(InputModality::Keyboard);
    let copy = format!("prompt-copy-{}", ids[4]);
    let target = window.id(&copy);
    window.core.set_states(target, FOCUSED);
    window
        .core
        .component_event(target, EventKind::Focus, &EventPayload::None);
    window.focus = Some(target);
    window.render();
    pointer(&mut window, Start, 232.);
    for x in [719., 184., 719., 184.] {
        pointer(&mut window, Move, x);
        assert_eq!(window.focus, Some(window.id(&copy)));
        let bounds = |id: &str| {
            let item = window.core.measure(window.id(id)).unwrap();
            Bounds::new(item.page, item.frame.size)
        };
        assert!(bounds(&copy).is_contained_within(&bounds("prompt-list")));
    }
    pointer(&mut window, End, 184.);
    let filter = format!("filter-folder-{}", folder.id);
    let full = format!("{name} · 0");
    assert_eq!(window.label(&filter), full);
    let target = window.id(&filter);
    window.core.set_input_modality(InputModality::Keyboard);
    window.core.set_states(window.id(&copy), 0);
    window.core.set_states(target, FOCUSED);
    window.render();
    assert!(window.text.values().any(|label| label == &full));
}

#[test]
fn divider_keeps_list_position_and_scrollable_context_at_large_text() {
    use TouchPhase::*;
    use prompthub_core::{commands::folder::folder_create, services::folder::CreateFolderInput};
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 25);
    for i in 0..20 {
        folder_create(
            CreateFolderInput {
                name: format!("Very long folder name {i}"),
                ..Default::default()
            },
            &state,
        )
        .unwrap();
    }
    let (send, reading) = tokio::sync::watch::channel(Reading::default());
    let mut window = Window::with_context(
        state.state.clone(),
        by_title(),
        desktop(nsh_core::platform::Os::Windows).with(reading),
    );
    send.send(Reading {
        percent: 150,
        contrast: false,
    })
    .unwrap();
    window.render();
    let scroller = window.id("nav-context-list");
    let (_, content, frame, _) = window.core.scroll_listener(scroller).unwrap();
    window.scroll_to("nav-context-list", content.height.0 - frame.height.0);
    let context_anchor = |w: &Window| {
        let tag = w.core.measure(w.id("filter-tag-alpha")).unwrap();
        tag.page.y - w.core.measure(scroller).unwrap().page.y
    };
    let tag_offset = context_anchor(&window);
    let utilities = |w: &Window| {
        ["nav-identity", "nav-commands", "nav-settings"]
            .map(|name| w.core.measure(w.id(name)).unwrap().page.y.0)
    };
    let pinned = utilities(&window);
    let search = window.id("search-input");
    let summary = window.id("search-results");
    let chosen = format!("prompt-row-{}", ids[1]);
    window.key(&format!("prompt-row-{}", ids[0]), "ArrowDown");
    window.command("mod+f");
    window
        .core
        .set_states(search, nsh_core::tailwind::state::FOCUSED);
    let (_, content, _, _) = window
        .core
        .scroll_listener(window.id("prompt-list"))
        .unwrap();
    window.scroll_to("prompt-list", content.height.0 / 25. * 11.25);
    let anchor = format!("prompt-row-{}", ids[11]);
    pointer(&mut window, Start, 232.);
    for x in [707., 184., 234.] {
        pointer(&mut window, Move, x);
        let viewport = window.core.measure(window.id("prompt-list")).unwrap();
        let row = window.core.measure(window.id(&anchor)).unwrap();
        assert!(
            row.page.y < viewport.page.y && row.page.y + row.frame.size.height > viewport.page.y
        );
        assert!(
            row.page.x >= viewport.page.x
                && row.page.x + row.frame.size.width <= viewport.page.x + viewport.frame.size.width
        );
        assert_eq!(window.id("nav-context-list"), scroller);
        assert_eq!(context_anchor(&window), tag_offset);
        assert_eq!(utilities(&window), pinned);
        assert_eq!(window.focus, Some(search));
        assert_eq!(window.id("search-results"), summary);
        assert!(
            window.nodes[&window.id("sort-title")]
                .accessibility
                .state
                .selected
        );
    }
    pointer(&mut window, End, 234.);
    window.scroll_to("prompt-list", 0.);
    assert!(window.label(&chosen).contains("Selected"));
}
