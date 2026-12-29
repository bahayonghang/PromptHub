use super::*;

fn focus(w: &mut Window, name: &str) {
    assert_eq!(w.focus, Some(w.id(name)));
    tab_to(w, name);
}

fn tab_to(w: &mut Window, name: &str) {
    let focused = w.id(name);
    w.core
        .set_states(focused, nsh_core::tailwind::state::FOCUSED);
    w.core
        .component_event(focused, EventKind::Focus, &EventPayload::None);
    w.render();
}

fn resize(w: &mut Window, scale: f32, width: f32) {
    w.core.set_environment(nsh_core::element::Environment {
        os: nsh_core::platform::Os::Windows,
        idiom: nsh_core::platform::Idiom::Desktop,
        pixel_ratio: scale,
        ..Default::default()
    });
    let logical = |units: f32| px((units * scale).round() / scale);
    let height = if width >= 1200. { 800. } else { 600. };
    w.core.set_viewport(size(logical(width), logical(height)));
    w.render();
}

#[test]
fn resizing_keeps_the_focused_grid_card_and_its_actions_in_view() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 25);
    let mut w = library(state.state.clone(), by_title());
    w.press("layout-grid");
    let id = &ids[5];
    let target = format!("prompt-card-{id}");
    let cell = format!("prompt-cell-{id}");
    let copy = format!("prompt-copy-{id}");
    w.key(&format!("prompt-card-{}", ids[4]), "ArrowRight");
    for scale in [1., 1.25, 1.5] {
        for width in [
            1200., 800., 761., 760., 759., 720., 759., 760., 761., 800., 1200.,
        ] {
            focus(&mut w, &target);
            resize(&mut w, scale, width);
            assert_eq!(w.focus, Some(w.id(&target)), "{scale} {width}");
            assert!(in_view(&w, "prompt-grid", &copy), "{scale} {width}");
            assert!(
                in_view(&w, "prompt-grid", &cell),
                "{scale} {width}: {:?} in {:?}",
                w.core.measure(w.id(&cell)),
                w.core.measure(w.id("prompt-grid"))
            );
        }
    }
}

#[test]
fn reflow_keeps_the_tabbed_action_on_its_prompt_even_after_reverse_tab() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 25);
    let (mut w, writes) = counting_window(state.state.clone(), desktop());
    w.press("layout-grid");
    w.key(&format!("prompt-card-{}", ids[5]), "ArrowRight");
    let copy = format!("prompt-copy-{}", ids[5]);
    // Shift+Tab from the next card reaches Copy without selecting this card.
    tab_to(&mut w, &copy);
    resize(&mut w, 1., 800.);
    focus(&mut w, &copy);
    assert!(in_view(&w, "prompt-grid", &copy));
    w.press("layout-list");
    focus(&mut w, &copy);
    w.press("layout-grid");
    focus(&mut w, &copy);
    key_input(&mut w, &copy, "enter", KeyState::Down);
    w.until(|w| w.find("prompt-copy-feedback").is_some());
    assert_eq!(writes.load(Ordering::SeqCst), 1);
    let page = fetch_page(by_title(), &state).unwrap();
    assert_eq!(page.items[5].usage_count, 1);
    assert_eq!(page.items[6].usage_count, 0);
    assert!(w.find("editor-title").is_none());
}

#[test]
fn batch_reflow_keeps_the_tabbed_body_and_independent_actions() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 3);
    let mut w = library(state.state.clone(), by_title());
    let card = format!("prompt-card-{}", ids[1]);
    w.key(&format!("prompt-row-{}", ids[0]), "Home");
    w.press("batch-toggle");
    tab_to(&mut w, &format!("prompt-row-{}", ids[1]));
    w.press("layout-grid");
    focus(&mut w, &card);
    key_input(&mut w, &card, "enter", KeyState::Down);
    key_input(&mut w, &card, "enter", KeyState::Repeat);
    assert_eq!(
        w.nodes[&w.id(&card)].accessibility.state.checked,
        Some(Checked::True)
    );
    assert_eq!(
        w.nodes[&w.id(&format!("prompt-card-{}", ids[0]))]
            .accessibility
            .state
            .checked,
        Some(Checked::False)
    );
    assert!(w.find("prompt-editor").is_none());
    for (name, layout) in [("copy", "layout-list"), ("favorite", "layout-grid")] {
        let action = format!("prompt-{name}-{}", ids[2]);
        tab_to(&mut w, &action);
        w.press(layout);
        focus(&mut w, &action);
    }
}

#[test]
fn busy_copy_falls_back_on_reflow_without_remounting_again_when_it_cancels() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let id = &seed(&state, 6)[5];
    let (mut w, writes) = counting_window(state.state.clone(), desktop());
    w.press("layout-grid");
    let copy = format!("prompt-copy-{id}");
    let card = format!("prompt-card-{id}");
    tab_to(&mut w, &copy);
    let original = w.id(&copy);
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    key_input(&mut w, &copy, "enter", KeyState::Down);
    assert_eq!(w.id(&copy), original);
    assert!(w.nodes[&original].accessibility.state.disabled);
    resize(&mut w, 1., 800.);
    focus(&mut w, &card);
    let body = w.id(&card);
    assert!(w.nodes[&w.id(&copy)].accessibility.state.busy);
    // The request loses its invoker on reflow and must cancel before writing.
    drop(held);
    w.until(|w| !w.nodes[&w.id(&copy)].accessibility.state.busy);
    assert_eq!(writes.load(Ordering::SeqCst), 0);
    assert_eq!(w.id(&card), body);
    assert_eq!(w.focus, Some(body));
}

#[test]
fn resizing_after_scrolling_does_not_pull_a_previous_selection_back() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 84);
    let page = &ids[42..];
    let mut w = library(
        state.state.clone(),
        SearchQuery {
            keyword: Some("Atlas".into()),
            tags: Some(vec!["alpha".into()]),
            limit: Some(42),
            offset: Some(42),
            ..by_title()
        },
    );
    w.press("layout-grid");
    let target = format!("prompt-card-{}", page[5]);
    w.key(&format!("prompt-card-{}", page[4]), "ArrowRight");
    focus(&mut w, &target);
    let grid = "prompt-grid";
    let (_, content, _, _) = w.core.scroll_listener(w.id(grid)).unwrap();
    let band = content.height.0 / 14.;
    w.scroll_to(grid, 5.25 * band);
    resize(&mut w, 1.25, 800.);
    let anchor = format!("prompt-card-{}", page[15]);
    let y = |w: &Window, name: &str| w.core.measure(w.id(name)).unwrap().page.y.0;
    assert!((y(&w, &anchor) - y(&w, grid) + 0.25 * band - 8.).abs() < 1.);
    w.press("layout-list");
    let row = format!("prompt-row-{}", page[15]);
    assert!(y(&w, &row) < y(&w, "prompt-list"));
    let next = format!("prompt-row-{}", page[16]);
    assert!(in_view(&w, "prompt-list", &next));
    w.key(&row, "ArrowDown");
    w.press("layout-grid");
    let next = format!("prompt-card-{}", page[16]);
    assert_eq!(w.focus, Some(w.id(&next)));
    assert!(in_view(&w, grid, &next));
}

// Compare rounded device-pixel edges. NSH reports logical coordinates,
// including fractional column origins for odd pane widths.
fn pixels(w: &Window, name: &str, scale: f32) -> Option<Bounds<Points>> {
    let m = w.core.measure(w.id(name))?;
    let edge = |value: Points| px((value.0 * scale).round());
    let origin = point(edge(m.page.x), edge(m.page.y));
    let right = edge(m.page.x + m.frame.size.width);
    let bottom = edge(m.page.y + m.frame.size.height);
    Some(Bounds::new(
        origin,
        size(right - origin.x, bottom - origin.y),
    ))
}

fn whole_cells(
    w: &Window,
    scale: f32,
    viewport: Bounds<Points>,
    grid: bool,
) -> Vec<(i32, i32, &str)> {
    let mut cells = Vec::new();
    for id in w.titles("prompt-cell-") {
        let part = |role| {
            pixels(w, &format!("prompt-{role}-{id}"), scale)
                .unwrap_or_else(|| panic!("unmeasured {role} for {id}"))
        };
        // Overscan can remain mounted without a frame.
        let Some(cell) = pixels(w, &format!("prompt-cell-{id}"), scale) else {
            continue;
        };
        if cell.is_empty() || !cell.is_contained_within(&viewport) {
            continue;
        }
        let parts = ["reading", "count", "favorite", "copy"].map(part);
        let body = part(if grid { "card" } else { "row" });
        assert!(body.is_contained_within(&cell));
        assert!(parts[0].is_contained_within(&body));
        assert!(parts[2..].iter().all(|button| !button.intersects(&body)));
        assert!(
            complete(viewport, cell, &parts),
            "{scale} {id}: {cell:?} {parts:?}"
        );
        let lines = if grid {
            ["title", "preview"]
        } else {
            ["heading", "summary"]
        };
        assert!(complete(cell, parts[0], &lines.map(part)));
        cells.push((cell.top().0 as i32, cell.left().0 as i32, id));
    }
    cells.sort_unstable();
    cells
}

#[test]
fn whole_results_follow_the_expected_page_and_columns_at_each_display_scale() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 25);
    let mut w = library(state.state.clone(), by_title());
    for panel in ["prompt-list", "prompt-grid"] {
        let grid = panel == "prompt-grid";
        if grid {
            w.press("layout-grid");
        }
        for scale in [1., 1.25, 1.5] {
            // A narrower window can fit an extra card when the rail collapses.
            for (width, across) in [
                (1200., 3),
                (800., 2),
                (761., 1),
                (760., 2),
                (759., 2),
                (720., 2),
                (759., 2),
                (760., 2),
                (761., 1),
                (800., 2),
                (1200., 3),
                (1500., 4),
            ] {
                resize(&mut w, scale, width);
                let frame = |name: &str| {
                    pixels(&w, name, scale).unwrap_or_else(|| panic!("unmeasured {name}"))
                };
                let rail = frame("workbench-rail");
                let content = frame("workbench-content");
                let viewport = frame(panel);
                let expected = if width <= 760. { 56. } else { 232. };
                assert_eq!(rail.size.width, px(expected * scale));
                assert_eq!(rail.right(), content.left());
                assert_eq!(content.right(), px((width * scale).round()));
                assert!(viewport.is_contained_within(&content));
                let cells = whole_cells(&w, scale, viewport, grid);
                let columns = if grid { across } else { 1 };
                let minimum = match (grid, width >= 1200.) {
                    (true, true) => 3,
                    (true, false) => 2,
                    (false, true) => 10,
                    (false, false) => 6,
                };
                assert!(
                    cells.len() >= minimum * columns,
                    "{panel} {width} {scale}: {viewport:?}"
                );
                for (i, band) in cells.chunk_by(|a, b| a.0 == b.0).enumerate() {
                    let actual = band.iter().map(|cell| cell.2).collect::<Vec<_>>();
                    let start = i * columns;
                    assert_eq!(
                        actual,
                        ids[start..start + columns],
                        "{panel} {width} {scale}"
                    );
                }
            }
        }
    }
}
