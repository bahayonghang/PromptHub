use super::*;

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

#[test]
fn a_new_grid_cursor_beats_the_saved_list_position() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 25);
    let mut window = library(state.state.clone(), by_title());
    window.press(&format!("prompt-row-{}", ids[0]));
    window.press("layout-grid");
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
            for action in ["favorite", "details", "copy"] {
                let name = format!("prompt-{action}-{first}");
                assert!(
                    in_view(&window, &viewport, &name),
                    "{language}, {view}, {name}: {:?} in {:?}",
                    window.core.measure(window.id(&name)),
                    window.core.measure(window.id(&viewport))
                );
            }
        }
        window.press(&format!("prompt-details-{first}"));
        let title = format!("Atlas 00 · {}", "跨语言".repeat(20));
        assert!(
            window
                .label(&format!("prompt-info-{first}"))
                .contains(&title)
        );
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
        let count = window
            .titles("prompt-row-")
            .iter()
            .filter(|id| in_view(&window, "prompt-list", &format!("prompt-row-{id}")))
            .count();
        assert!(count >= minimum, "{width}×{height}: {count} full rows");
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
        for action in [prefix, "favorite", "details", "copy"] {
            assert!(in_view(
                &window,
                viewport,
                &format!("prompt-{action}-{first}")
            ));
        }
        assert!(window.text.values().any(|value| value == "Uses: 0"));
        if prefix == "row" {
            window.press("layout-grid");
        }
    }
}
