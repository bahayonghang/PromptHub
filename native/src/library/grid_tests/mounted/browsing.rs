use super::*;
use nsh_core::keymap::{Key, Keystroke};
use std::sync::atomic::{AtomicUsize, Ordering};

mod cards;
mod dpi;
mod list;

fn desktop() -> EngineContext {
    EngineContext::default().with(palette::Workbench(nsh_core::element::Environment {
        os: nsh_core::platform::Os::Windows,
        idiom: nsh_core::platform::Idiom::Desktop,
        ..Default::default()
    }))
}

fn library(state: Arc<AppState>, query: SearchQuery) -> Window {
    Window::with_context(state, query, desktop())
}

fn in_view(window: &Window, viewport: &str, child: &str) -> bool {
    let parent = window.core.measure(window.id(viewport)).unwrap();
    let item = window.core.measure(window.id(child)).unwrap();
    let size = item.frame.size;
    size.width.0 > 0.
        && size.height.0 > 0.
        && item.page.x >= parent.page.x
        && item.page.y >= parent.page.y
        && item.page.x + size.width <= parent.page.x + parent.frame.size.width
        && item.page.y + size.height <= parent.page.y + parent.frame.size.height
}

fn complete(viewport: Bounds<Points>, cell: Bounds<Points>, parts: &[Bounds<Points>]) -> bool {
    cell.is_contained_within(&viewport)
        && parts.iter().enumerate().all(|(i, part)| {
            !part.is_empty()
                && part.is_contained_within(&cell)
                && !parts[..i].iter().any(|other| part.intersects(other))
        })
}

#[test]
fn a_new_grid_cursor_beats_the_saved_list_position() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 25);
    let mut window = library(state.state.clone(), by_title());
    window.press(&format!("prompt-row-{}", ids[0]));
    window.press("layout-grid");
    // Move the fifth band into view before choosing the new cursor.
    let grid = window.id("prompt-grid");
    let (_, content, _, _) = window.core.scroll_listener(grid).unwrap();
    window.scroll_to("prompt-grid", 3. * content.height.0 / 9.);
    let card = format!("prompt-card-{}", ids[14]);
    assert!(in_view(&window, "prompt-grid", &card));
    window.press(&card);
    window.press("layout-list");
    let row = format!("prompt-row-{}", ids[14]);
    assert_eq!(window.focus, Some(window.id(&row)));
    assert!(window.label(&row).contains("Selected"));
    let list = window.id("prompt-list");
    let (_, content, frame, _) = window.core.scroll_listener(list).unwrap();
    let bottom = content.height.0 / 25. * 15. - window.scroll[&list];
    assert!(bottom <= frame.height.0);
}

#[test]
fn keyboard_favorite_returns_to_the_tabbed_row_not_a_previous_selection() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 3);
    let mut window = library(state.state.clone(), by_title());
    window.press(&format!("prompt-row-{}", ids[0]));
    let row = format!("prompt-row-{}", ids[1]);
    let target = window.id(&row);
    window
        .core
        .set_states(target, nsh_core::tailwind::state::FOCUSED);
    window
        .core
        .component_event(target, EventKind::Focus, &EventPayload::None);
    window.render();
    window.key(&row, "f");
    window.until(|w| !w.label(&row).contains("Favorite"));
    assert_eq!(window.focus, Some(window.id(&row)));
    assert!(window.label(&row).contains("Selected"));
}

#[test]
fn search_waits_for_commit_and_keeps_the_scope_on_a_large_paged_library() {
    use nsh_core::{PayloadValue, time::Clock};

    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let pool = state.pool.lock().unwrap().clone().unwrap();
    pool.get()
        .unwrap()
        .execute_batch(
            "WITH RECURSIVE ids(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM ids WHERE i < 10000)
             INSERT INTO prompts(id,title,user_prompt,is_favorite,current_version,created_at,updated_at)
             SELECT printf('PH%05d',i), printf('PH%05d',i),
                    CASE WHEN i IN (511,512) THEN 'needle' ELSE 'synthetic' END,
                    i%2=0, 1, 1735689600000-i, 1735689600000-i FROM ids;
             INSERT INTO prompt_versions(id,prompt_id,title,user_prompt,is_favorite,version,source_action,created_at)
             SELECT id||':1',id,title,user_prompt,is_favorite,1,'create',created_at FROM prompts;",
        )
        .unwrap();
    let clock = Clock::manual(std::time::SystemTime::now());
    let _clock = clock.enter();
    let mut window = library(
        state.state.clone(),
        SearchQuery {
            is_favorite: Some(true),
            ..Default::default()
        },
    );
    let words = LibraryText::for_tag("en");
    window.press("page-next");
    window.until(|w| w.find("prompt-row-PH00102").is_some());
    let input = window.id("search-input");
    let compose = |window: &mut Window, composing| {
        let event = EventPayload::Map(vec![
            ("composing", PayloadValue::Bool(composing)),
            (
                "text",
                PayloadValue::Str(if composing { "nee" } else { "" }.into()),
            ),
        ]);
        assert!(
            window
                .core
                .component_event(input, EventKind::CompositionChange, &event)
        );
        window.render();
    };
    let change = |window: &mut Window, value: &str, count| {
        window.core.input_changed(input, value, count);
        assert!(window.core.component_event(
            input,
            EventKind::ChangeText,
            &EventPayload::Text {
                text: value.into(),
                count,
            }
        ));
        window.render();
    };
    compose(&mut window, true);
    change(&mut window, "nee", 1);
    clock.advance_to(clock.now() + Duration::from_secs(1));
    window.render();
    assert_eq!(
        window.text[&window.id("search-results")],
        words.page_range(51, 100, 5000)
    );
    assert!(window.find("prompt-row-PH00102").is_some());
    change(&mut window, "needle", 2);
    compose(&mut window, false);
    assert_eq!(window.text[&window.id("search-results")], words.loading);
    clock.advance_to(window.core.next_task_timer().unwrap());
    window.render();
    window.until(|w| w.find("prompt-row-PH00512").is_some());
    assert_eq!(window.titles("prompt-row-"), ["PH00512"]);
    window.press("search-clear");
    window.until(|w| w.find("prompt-row-PH00002").is_some());
    assert_eq!(
        window.text[&window.id("search-results")],
        words.page_range(1, 50, 5000)
    );
    assert_eq!(window.focus, Some(input));
}

#[test]
fn narrow_enlarged_views_keep_actions_and_the_full_title_available_in_every_locale() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 1);
    let first = &ids[0];
    for language in prompthub_native::locale::LANGUAGES {
        let (sender, updates) = tokio::sync::watch::channel(Reading::default());
        let mut window = Window::with_context(
            state.state.clone(),
            SearchQuery::default(),
            desktop().with(language).with(updates),
        );
        window.core.set_viewport(size(px(800.), px(600.)));
        sender
            .send(Reading {
                percent: 200,
                contrast: true,
            })
            .unwrap();
        window.render();
        for view in ["list", "grid"] {
            if view == "grid" {
                window.press("layout-grid");
            }
            let viewport = format!("prompt-{view}");
            for action in ["favorite", "edit", "copy"] {
                let name = format!("prompt-{action}-{first}");
                let attrs = &window.nodes[&window.id(&name)].accessibility;
                assert!(attrs.label.as_ref().unwrap().contains("Atlas 00"));
                assert!(!attrs.hint.as_deref().unwrap_or_default().is_empty());
                let bounds = window.core.measure(window.id(&name)).unwrap().frame.size;
                assert_eq!(bounds.height, bounds.width);
                assert!(
                    in_view(&window, &viewport, &name),
                    "{language}, {view}, {name}: {:?} in {:?}",
                    window.core.measure(window.id(&name)),
                    window.core.measure(window.id(&viewport))
                );
            }
        }
        window.press(&format!("prompt-edit-{first}"));
        window.until(|w| w.find("editor-title").is_some());
        let title = format!("Atlas 00 · {}", "跨语言".repeat(20));
        assert_eq!(window.text[&window.id("editor-title")], title);
        let content = match language {
            "zh" => "内容",
            "zh-TW" => "內容",
            "ja" => "内容",
            "fr" => "Contenu",
            "de" => "Inhalt",
            "es" => "Contenido",
            _ => "Content",
        };
        assert_eq!(window.label("editor-definition"), content);
    }
}

#[test]
fn populated_workbench_shows_complete_rows_and_usage_in_both_views() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 25);
    let mut window = library(state.state.clone(), SearchQuery::default());
    for (width, height, minimum) in [(1200., 800., 10), (800., 600., 6)] {
        window.core.set_viewport(size(px(width), px(height)));
        window.render();
        let list = window.core.measure(window.id("prompt-list")).unwrap();
        assert!(list.page.y + list.frame.size.height <= px(height));
        list::check_complete_rows(&window, minimum);
        for action in [
            "search-input",
            "sort-usage",
            "batch-toggle",
            "layout-grid",
            "page-next",
        ] {
            assert!(in_view(&window, "workbench-content", action), "{action}");
        }
    }
    window.press("sort-usage");
    window.until(|w| w.find("prompt-list").is_some());
    for (viewport, prefix) in [("prompt-list", "row"), ("prompt-grid", "card")] {
        let first = window.titles(&format!("prompt-{prefix}-"))[0];
        assert!(ids.iter().any(|id| id == first));
        for action in [prefix, "favorite", "edit", "copy"] {
            assert!(in_view(
                &window,
                viewport,
                &format!("prompt-{action}-{first}")
            ));
        }
        assert_eq!(
            window.text[&window.id(&format!("prompt-usage-{first}"))],
            "×0"
        );
        if prefix == "row" {
            window.press("layout-grid");
        }
    }
}

#[test]
fn edit_opens_content_once_and_cancel_returns_to_the_exact_invoker() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 2);
    let mut window = library(state.state.clone(), by_title());
    let id = &ids[1];
    let edit = format!("prompt-edit-{id}");
    for prefix in ["row", "card"] {
        if prefix == "card" {
            window.press("layout-grid");
        }
        let body = format!("prompt-{prefix}-{id}");
        window.press(&body);
        assert_eq!(window.focus, Some(window.id(&body)));
        assert!(window.nodes[&window.id(&body)].accessibility.state.selected);
        assert!(window.find("editor-title").is_none());
        window.press(&edit);
        assert!(window.find(&format!("prompt-info-{id}")).is_none());
        window.until(|w| w.find("editor-body").is_some());
        assert!(window.text[&window.id("editor-title")].starts_with("Atlas 01"));
        assert!(
            window.nodes[&window.id("editor-definition")]
                .accessibility
                .state
                .selected
        );
        window.command("escape");
        assert!(window.find("editor-title").is_none());
        assert_eq!(window.focus, Some(window.id(&edit)));
    }
}

fn click(w: &mut Window, name: &str, clicks: u32, dx: f32) {
    let id = w.id(name);
    let mut press = nsh_core::PressEvent {
        clicks,
        page_position: w.core.measure(id).unwrap().page,
        ..Default::default()
    };
    for kind in [EventKind::PressDown, EventKind::PressUp, EventKind::Press] {
        w.core
            .component_event(id, kind, &EventPayload::Press(press));
        if kind == EventKind::PressDown {
            press.page_position.x += px(dx);
        }
        w.render();
    }
}

#[test]
fn double_click_requires_two_primary_presses_on_the_same_mounted_body() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 25);
    let mut window = library(state.state.clone(), by_title());
    for prefix in ["row", "card"] {
        if prefix == "card" {
            window.press("layout-grid");
        }
        let first = format!("prompt-{prefix}-{}", ids[0]);
        let second = format!("prompt-{prefix}-{}", ids[1]);
        click(&mut window, &first, 1, 0.);
        assert_eq!(window.focus, Some(window.id(&first)));
        click(&mut window, &second, 2, 0.);
        assert!(window.label(&second).contains("Selected"));
        click(&mut window, &first, 1, 0.);
        click(&mut window, &first, 2, 48.);
        assert!(window.find("prompt-editor").is_none());
        window.press(&first);
        window.press(&first);
        assert!(window.find("prompt-editor").is_none());
        click(&mut window, &first, 1, 0.);
        assert!(window.find("prompt-editor").is_none());
        click(&mut window, &first, 2, 0.);
        window.until(|w| w.find("editor-title").is_some());
        assert!(window.text[&window.id("editor-title")].starts_with("Atlas 00"));
        window.command("escape");
        assert_eq!(window.focus, Some(window.id(&first)));
    }
}

#[derive(Clone, Copy)]
enum KeyState {
    Down,
    Repeat,
    Composing,
}

fn key_input(w: &mut Window, name: &str, stroke: &str, state: KeyState) {
    let stroke = Keystroke::parse_with(stroke, cfg!(target_os = "macos")).unwrap();
    let id = w.id(name);
    let captured = w.nodes[&id].key_capture.captures_key(Some(&stroke));
    // NSH emits a Press for uncaptured Enter and Space, including repeats.
    if !captured && nsh_core::input::presses_focused_control(stroke.key, stroke.modifiers) {
        w.press(name);
        return;
    }
    let mut key = KeyEvent::default();
    key.key = match stroke.key {
        Key::Enter => "Enter".into(),
        Key::Char(c) => c.to_string().into(),
        _ => unreachable!(),
    };
    key.default_prevented = captured;
    key.repeat = matches!(state, KeyState::Repeat);
    key.is_composing = matches!(state, KeyState::Composing);
    key.modifiers = stroke.modifiers;
    w.core
        .component_event(id, EventKind::KeyDown, &EventPayload::Key(key));
    w.render();
}

fn counting_window(state: Arc<AppState>, context: EngineContext) -> (Window, Arc<AtomicUsize>) {
    let writes = Arc::new(AtomicUsize::new(0));
    let count = writes.clone();
    let clipboard = crate::copy::Clipboard(Arc::new(move |_| {
        count.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }));
    (
        Window::with_context(state, by_title(), context.with(clipboard)),
        writes,
    )
}

#[test]
fn focused_body_ignores_held_and_composing_activation() {
    for prefix in ["row", "card"] {
        let root = tempfile::tempdir().unwrap();
        let state = startup::open(root.path()).unwrap();
        let id = &seed(&state, 1)[0];
        let mut w = library(state.state.clone(), by_title());
        if prefix == "card" {
            w.press("layout-grid");
        }
        let body = format!("prompt-{prefix}-{id}");
        w.press("batch-toggle");
        let mut selected = false;
        for key in ["space", "shift+space", "enter", "shift+enter"] {
            selected = !selected;
            for input in [KeyState::Down, KeyState::Repeat, KeyState::Composing] {
                key_input(&mut w, &body, key, input);
                assert_eq!(
                    w.nodes[&w.id(&body)].accessibility.state.selected,
                    selected,
                    "{key}"
                );
                assert!(w.find("prompt-editor").is_none());
            }
        }
        w.press("batch-toggle");
        key_input(&mut w, &body, "shift+enter", KeyState::Down);
        assert!(w.nodes[&w.id(&body)].accessibility.state.selected);
        assert!(w.find("prompt-editor").is_none());
    }
}

#[test]
fn copy_feedback_follows_only_the_invoked_prompt_and_does_not_resize_the_button() {
    for layout in ["layout-list", "layout-grid"] {
        let root = tempfile::tempdir().unwrap();
        let state = startup::open(root.path()).unwrap();
        let ids = seed(&state, 2);
        let writes = AtomicUsize::new(0);
        let clipboard = crate::copy::Clipboard(Arc::new(move |_| {
            if writes.fetch_add(1, Ordering::SeqCst) == 0 {
                Ok(())
            } else {
                Err(prompthub_core::error::AppError::internal(
                    "clipboard denied",
                ))
            }
        }));
        let mut w =
            Window::with_context(state.state.clone(), by_title(), desktop().with(clipboard));
        w.press(layout);
        let first = format!("prompt-copy-{}", ids[0]);
        let second = format!("prompt-copy-{}", ids[1]);
        let a = w.label(&first).to_owned();
        let b = w.label(&second).to_owned();
        let size = w.core.measure(w.id(&first)).unwrap().frame.size;
        w.press(&first);
        w.until(|w| w.find("prompt-copy-feedback").is_some());
        assert_eq!(w.label(&first), format!("{a} · Copied"));
        assert_eq!(w.label(&second), b);
        assert_eq!(w.core.measure(w.id(&first)).unwrap().frame.size, size);
        w.press(&second);
        w.until(|w| !w.nodes[&w.id(&second)].accessibility.state.busy);
        assert_eq!(w.label(&first), a);
        assert_eq!(w.label(&second), format!("{b} · Failed"));
        assert_eq!(w.core.measure(w.id(&second)).unwrap().frame.size, size);
        let page = fetch_page(by_title(), &state).unwrap();
        assert_eq!(page.items[0].usage_count, 1);
        assert_eq!(page.items[1].usage_count, 0);
    }
}

#[test]
fn focused_copy_ignores_held_and_composing_activation() {
    for prefix in ["row", "card"] {
        let root = tempfile::tempdir().unwrap();
        let state = startup::open(root.path()).unwrap();
        let id = &seed(&state, 1)[0];
        let (mut w, writes) = counting_window(state.state.clone(), desktop());
        if prefix == "card" {
            w.press("layout-grid");
        }
        let body = format!("prompt-{prefix}-{id}");
        let copy = format!("prompt-copy-{id}");
        let usage = format!("prompt-usage-{id}");
        w.press("batch-toggle");
        w.press(&body);
        for (key, expected) in [
            ("enter", 1),
            ("space", 2),
            ("shift+enter", 3),
            ("shift+space", 4),
        ] {
            key_input(&mut w, &copy, key, KeyState::Down);
            w.until(|w| w.text[&w.id(&usage)] == format!("×{expected}"));
            for input in [KeyState::Repeat, KeyState::Composing] {
                key_input(&mut w, &copy, key, input);
                assert!(!w.nodes[&w.id(&copy)].accessibility.state.busy, "{key}");
            }
            assert_eq!(writes.load(Ordering::SeqCst), expected);
        }
        w.press(&copy);
        w.until(|w| w.text[&w.id(&usage)] == "×5");
        assert_eq!(writes.load(Ordering::SeqCst), 5);
        assert_eq!(
            fetch_page(by_title(), &state).unwrap().items[0].usage_count,
            5
        );
        assert!(w.nodes[&w.id(&body)].accessibility.state.selected);
    }
}

#[test]
fn focused_actions_accept_their_own_advertised_shortcuts() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let id = &seed(&state, 1)[0];
    let (mut w, writes) = counting_window(state.state.clone(), desktop());
    let favorite = format!("prompt-favorite-{id}");
    let copy = format!("prompt-copy-{id}");
    let usage = format!("prompt-usage-{id}");
    for (layout, expected) in [("list", 1), ("grid", 2)] {
        if layout == "grid" {
            w.press("layout-grid");
        }
        for (name, shortcut) in [(&favorite, "f"), (&copy, "mod+enter")] {
            let props = &w.nodes[&w.id(name)];
            let hint = props.accessibility.hint.as_deref().unwrap();
            let stroke = Keystroke::parse_with(shortcut, cfg!(target_os = "macos")).unwrap();
            let label = stroke.label(nsh_core::platform::Os::Windows, false);
            assert!(hint.ends_with(&label), "{hint}");
            assert!(props.key_capture.captures_key(Some(&stroke)), "{hint}");
        }
        let pressed = |w: &Window| w.nodes[&w.id(&favorite)].accessibility.state.pressed;
        let old = pressed(&w);
        key_input(&mut w, &copy, "f", KeyState::Down);
        key_input(&mut w, &favorite, "mod+enter", KeyState::Down);
        assert_eq!(pressed(&w), old);
        assert!(!w.nodes[&w.id(&copy)].accessibility.state.busy);
        key_input(&mut w, &favorite, "f", KeyState::Down);
        w.until(|w| pressed(w) != old);
        for input in [KeyState::Repeat, KeyState::Composing] {
            key_input(&mut w, &favorite, "f", input);
            assert_ne!(pressed(&w), old);
            assert!(!w.nodes[&w.id(&favorite)].accessibility.state.busy);
        }
        key_input(&mut w, &copy, "mod+enter", KeyState::Down);
        w.until(|w| w.text[&w.id(&usage)] == format!("×{expected}"));
        for input in [KeyState::Repeat, KeyState::Composing] {
            key_input(&mut w, &copy, "mod+enter", input);
            assert!(!w.nodes[&w.id(&copy)].accessibility.state.busy);
        }
        assert_eq!(writes.load(Ordering::SeqCst), expected);
    }
}

#[test]
fn batch_gestures_toggle_exact_ids_once_without_opening_or_redirecting_copy() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 2);
    for prefix in ["row", "card"] {
        let (mut w, writes) = counting_window(state.state.clone(), desktop());
        let before = fetch_page(by_title(), &state).unwrap();
        if prefix == "card" {
            w.press("layout-grid");
        }
        let first = format!("prompt-{prefix}-{}", ids[0]);
        let second = format!("prompt-{prefix}-{}", ids[1]);
        let edit = format!("prompt-edit-{}", ids[0]);
        let check = |w: &Window, expected: [bool; 2]| {
            assert_eq!(
                [&first, &second].map(|id| w.nodes[&w.id(id)].accessibility.state.selected),
                expected
            );
            assert!(w.find("prompt-editor").is_none());
        };
        w.press("batch-toggle");
        click(&mut w, &first, 1, 0.);
        check(&w, [true, false]);
        click(&mut w, &first, 2, 0.);
        check(&w, [true, false]);
        click(&mut w, &first, 1, 0.);
        click(&mut w, &second, 2, 0.);
        check(&w, [false, true]);
        for input in [KeyState::Repeat, KeyState::Composing] {
            key_input(&mut w, &second, "enter", input);
            key_input(&mut w, &second, "mod+enter", input);
            check(&w, [false, true]);
        }
        assert_eq!(writes.load(Ordering::SeqCst), 0);
        w.key(&first, "Enter");
        check(&w, [true, true]);
        w.press(&first);
        check(&w, [false, true]);
        assert!(w.nodes[&w.id(&edit)].accessibility.state.disabled);
        w.press(&edit);
        w.key(&edit, "Enter");
        click(&mut w, &edit, 1, 0.);
        check(&w, [false, true]);
        let favorite = format!("prompt-favorite-{}", ids[0]);
        let old = w.nodes[&w.id(&favorite)].accessibility.state.pressed;
        w.press(&favorite);
        w.until(|w| w.nodes[&w.id(&favorite)].accessibility.state.pressed != old);
        check(&w, [false, true]);
        key_input(&mut w, &first, "mod+enter", KeyState::Down);
        w.until(|w| w.find("prompt-copy-feedback").is_some());
        check(&w, [false, true]);
        let usage = format!("prompt-usage-{}", ids[0]);
        let expected = before.items[0].usage_count + 1;
        assert_eq!(w.text[&w.id(&usage)], format!("×{expected}"));
        assert!(
            w.nodes[&w.id(&first)]
                .accessibility
                .hint
                .as_deref()
                .unwrap()
                .contains(&format!("Uses: {expected}"))
        );
        let after = fetch_page(by_title(), &state).unwrap();
        assert_eq!(writes.load(Ordering::SeqCst), 1);
        assert_eq!(after.items[0].usage_count, before.items[0].usage_count + 1);
        assert_eq!(after.items[1].usage_count, 0);
    }
}

#[test]
fn locked_actions_expose_public_info_only_and_refuse_batch_and_copy() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    security_set_master_password("synthetic fixture".into(), &state).unwrap();
    let prompt = prompt_create(
        PromptCreate {
            title: "Public heading".into(),
            description: Some("secret description".into()),
            is_private: Some(true),
            user_prompt: "secret contents".into(),
            tags: Some(vec!["Public tag".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    security_lock(&state).unwrap();
    let id = prompt.id;
    let (mut w, writes) = counting_window(state.state.clone(), desktop());
    let info = format!("prompt-show-info-{id}");
    let panel = format!("prompt-info-{id}");
    let copy = format!("prompt-copy-{id}");
    for prefix in ["row", "card"] {
        if prefix == "card" {
            w.press("layout-grid");
        }
        let body = format!("prompt-{prefix}-{id}");
        let hint = w.nodes[&w.id(&body)].accessibility.hint.as_deref().unwrap();
        assert!(hint.contains("Info") && !hint.contains("Ctrl") && !hint.contains("Press F"));
        assert!(w.label(&info).contains("Public heading"));
        assert!(w.label(&copy).contains("Unlock to copy"));
        assert!(w.nodes[&w.id(&copy)].accessibility.state.disabled);
        assert!(w.find(&format!("prompt-edit-{id}")).is_none());
        w.press(&copy);
        key_input(&mut w, &body, "mod+enter", KeyState::Down);
        for action in 0..3 {
            match action {
                0 => w.press(&info),
                1 => w.key(&body, "Enter"),
                _ => {
                    click(&mut w, &body, 1, 0.);
                    click(&mut w, &body, 2, 0.);
                }
            }
            assert!(w.label(&panel).contains("Public heading"));
            assert!(w.find("prompt-editor").is_none());
            assert!(
                w.text
                    .values()
                    .any(|s| s.contains("Settings") && s.contains("Security"))
            );
            assert!(w.text.values().any(|s| s.contains("Public tag")));
            assert!(!w.text.values().any(|s| s.contains("secret")));
            assert!(
                !w.nodes
                    .values()
                    .any(|node| format!("{:?}", node.accessibility).contains("secret"))
            );
            press_label(&mut w, "Close");
            assert_eq!(w.focus, Some(w.id(if action == 0 { &info } else { &body })));
        }
        w.press("batch-toggle");
        click(&mut w, &body, 1, 0.);
        click(&mut w, &body, 2, 0.);
        assert!(w.nodes[&w.id(&info)].accessibility.state.disabled);
        w.press(&info);
        w.key(&info, "Enter");
        w.press(&copy);
        assert!(w.nodes[&w.id(&body)].accessibility.state.selected);
        assert!(w.find(&panel).is_none() && w.find("prompt-editor").is_none());
        w.press("batch-toggle");
        assert_eq!(writes.load(Ordering::SeqCst), 0);
        assert_eq!(
            fetch_page(by_title(), &state).unwrap().items[0].usage_count,
            0
        );
    }
}

#[test]
fn a_late_page_and_its_actions_cannot_restore_an_earlier_authorization() {
    use prompthub_core::commands::security::security_unlock;
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let password = "synthetic fixture";
    security_set_master_password(password.into(), &state).unwrap();
    let id = prompt_create(
        PromptCreate {
            title: "Public heading".into(),
            description: Some("previous description".into()),
            is_private: Some(true),
            user_prompt: "previous body".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;
    for prefix in ["row", "card"] {
        let (release, gate) = tokio::sync::watch::channel(());
        let mut w = Window::with_context(state.state.clone(), by_title(), desktop().with(gate));
        if prefix == "card" {
            w.press("layout-grid");
        }
        let row = format!("prompt-{prefix}-{id}");
        let old = w.id(&row);
        security_lock(&state).unwrap();
        security_unlock(password.into(), &state).unwrap();
        // An activation may be delivered before the watch notification.
        w.focus = None;
        w.press(&format!("prompt-edit-{id}"));
        release.send(()).unwrap();
        w.render();
        assert!(w.find("prompt-editor").is_none());
        assert_ne!(w.focus, Some(old));
        assert!(!w.nodes.contains_key(&old));
        assert!(!w.text.values().any(|s| s.contains("previous body")));
        w.until(|w| w.find(&row).is_some());
        assert_ne!(w.focus, Some(w.id(&row)));
        assert!(!w.nodes[&w.id(&row)].accessibility.state.selected);
    }
}

#[test]
fn enlarged_list_rows_and_grid_bands_place_their_own_actions_before_the_next_item() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 7);
    let (send, reading) = tokio::sync::watch::channel(Reading::default());
    let mut w = Window::with_context(state.state.clone(), by_title(), desktop().with(reading));
    w.core.set_viewport(size(px(800.), px(600.)));
    send.send(Reading {
        percent: 200,
        contrast: false,
    })
    .unwrap();
    w.render();
    for (prefix, expected) in [("row", 140.), ("card", 300.)] {
        if prefix == "card" {
            w.press("layout-grid");
        }
        let measure = |role: &str, index: usize| {
            w.core
                .measure(w.id(&format!("prompt-{role}-{}", ids[index])))
                .unwrap()
        };
        let first = measure(prefix, 0);
        let next = measure(prefix, 1);
        assert_eq!(next.page.y - first.page.y, px(expected), "{prefix}");
        for action in ["favorite", "edit", "copy"] {
            let button = measure(action, 0);
            assert!(button.page.y >= first.page.y + first.frame.size.height);
            assert!(button.page.y + button.frame.size.height <= next.page.y);
        }
    }
}

#[test]
fn recycled_clicks_busy_buttons_and_key_repeats_never_launch_a_second_operation() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 50);
    let pool = state.pool.lock().unwrap().clone().unwrap();
    for (prefix, list) in [("row", "prompt-list"), ("card", "prompt-grid")] {
        let (send, reading) = tokio::sync::watch::channel(Reading::default());
        let (mut w, writes) = counting_window(state.state.clone(), desktop().with(reading));
        w.core.set_viewport(size(px(800.), px(600.)));
        w.render();
        if prefix == "card" {
            w.press("layout-grid");
        }
        let first = format!("prompt-{prefix}-{}", ids[0]);
        let last = format!("prompt-{prefix}-{}", ids[49]);
        let original = w.id(&first);
        click(&mut w, &first, 1, 0.);
        send.send(Reading {
            percent: 150,
            contrast: false,
        })
        .unwrap();
        w.render();
        assert_ne!(w.id(&first), original);
        click(&mut w, &first, 2, 0.);
        assert!(w.find("prompt-editor").is_none());
        click(&mut w, &first, 1, 0.);
        let (_, content, frame, _) = w.core.scroll_listener(w.id(list)).unwrap();
        w.scroll_to(list, content.height.0 - frame.height.0);
        assert!(w.find(&last).is_some());
        click(&mut w, &last, 2, 0.);
        assert!(w.label(&last).contains("Selected"));
        key_input(&mut w, &last, "enter", KeyState::Repeat);
        key_input(&mut w, &last, "enter", KeyState::Composing);
        assert!(w.find("prompt-editor").is_none());
        let edit = format!("prompt-edit-{}", ids[49]);
        let copy = format!("prompt-copy-{}", ids[49]);
        let favorite = format!("prompt-favorite-{}", ids[49]);
        let old = w.nodes[&w.id(&favorite)].accessibility.state.pressed;
        let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
        click(&mut w, &last, 1, 0.);
        click(&mut w, &copy, 1, 0.);
        assert!(
            !w.nodes[&w.id(&last)]
                .accessibility
                .hint
                .as_deref()
                .unwrap()
                .contains("Press F")
        );
        w.press(&edit);
        w.press(&favorite);
        w.press(&copy);
        w.key(&last, "Enter");
        assert!(w.find("prompt-editor").is_none());
        drop(held);
        w.until(|w| w.find("prompt-copy-feedback").is_some());
        assert_eq!(writes.load(Ordering::SeqCst), 1);
        assert_eq!(w.nodes[&w.id(&favorite)].accessibility.state.pressed, old);
        click(&mut w, &last, 2, 0.);
        assert!(w.find("prompt-editor").is_none());
        let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
        w.key(&last, "f");
        w.press(&copy);
        w.press(&edit);
        assert!(w.find("prompt-editor").is_none());
        drop(held);
        w.until(|w| w.nodes[&w.id(&favorite)].accessibility.state.pressed != old);
        assert_eq!(writes.load(Ordering::SeqCst), 1);
    }
}
