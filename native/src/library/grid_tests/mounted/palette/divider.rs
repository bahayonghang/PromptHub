use super::*;
use nsh_core::TouchPhase;

const DIVIDER: &str = "workbench-divider";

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
    assert_eq!(width(&window), 232.);
    assert!(window.find(DIVIDER).is_none());
    window.press("nav-back");
    assert_eq!(width(&window), 240.);
    window.key(DIVIDER, "Home");
    assert_eq!(width(&window), 232.);
}

fn pointer(window: &mut Window, phase: TouchPhase, x: f32) {
    window.pointer(window.id(DIVIDER), phase, point(px(x), px(100.)));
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
    let mut window = workbench(state.state.clone());
    pointer(&mut window, TouchPhase::Start, 232.);
    pointer(&mut window, TouchPhase::End, 319.);
    divider_click(&mut window, 1, &[], 319.);
    assert_eq!(width(&window), 319.);
    assert_eq!(divider_click(&mut window, 2, &[318.], 318.), 319.);
    assert_eq!(width(&window), 232.);
    window.until(|_| std::fs::read_to_string(&path).as_deref().ok() == Some("232"));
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
        let mut window = workbench(state.state.clone());
        pointer(&mut window, Start, 232.);
        pointer(&mut window, Move, 637.);
        assert_eq!(width(&window), 637.);
        assert!(!path.exists());
        pointer(&mut window, End, 637.);
        window.key(DIVIDER, "ArrowLeft");
        window.key(DIVIDER, "ArrowLeft");
        window.until(|_| std::fs::read_to_string(&path).as_deref().ok() == Some("621"));
        pointer(&mut window, Start, 621.);
        pointer(&mut window, Move, 220.);
        pointer(&mut window, Cancel, 220.);
        window.press("nav-settings");
        assert_eq!(width(&window), 232.);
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
    window.press(&format!("prompt-row-{}", ids[42]));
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
    let utilities = |w: &Window| {
        ["nav-identity", "nav-palette", "nav-settings"]
            .map(|name| w.core.measure(w.id(name)).unwrap().page.y.0)
    };
    let pinned = utilities(&window);
    let search = window.id("search-input");
    let summary = window.id("search-results");
    let chosen = format!("prompt-row-{}", ids[1]);
    window.press(&chosen);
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
