use super::*;
use nsh_core::keymap::{Key, Keystroke};
use std::sync::atomic::{AtomicUsize, Ordering};

mod badges;
mod cards;
mod dpi;
mod list;
mod states;

fn desktop() -> EngineContext {
    EngineContext::default().with(commands::Workbench(nsh_core::element::Environment {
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
    window.key(&format!("prompt-row-{}", ids[0]), "Home");
    window.press("layout-grid");
    // Move the fifth band into view before choosing the new cursor.
    let grid = window.id("prompt-grid");
    let (_, content, _, _) = window.core.scroll_listener(grid).unwrap();
    window.scroll_to("prompt-grid", 3. * content.height.0 / 9.);
    let card = format!("prompt-card-{}", ids[14]);
    assert!(in_view(&window, "prompt-grid", &card));
    window.key(&format!("prompt-card-{}", ids[13]), "ArrowRight");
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
    window.key(&format!("prompt-row-{}", ids[0]), "Home");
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

fn search_composition(window: &mut Window, preedit: &str) {
    use nsh_core::PayloadValue;

    let input = window.id("search-input");
    let event = EventPayload::Map(vec![
        ("composing", PayloadValue::Bool(!preedit.is_empty())),
        ("text", PayloadValue::Str(preedit.into())),
    ]);
    assert!(
        window
            .core
            .component_event(input, EventKind::CompositionChange, &event)
    );
    window.render();
}

#[test]
fn organize_batch_ime_replacement_keeps_the_committed_page_until_a_different_commit() {
    use nsh_core::time::Clock;

    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 3);
    let clock = Clock::manual(std::time::SystemTime::now());
    let _clock = clock.enter();
    let mut w = library(
        state.state.clone(),
        SearchQuery {
            keyword: Some("Atlas content".into()),
            offset: Some(1),
            limit: Some(1),
            ..by_title()
        },
    );
    let row = format!("prompt-row-{}", ids[1]);
    w.press("batch-toggle");
    w.invoke(&row);

    // NSH removes the selection ("tl") before reporting the first marked text.
    w.type_text("search-input", "Aas content", 1);
    search_composition(&mut w, "t");
    search_composition(&mut w, "tl");
    clock.advance_to(clock.now() + Duration::from_secs(1));
    w.render();
    w.press("batch-delete");
    assert!(w.find("organize-dialog").is_none());
    assert!(w.find("batch-notice").is_none());
    assert!(w.label("batch-count").starts_with("Selected: 1"));

    // Cancellation sends no final ChangeText. Keep the original page and ID.
    search_composition(&mut w, "");
    clock.advance_to(w.core.next_task_timer().unwrap());
    w.render();
    w.until(|w| w.settled() && w.find(&row).is_some());
    assert_eq!(w.text[&w.id("search-input")], "Atlas content");
    assert!(w.label(&row).contains("Selected"));
    assert!(w.find("batch-notice").is_none());

    // A replacement with the same predicate keeps the checks. Start another
    // composition before its debounce can publish.
    w.type_text("search-input", "Atlas ", 2);
    search_composition(&mut w, "con");
    w.type_text("search-input", "Atlas  content", 3);
    search_composition(&mut w, "");
    assert!(w.find("batch-notice").is_none());
    w.type_text("search-input", "Atlas  ", 4);
    search_composition(&mut w, "0");
    w.type_text("search-input", "Atlas  02", 5);
    assert!(w.find("batch-notice").is_none());
    search_composition(&mut w, "");
    w.press("batch-page");
    w.press("batch-delete");
    assert!(w.find("organize-dialog").is_none());
    assert_eq!(w.label("batch-count"), "Selected: 0 · Off page: 0");
    assert_eq!(
        w.label("batch-notice"),
        "Search changed. Selection cleared."
    );
    clock.advance_to(w.core.next_task_timer().unwrap());
    w.render();
    w.until(|w| w.settled() && w.find("prompt-list").is_some());
    assert_eq!(w.titles("prompt-row-"), [ids[2].as_str()]);
    assert_eq!(w.label("batch-count"), "Selected: 0 · Off page: 0");
}

#[test]
fn organize_batch_plain_deletion_settles_before_a_read_or_a_queued_batch_action() {
    use nsh_core::time::Clock;

    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 2);
    let clock = Clock::manual(std::time::SystemTime::now());
    let _clock = clock.enter();
    let mut w = library(
        state.state.clone(),
        SearchQuery {
            keyword: Some("Atlas content 01".into()),
            ..by_title()
        },
    );
    w.press("batch-toggle");
    w.press("batch-page");
    assert_eq!(w.label("batch-count"), "Selected: 1 · Off page: 0");

    w.type_text("search-input", "Atlas content", 1);
    clock.advance_to(w.core.next_task_timer().unwrap());
    w.render();
    w.until(|w| w.settled() && w.find("prompt-list").is_some());
    assert_eq!(w.titles("prompt-row-"), [ids[0].as_str(), ids[1].as_str()]);
    assert_eq!(w.label("batch-count"), "Selected: 0 · Off page: 0");
    assert!(w.find("batch-notice").is_some());

    w.press("batch-page");
    w.type_text("search-input", "Atlas", 2);
    w.press("batch-page");
    w.press("batch-delete");
    assert!(w.find("organize-dialog").is_none());
    assert_eq!(w.label("batch-count"), "Selected: 0 · Off page: 0");
    w.press("sort-created");
    w.until(|w| w.settled() && w.find("prompt-list").is_some());
    w.press("batch-page");
    w.press("batch-delete");
    w.type_text("search-input", "", 3);
    w.press("organize-confirm");
    assert!(w.find("organize-dialog").is_none());
    assert_eq!(w.label("batch-count"), "Selected: 0 · Off page: 0");
    assert_eq!(fetch_page(by_title(), &state).unwrap().total, 2);
}

#[test]
fn search_waits_for_commit_and_keeps_the_scope_on_a_large_paged_library() {
    use nsh_core::time::Clock;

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
    search_composition(&mut window, "nee");
    window.type_text("search-input", "nee", 1);
    clock.advance_to(clock.now() + Duration::from_secs(1));
    window.render();
    assert_eq!(
        window.text[&window.id("search-results")],
        words.page_range(51, 100, 5000)
    );
    assert!(window.find("prompt-row-PH00102").is_some());
    window.type_text("search-input", "needle", 2);
    search_composition(&mut window, "");
    assert_eq!(
        window.text[&window.id("search-results")],
        words.page_range(51, 100, 5000)
    );
    assert!(window.find("prompt-row-PH00102").is_some());
    let refresh = &window.nodes[&window.id("search-refresh")]
        .accessibility
        .state;
    assert!(refresh.busy && !refresh.disabled);
    assert!(
        window.nodes[&window.id("search-results")]
            .accessibility
            .state
            .busy
    );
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
            for action in ["favorite", "copy"] {
                let name = format!("prompt-{action}-{first}");
                let attrs = &window.nodes[&window.id(&name)].accessibility;
                assert!(attrs.label.as_ref().unwrap().starts_with("Atlas 00 · "));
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
        window.invoke(&format!("prompt-card-{first}"));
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
            "search-refresh",
            "sort-usage",
            "batch-toggle",
            "layout-grid",
            "search-results",
        ] {
            assert!(in_view(&window, "workbench-content", action), "{action}");
        }
        assert!(window.find("page-previous").is_none());
        assert!(window.find("page-next").is_none());
    }
    window.press("sort-usage");
    window.until(|w| w.settled() && w.find("prompt-list").is_some());
    for (viewport, prefix) in [("prompt-list", "row"), ("prompt-grid", "card")] {
        let first = window.titles(&format!("prompt-{prefix}-"))[0];
        assert!(ids.iter().any(|id| id == first));
        for action in [prefix, "favorite", "copy"] {
            assert!(in_view(
                &window,
                viewport,
                &format!("prompt-{action}-{first}")
            ));
        }
        assert_eq!(
            window.text[&window.id(&format!("prompt-usage-{first}"))],
            ""
        );
        assert!(
            window
                .label(&format!("prompt-count-{first}"))
                .contains("Uses: 0")
        );
        let count_size = window
            .core
            .measure(window.id(&format!("prompt-count-{first}")))
            .unwrap()
            .frame
            .size;
        assert!(count_size.width.0 > 0. && count_size.height.0 > 0.);
        if prefix == "row" {
            window.press("layout-grid");
        }
    }
}

#[test]
fn first_click_opens_content_once_and_cancel_returns_to_the_exact_invoker() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 2);
    let mut window = library(state.state.clone(), by_title());
    let id = &ids[1];
    for prefix in ["row", "card"] {
        if prefix == "card" {
            window.press("layout-grid");
        }
        let body = format!("prompt-{prefix}-{id}");
        let part = if prefix == "row" {
            "heading"
        } else {
            "preview"
        };
        let press = down(&mut window, &body, &format!("prompt-{part}-{id}"), 1);
        assert!(window.find("prompt-editor").is_none());
        release(&mut window, &body, press);
        assert!(window.find(&format!("prompt-info-{id}")).is_none());
        assert!(window.find(&format!("prompt-edit-{id}")).is_none());
        window.until(|w| w.find("editor-body").is_some());
        let title = window.id("editor-title");
        assert!(window.text[&title].starts_with("Atlas 01"));
        click(&mut window, &body, 2, 0.);
        assert_eq!(window.id("editor-title"), title);
        assert!(
            window.nodes[&window.id("editor-definition")]
                .accessibility
                .state
                .selected
        );
        window.command("escape");
        assert!(window.find("editor-title").is_none());
        assert_eq!(window.focus, Some(window.id(&body)));
    }
}

fn down(w: &mut Window, body: &str, part: &str, clicks: u32) -> nsh_core::PressEvent {
    let id = w.id(body);
    let bounds = |name| {
        let m = w.core.measure(w.id(name)).unwrap();
        Bounds::new(m.page, m.frame.size)
    };
    let target = bounds(part);
    assert!(target.is_contained_within(&bounds(body)));
    let press = nsh_core::PressEvent {
        clicks,
        page_position: target.center(),
        ..Default::default()
    };
    w.core
        .component_event(id, EventKind::PressDown, &EventPayload::Press(press));
    w.render();
    press
}

fn release(w: &mut Window, name: &str, press: nsh_core::PressEvent) {
    let id = w.id(name);
    for kind in [EventKind::PressUp, EventKind::Press] {
        w.core
            .component_event(id, kind, &EventPayload::Press(press));
        w.render();
    }
}

fn click(w: &mut Window, name: &str, clicks: u32, dx: f32) {
    let mut press = down(w, name, name, clicks);
    press.page_position.x += px(dx);
    release(w, name, press);
}

#[test]
fn double_click_cannot_commit_or_close_the_newly_opened_dialog() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 2);
    for prefix in ["row", "card"] {
        let mut w = library(state.state.clone(), by_title());
        if prefix == "card" {
            w.press("layout-grid");
        }
        let body = format!("prompt-{prefix}-{}", ids[1]);
        click(&mut w, &body, 1, 0.);
        w.until(|w| w.find("editor-body").is_some());
        let draft = format!("New draft from {prefix}");
        w.type_value("editor-body", &draft);
        for button in ["editor-save", "editor-close"] {
            click(&mut w, button, 2, 0.);
            assert!(w.find("editor-confirm").is_none());
            assert!(w.text.values().any(|s| s == "Unsaved changes"));
            assert!(w.find("editor-body").is_some());
        }
        w.press("editor-save");
        w.until(|w| w.text.values().any(|s| s == "Saved"));
        w.press("editor-close");
        w.until(|w| w.focus == w.find(&body) && w.find(&body).is_some());
        let saved = prompthub_core::commands::prompt::prompt_get(ids[1].clone(), &state).unwrap();
        assert_eq!(saved.user_prompt, draft);
        assert_eq!(saved.id, ids[1]);
    }
}

#[test]
fn deleting_the_invoked_prompt_restores_its_visible_neighbor_or_empty_control() {
    for (prefix, list) in [("row", "prompt-list"), ("card", "prompt-grid")] {
        let root = tempfile::tempdir().unwrap();
        let state = startup::open(root.path()).unwrap();
        let ids = seed(&state, 42);
        let mut w = library(state.state.clone(), by_title());
        if prefix == "card" {
            w.press("layout-grid");
        }
        let (_, content, _, _) = w.core.scroll_listener(w.id(list)).unwrap();
        let offset = content.height.0 / 42. * 12.25;
        w.scroll_to(list, offset);
        let body = format!("prompt-{prefix}-{}", ids[15]);
        let next = format!("prompt-{prefix}-{}", ids[16]);
        assert!(in_view(&w, list, &body));
        click(&mut w, &body, 1, 0.);
        w.until(|w| w.find("editor-body").is_some());
        assert!(w.text[&w.id("editor-title")].starts_with("Atlas 15"));
        w.press("editor-delete");
        assert!(w.find("editor-confirm").is_none());
        w.until(|w| {
            w.find(&body).is_none()
                && w.find(&next).is_some()
                && w.find("undo-toast").is_some()
                && w.focus == w.find(&next)
        });
        assert!(in_view(&w, list, &next));
        assert!((w.scroll[&w.id(list)] - offset).abs() < 1.);
        let page = fetch_page(by_title(), &state).unwrap();
        assert!(!page.items.iter().any(|item| item.id == ids[15]));
        assert_eq!(page.items[15].id, ids[16]);
        assert_eq!(
            prompthub_core::commands::prompt::prompt_counts(&state)
                .unwrap()
                .trash,
            1
        );
    }

    for filtered in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let state = startup::open(root.path()).unwrap();
        let ids = seed(&state, if filtered { 2 } else { 1 });
        let mut w = library(
            state.state.clone(),
            SearchQuery {
                keyword: filtered.then(|| "Atlas 00".into()),
                ..by_title()
            },
        );
        let body = format!("prompt-row-{}", ids[0]);
        w.invoke(&body);
        w.until(|w| w.find("editor-body").is_some());
        w.press("editor-delete");
        assert!(w.find("editor-confirm").is_none());
        let target = if filtered {
            "search-input"
        } else {
            "prompt-new"
        };
        w.until(|w| {
            w.find(&body).is_none()
                && w.find("undo-toast").is_some()
                && w.focus == Some(w.id(target))
        });
        assert_eq!(w.find("search-reset").is_some(), filtered);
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
                    w.nodes[&w.id(&body)].accessibility.state.checked,
                    Some(if selected {
                        Checked::True
                    } else {
                        Checked::False
                    }),
                    "{key}"
                );
                assert!(w.find("prompt-editor").is_none());
            }
        }
        w.press("batch-toggle");
        for key in ["space", "shift+space", "shift+enter"] {
            key_input(&mut w, &body, key, KeyState::Down);
            assert!(w.find("prompt-editor").is_none());
            assert!(w.find("batch-count").is_none());
        }
        key_input(&mut w, &body, "enter", KeyState::Down);
        w.until(|w| w.find("editor-body").is_some());
        assert!(w.text[&w.id("editor-title")].starts_with("Atlas 00"));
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
        w.invoke(&body);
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
        assert_eq!(
            w.nodes[&w.id(&body)].accessibility.state.checked,
            Some(Checked::True)
        );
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
        let mark = format!("prompt-check-{}", ids[0]);
        let mode = |w: &Window| {
            let a = &w.nodes[&w.id("batch-toggle")].accessibility;
            assert_eq!(a.role, AccessibilityRole::Checkbox);
            assert_eq!(w.label("batch-toggle"), "Multi-select");
            a.state.checked.unwrap()
        };
        assert_eq!(mode(&w), Checked::False);
        assert!(w.find(&mark).is_none());
        let stale = down(&mut w, &first, &first, 1);
        let check = |w: &Window, expected: [bool; 2]| {
            assert_eq!(
                [&first, &second].map(|id| w.nodes[&w.id(id)].accessibility.state.checked),
                expected.map(|on| Some(if on { Checked::True } else { Checked::False }))
            );
            assert!(w.find("prompt-editor").is_none());
        };
        w.press("batch-toggle");
        assert_eq!(mode(&w), Checked::True);
        release(&mut w, &first, stale);
        check(&w, [false, false]);
        let stale = down(&mut w, &first, &first, 1);
        release(&mut w, &second, stale);
        check(&w, [false, false]);
        assert!(w.label(&first).contains(" · Toggle selection"));
        let key = if prefix == "row" { "heading" } else { "title" };
        let title = w
            .core
            .measure(w.id(&format!("prompt-{key}-{}", ids[0])))
            .unwrap();
        let tick = w.core.measure(w.id(&mark)).unwrap();
        if prefix == "row" {
            assert!(tick.page.x + tick.frame.size.width <= title.page.x);
        } else {
            assert!(tick.page.x >= title.page.x + title.frame.size.width);
            assert_eq!(tick.page.y, title.page.y);
        }
        let press = down(&mut w, &first, &mark, 1);
        check(&w, [false, false]);
        release(&mut w, &first, press);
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
        key_input(&mut w, &first, "space", KeyState::Down);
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
        w.press("batch-toggle");
        assert_eq!(mode(&w), Checked::False);
        assert!(w.find(&mark).is_none());
        w.press("batch-toggle");
        check(&w, [false, false]);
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
    let star = format!("prompt-favorite-{id}");
    let panel = format!("prompt-info-{id}");
    let copy = format!("prompt-copy-{id}");
    for prefix in ["row", "card"] {
        if prefix == "card" {
            w.press("layout-grid");
        }
        let body = format!("prompt-{prefix}-{id}");
        let hint = w.nodes[&w.id(&body)].accessibility.hint.as_deref().unwrap();
        assert!(hint.contains("Info") && !hint.contains("Ctrl") && !hint.contains("Press F"));
        assert!(w.label(&body).starts_with("Public heading · Info · Locked"));
        assert!(w.find(&format!("prompt-show-info-{id}")).is_none());
        assert!(w.label(&star).starts_with("Public heading · Unlock"));
        assert!(
            w.label(&copy)
                .starts_with("Public heading · Unlock to copy")
        );
        assert!(w.nodes[&w.id(&copy)].accessibility.state.disabled);
        w.press(&star);
        assert!(w.text[&w.id("favorite-error")].starts_with("Unlock"));
        assert!(w.find("favorite-retry").is_none());
        assert!(!fetch_page(by_title(), &state).unwrap().items[0].is_favorite);
        assert!(w.find(&panel).is_none());
        assert!(w.find(&format!("prompt-edit-{id}")).is_none());
        w.press(&copy);
        key_input(&mut w, &body, "mod+enter", KeyState::Down);
        for action in 0..3 {
            match action {
                0 => w.invoke(&body),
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
            click(&mut w, "prompt-info-close", 2, 0.);
            assert!(w.find(&panel).is_some());
            press_label(&mut w, "Close");
            assert_eq!(w.focus, Some(w.id(&body)));
        }
        w.press("batch-toggle");
        click(&mut w, &body, 1, 0.);
        click(&mut w, &body, 2, 0.);
        w.press(&copy);
        assert_eq!(
            w.nodes[&w.id(&body)].accessibility.state.checked,
            Some(Checked::True)
        );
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
        let (publish, gate) = tokio::sync::watch::channel(());
        let mut w = Window::with_context(state.state.clone(), by_title(), desktop().with(gate));
        if prefix == "card" {
            w.press("layout-grid");
        }
        let row = format!("prompt-{prefix}-{id}");
        let old = w.id(&row);
        let press = down(&mut w, &row, &row, 1);
        security_lock(&state).unwrap();
        security_unlock(password.into(), &state).unwrap();
        // An activation may be delivered before the watch notification.
        w.focus = None;
        release(&mut w, &row, press);
        publish.send(()).unwrap();
        w.render();
        assert!(w.find("prompt-editor").is_none());
        assert_ne!(w.focus, Some(old));
        assert!(!w.nodes.contains_key(&old));
        assert!(!w.text.values().any(|s| s.contains("previous body")));
        w.until(|w| w.find(&row).is_some());
        assert_ne!(w.focus, Some(w.id(&row)));
        assert!(!w.label(&row).contains("Selected"));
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
        for action in ["favorite", "copy"] {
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
        click(&mut w, &first, 1, 48.);
        assert!(w.find("prompt-editor").is_none());
        let held_press = down(&mut w, &first, &first, 1);
        send.send(Reading {
            percent: 150,
            contrast: false,
        })
        .unwrap();
        w.render();
        assert_ne!(w.id(&first), original);
        release(&mut w, &first, held_press);
        assert!(w.find("prompt-editor").is_none());
        let held_press = down(&mut w, &first, &first, 1);
        let (_, content, frame, _) = w.core.scroll_listener(w.id(list)).unwrap();
        w.scroll_to(list, content.height.0 - frame.height.0);
        assert!(w.find(&last).is_some());
        release(&mut w, &last, held_press);
        assert!(!w.label(&last).contains("Selected"));
        key_input(&mut w, &last, "enter", KeyState::Repeat);
        key_input(&mut w, &last, "enter", KeyState::Composing);
        assert!(w.find("prompt-editor").is_none());
        let copy = format!("prompt-copy-{}", ids[49]);
        let favorite = format!("prompt-favorite-{}", ids[49]);
        let old = w.nodes[&w.id(&favorite)].accessibility.state.pressed;
        let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
        click(&mut w, &copy, 1, 0.);
        assert!(
            !w.nodes[&w.id(&last)]
                .accessibility
                .hint
                .as_deref()
                .unwrap()
                .contains("Press F")
        );
        w.invoke(&last);
        w.press(&favorite);
        w.press(&copy);
        w.key(&last, "Enter");
        assert!(w.find("prompt-editor").is_none());
        drop(held);
        w.until(|w| w.find("prompt-copy-feedback").is_some());
        assert_eq!(writes.load(Ordering::SeqCst), 1);
        assert_eq!(w.nodes[&w.id(&favorite)].accessibility.state.pressed, old);
        assert!(w.find("prompt-editor").is_none());
        let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
        w.key(&last, "f");
        w.press(&copy);
        w.invoke(&last);
        assert!(w.find("prompt-editor").is_none());
        drop(held);
        w.until(|w| w.nodes[&w.id(&favorite)].accessibility.state.pressed != old);
        assert_eq!(writes.load(Ordering::SeqCst), 1);
    }
}
