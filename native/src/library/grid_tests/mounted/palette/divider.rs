use super::*;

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

use nsh_core::{PointerType, TouchEvent, TouchPhase, TouchPoint};

fn pointer(window: &mut Window, phase: TouchPhase, x: f32) {
    let target = window.id(DIVIDER);
    let mut path = vec![];
    if phase == TouchPhase::Start {
        window.core.key_path(target, &mut path);
    }
    let payload = EventPayload::Touch(Box::new(TouchEvent {
        phase,
        timestamp: 0.,
        points: vec![TouchPoint {
            id: 1,
            target,
            path,
            page: point(px(x), px(100.)),
            location: point(
                px(x - window.core.measure(target).unwrap().page.x.0),
                px(100.),
            ),
            changed: true,
            pointer_type: PointerType::Mouse,
            pressure: 0.5,
            tilt_x: 0.,
            tilt_y: 0.,
            coalesced: vec![],
            eraser: false,
            barrel: false,
        }],
        modifiers: Default::default(),
        activated: None,
    }));
    window
        .core
        .component_event(ROOT_ID, EventKind::Touch, &payload);
    window.render();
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
    for clicks in [1, 2] {
        let mut press = PressEvent::default();
        press.clicks = clicks;
        window
            .core
            .component_event(target, EventKind::Press, &EventPayload::Press(press));
        window.render();
        assert_eq!(width(&window), if clicks == 1 { 553. } else { 232. });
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
