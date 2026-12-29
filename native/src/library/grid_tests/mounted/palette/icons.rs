use super::*;
use nsh_core::canvas::{CanvasOp, Composite, Drawing, Num};

fn drawings(window: &Window, image: NodeId) -> HashMap<NodeId, Arc<Drawing>> {
    let mark = bounds(window, image);
    let target = Bounds::centered_at(mark.center(), size(px(36.), px(36.)));
    window
        .drawings
        .as_ref()
        .unwrap()
        .iter()
        .filter_map(|(&id, paint)| {
            let canvas = bounds(window, id);
            if !canvas.contains(&mark.center()) {
                return None;
            }
            assert!(canvas.is_contained_within(&target));
            assert!(paint.slots.is_empty());
            Some((id, paint.clone()))
        })
        .collect()
}

// Copy uses a wider DestinationOut stroke to erase the overlap. Measure
// only ink, respecting the binding's nested save/restore and transforms.
fn check_strokes(paint: &Drawing, name: &str) -> bool {
    let mut stack = Vec::new();
    let mut state = (1., 0., Composite::SourceOver);
    let mut painted = false;
    for op in &paint.ops {
        match op {
            CanvasOp::Save => stack.push(state),
            CanvasOp::Restore => state = stack.pop().unwrap(),
            CanvasOp::Composite(mode) => state.2 = *mode,
            CanvasOp::SetTransform([Num::Const(x), Num::Const(y), ..]) => state.0 = x.hypot(*y),
            CanvasOp::LineWidth(Num::Const(n)) => state.1 = *n,
            CanvasOp::Stroke(Some(path))
                if state.2 == Composite::SourceOver && !path.is_empty() =>
            {
                let width = state.0 * state.1;
                assert!((width - 1.5_f32).abs() < 0.01, "{name}: {width}");
                painted = true;
            }
            _ => {}
        }
    }
    painted
}

fn bounds(window: &Window, id: NodeId) -> Bounds<Points> {
    let m = window.core.measure(id).unwrap();
    Bounds::new(m.page, m.frame.size)
}

fn mark(window: &Window, name: &str, side: f32) -> NodeId {
    let button = bounds(window, window.id(name));
    let mut images = window.nodes.iter().filter(|(id, p)| {
        p.accessibility.role == AccessibilityRole::Image
            && window.core.measure(**id).is_some()
            && bounds(window, **id).is_contained_within(&button)
            && bounds(window, **id).size.width > px(0.)
    });
    let (&id, props) = images
        .next()
        .unwrap_or_else(|| panic!("missing mark in {name}"));
    assert!(images.next().is_none(), "overlapping marks in {name}");
    assert!(props.accessibility.hidden && !props.focus_stop(false));
    assert!(
        props
            .accessibility
            .label
            .as_deref()
            .unwrap_or_default()
            .is_empty()
    );
    let mut painted = false;
    for paint in drawings(window, id).values() {
        painted |= check_strokes(paint, name);
    }
    assert!(painted, "no visible stroke on {name}");
    let icon = bounds(window, id);
    assert_eq!(icon.size, size(px(side), px(side)), "{name}");
    assert!(
        (icon.center().y.0 - button.center().y.0).abs() <= 1.,
        "{name}"
    );
    id
}

#[test]
fn kubai_marks_are_static_decorations_inside_named_controls() {
    use prompthub_core::commands::settings::settings_update;
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let id = prompt_create(
        PromptCreate {
            title: "Vorlage für die 跨语言 Recherche".repeat(5),
            user_prompt: "synthetic".into(),
            is_pinned: Some(true),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;
    for (mode, reduce_motion, contrast, width) in [
        ("light", false, false, 1200.),
        ("dark", true, false, 760.),
        ("light", false, true, 720.),
    ] {
        settings_update(&serde_json::json!({"theme":mode}), &state).unwrap();
        let (send, reading) = tokio::sync::watch::channel(Reading::default());
        let context = EngineContext::default()
            .with(Workbench(nsh_core::element::Environment {
                os: nsh_core::platform::Os::Windows,
                idiom: nsh_core::platform::Idiom::Desktop,
                reduce_motion,
                ..Default::default()
            }))
            .with("de")
            .with(ObserveIcons)
            .with(reading);
        let mut w = Window::with_context(state.state.clone(), SearchQuery::default(), context);
        w.core.set_viewport(size(px(width), px(800.)));
        if contrast {
            send.send(Reading {
                percent: 150,
                contrast,
            })
            .unwrap();
        }
        w.render();
        let favorite = format!("prompt-favorite-{id}");
        let copy = format!("prompt-copy-{id}");
        let a = bounds(&w, w.id(&favorite));
        assert!(!a.intersects(&bounds(&w, w.id(&copy))));
        for name in [
            "nav-library",
            "nav-settings",
            "search-refresh",
            "layout-grid",
            &favorite,
            &copy,
        ] {
            let control = w.id(name);
            let target = bounds(&w, control);
            assert!(target.size.width >= px(36.) && target.size.height >= px(36.));
            assert!(w.nodes[&control].focus_stop(true) && !w.label(name).is_empty());
            let icon = mark(&w, name, 20.);
            let at_rest = bounds(&w, icon);
            let paint = drawings(&w, icon);
            assert!(!w.core.wants_frame());
            for event in [EventKind::MouseEnter, EventKind::MouseLeave] {
                assert!(w.core.component_event(
                    icon,
                    event,
                    &EventPayload::Mouse(Default::default())
                ));
                w.render();
                assert!(!w.core.wants_frame(), "{name} requested hover animation");
                assert_eq!(bounds(&w, icon), at_rest);
                assert_eq!(drawings(&w, icon), paint);
            }
        }
        mark(&w, &format!("prompt-pinned-{id}"), 16.);
        mark(&w, "sort-updated", 16.);
        w.press("layout-grid");
        assert!(w.nodes[&w.id("layout-grid")].accessibility.state.selected);
        w.press("nav-dashboard");
        mark(&w, "nav-back", 20.);
        w.press("nav-back");
        mark(&w, &favorite, 20.);
        mark(&w, &copy, 20.);
    }
}
