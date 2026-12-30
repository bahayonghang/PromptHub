use super::*;
use prompthub_core::commands::{folder::folder_create, prompt::prompt_delete};
use prompthub_core::services::folder::CreateFolderInput;

#[test]
fn only_context_scrolls_and_compact_filters_preserve_the_active_task() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    for i in 0..24 {
        folder_create(
            CreateFolderInput {
                name: format!("Folder {i} with a long name"),
                ..Default::default()
            },
            &state,
        )
        .unwrap();
    }
    seed(&state, 2);
    let mut window = Window::with_context(
        state.state.clone(),
        by_title(),
        desktop(nsh_core::platform::Os::Windows),
    );
    window.core.set_viewport(size(px(800.), px(600.)));
    window.render();
    let fixed = [
        "nav-identity",
        "nav-library",
        "filter-favorites",
        "nav-commands",
        "nav-settings",
    ];
    let positions = |w: &Window| fixed.map(|id| w.core.measure(w.id(id)).unwrap().page);
    let before = positions(&window);
    let scroller = window.id("nav-context-list");
    let (_, content, frame, _) = window.core.scroll_listener(scroller).unwrap();
    assert!(content.height.0 > frame.height.0 && frame.height.0 > 0.);
    window.scroll_to("nav-context-list", content.height.0 - frame.height.0);
    assert_eq!(positions(&window), before);
    window.press("filter-tag-alpha");
    window.until(|w| w.settled() && w.find("prompt-list").is_some());
    let library = window.id("nav-library");
    window.core.set_viewport(size(px(720.), px(600.)));
    window.render();
    assert_eq!(window.id("nav-library"), library);
    assert!(window.nodes[&library].accessibility.state.selected);
    // The compact dialog is taller than the rail. Acknowledge its restored
    // offset at the new scroll limit before inspecting culled tag controls.
    let open_filters = |window: &mut Window| {
        window.press("nav-context");
        assert_eq!(window.focus, Some(window.id("nav-context-close")));
        let list = window.id("nav-context-list");
        let (_, content, frame, _) = window.core.scroll_listener(list).unwrap();
        let restored = window.scroll[&list].min(content.height.0 - frame.height.0);
        assert!(restored > 0.);
        window.scroll_to("nav-context-list", restored);
    };
    open_filters(&mut window);
    assert!(
        window.nodes[&window.id("filter-tag-alpha")]
            .accessibility
            .state
            .selected
    );
    window.command("escape");
    assert_eq!(window.focus, Some(window.id("nav-context")));
    open_filters(&mut window);
    window.press("filter-tag-beta");
    assert!(window.find("nav-context-close").is_none());
    window.core.set_viewport(size(px(761.), px(600.)));
    window.render();
    assert!(window.find("remove-tag-alpha").is_some());
    assert!(window.find("remove-tag-beta").is_some());
}

fn filtered(state: Arc<AppState>) -> (Window, Vec<String>, f32) {
    let ids = seed(&state, 40);
    add(&state, "Outside scope");
    let mut window = Window::with_context(
        state,
        SearchQuery {
            keyword: Some("Atlas".into()),
            tags: Some(vec!["alpha".into()]),
            ..by_title()
        },
        desktop(nsh_core::platform::Os::Windows),
    );
    let (_, content, _, _) = window
        .core
        .scroll_listener(window.id("prompt-list"))
        .unwrap();
    let offset = content.height.0 / 40. * 13.25;
    window.scroll_to("prompt-list", offset);
    window.key(&format!("prompt-row-{}", ids[14]), "ArrowDown");
    (window, ids, offset)
}

#[test]
fn return_to_filtered_rows_restores_once_and_does_not_select_a_deleted_rows_neighbor() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let (mut window, ids, offset) = filtered(state.state.clone());
    let selected = format!("prompt-row-{}", ids[15]);
    window.press("nav-dashboard");
    window.press("nav-library");
    window.until(|w| w.find("prompt-list").is_some());
    assert_eq!(window.focus, Some(window.id(&selected)));
    assert!(window.label(&selected).contains("Selected"));
    assert!((window.scroll[&window.id("prompt-list")] - offset).abs() < 1.);
    window.press("nav-settings");
    window.press("nav-security");
    prompt_delete(ids[15].clone(), &state).unwrap();
    window.command("escape");
    let next = format!("prompt-row-{}", ids[16]);
    window.until(|w| w.find(&selected).is_none() && w.find(&next).is_some());
    assert!(window.find("remove-tag-alpha").is_some());
    assert_eq!(window.text[&window.id("search-input")], "Atlas");
    assert_eq!(window.focus, Some(window.id(&next)));
    assert!(!window.label(&next).contains("Selected"));
    assert!((window.scroll[&window.id("prompt-list")] - offset).abs() < 1.);
}

#[test]
fn late_return_does_not_reverse_scrolling_or_pull_focus_out_of_search() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let (mut window, ids, offset) = filtered(state.state.clone());
    window.press("nav-settings");
    prompt_delete(ids[15].clone(), &state).unwrap();
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    window.command("escape");
    let current = offset / 2.;
    window.scroll_to("prompt-list", current);
    window.command("mod+f");
    let search = window.id("search-input");
    window
        .core
        .set_states(search, nsh_core::tailwind::state::FOCUSED);
    window.render();
    drop(held);
    let selected = format!("prompt-row-{}", ids[15]);
    window.until(|w| w.find(&selected).is_none() && w.find("prompt-list").is_some());
    assert_eq!(window.focus, Some(search));
    assert!((window.scroll[&window.id("prompt-list")] - current).abs() < 1.);
}

#[test]
fn editor_opened_while_returning_follows_its_prompt_when_the_page_shrinks() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 3);
    let mut window = Window::with_context(
        state.state.clone(),
        by_title(),
        desktop(nsh_core::platform::Os::Windows),
    );
    let last = &ids[2];
    window.key(&format!("prompt-row-{last}"), "End");
    window.press("nav-dashboard");
    prompt_delete(ids[0].clone(), &state).unwrap();
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    window.press("nav-library");
    window.invoke(&format!("prompt-row-{last}"));
    drop(held);
    window.until(|w| w.titles("prompt-row-").len() == 2);
    window.until(|w| w.find("editor-body").is_some());
    assert!(window.text[&window.id("editor-title")].starts_with("Atlas 02"));
    window.command("escape");
    let survivor = format!("prompt-row-{last}");
    window.until(|w| w.focus == w.find(&survivor) && w.find(&survivor).is_some());
}

#[test]
fn a_removed_editor_target_returns_focus_to_a_surviving_unselected_row() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 2);
    let mut window = Window::with_context(
        state.state.clone(),
        by_title(),
        desktop(nsh_core::platform::Os::Windows),
    );
    window.key(&format!("prompt-row-{}", ids[0]), "ArrowDown");
    window.press("nav-dashboard");
    prompt_delete(ids[1].clone(), &state).unwrap();
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    window.press("nav-library");
    window.invoke(&format!("prompt-row-{}", ids[1]));
    assert!(window.find(&format!("prompt-info-{}", ids[1])).is_none());
    drop(held);
    window.until(|w| w.titles("prompt-row-").len() == 1);
    window.command("escape");
    let survivor = format!("prompt-row-{}", ids[0]);
    window.until(|w| w.focus == w.find(&survivor) && w.find(&survivor).is_some());
    assert!(!window.label(&survivor).contains("Selected"));
}

#[test]
fn a_filtered_empty_page_returns_to_the_invoker_not_a_retired_row() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let id = add(&state, "Only");
    let mut window = Window::with_context(
        state.state.clone(),
        by_title(),
        desktop(nsh_core::platform::Os::Windows),
    );
    window.key(&format!("prompt-row-{id}"), "Home");
    window.press("filter-favorites");
    window.until(|w| w.find("search-reset").is_some());
    window.press("nav-settings");
    window.command("escape");
    window.until(|w| w.find("search-reset").is_some());
    assert_eq!(window.focus, Some(window.id("nav-settings")));
}

#[test]
fn a_departed_folder_drop_cannot_block_the_settings_keyboard() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let create = |name: &str, parent_id| {
        folder_create(
            CreateFolderInput {
                name: name.into(),
                parent_id,
                ..Default::default()
            },
            &state,
        )
        .unwrap()
        .id
    };
    let parent = create("Archive", None);
    let child = create("Draft", Some(parent.clone()));
    let mut window = Window::with_context(
        state.state.clone(),
        by_title(),
        desktop(nsh_core::platform::Os::Windows),
    );
    let from = format!("filter-folder-{parent}");
    let to = format!("filter-folder-{child}");
    window.until(|w| w.find(&to).is_some());
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    window.drag(&from, &to);
    window.press("nav-settings");
    drop(held);
    window.command("escape");
    window.until(|w| w.find(&to).is_some());
    assert!(window.find("organize-dialog").is_none());
    assert_eq!(window.label(&to), "Archive / Draft · 0");
}

fn tab_to_row(window: &mut Window, id: &str) {
    let row = window.id(&format!("prompt-row-{id}"));
    window
        .core
        .set_states(row, nsh_core::tailwind::state::FOCUSED);
    window
        .core
        .component_event(row, EventKind::Focus, &EventPayload::None);
    window.render();
}

#[test]
fn tabbed_row_wins_over_selection_on_return_and_on_a_late_reorder() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let (mut window, ids, _) = filtered(state.state.clone());
    let selected = format!("prompt-row-{}", ids[15]);
    tab_to_row(&mut window, &ids[16]);
    window.press("nav-settings");
    prompt_delete(ids[14].clone(), &state).unwrap();
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    window.command("escape");
    assert_eq!(
        window.focus,
        Some(window.id(&format!("prompt-row-{}", ids[16])))
    );
    tab_to_row(&mut window, &ids[17]);
    let old_list = window.id("prompt-list");
    drop(held);
    window.until(|w| w.id("prompt-list") != old_list);
    assert_eq!(
        window.focus,
        Some(window.id(&format!("prompt-row-{}", ids[17])))
    );
    assert!(window.label(&selected).contains("Selected"));
}

#[test]
fn late_refresh_after_scrolling_follows_only_a_new_keyboard_target() {
    for tab in [None, Some(17usize), Some(16), Some(15)] {
        let root = tempfile::tempdir().unwrap();
        let state = startup::open(root.path()).unwrap();
        let (mut window, ids, offset) = filtered(state.state.clone());
        let selected = format!("prompt-row-{}", ids[15]);
        window.press("nav-settings");
        prompt_delete(ids[16].clone(), &state).unwrap();
        let pool = state.pool.lock().unwrap().clone().unwrap();
        let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
        window.command("escape");
        assert_eq!(window.focus, Some(window.id(&selected)));
        tab_to_row(&mut window, &ids[15]);
        let current = offset * 0.8;
        window.scroll_to("prompt-list", current);
        if let Some(index) = tab {
            window.core.set_states(window.id(&selected), 0);
            if index == 15 {
                // Tab away, then Shift+Tab back to the same identity after scrolling.
                tab_to_row(&mut window, &ids[14]);
                let other = window.id(&format!("prompt-row-{}", ids[14]));
                window.core.set_states(other, 0);
            }
            tab_to_row(&mut window, &ids[index]);
        }
        // Record only focus requests issued by the new projection.
        window.focus = None;
        let old_list = window.id("prompt-list");
        drop(held);
        window.until(|w| w.id("prompt-list") != old_list);
        assert_eq!(
            window.focus,
            tab.map(|i| window.id(&format!("prompt-row-{}", ids[if i == 16 { 17 } else { i }])))
        );
        assert!((window.scroll[&window.id("prompt-list")] - current).abs() < 1.);
        assert!(window.label(&selected).contains("Selected"));
    }
}

#[test]
fn late_refresh_leaves_a_newer_toolbar_or_commands_focus_alone() {
    use nsh_core::tailwind::state::FOCUSED;

    for target in ["sort-title", "commands-input"] {
        let root = tempfile::tempdir().unwrap();
        let state = startup::open(root.path()).unwrap();
        let ids = seed(&state, 3);
        let mut window = Window::with_context(
            state.state.clone(),
            by_title(),
            desktop(nsh_core::platform::Os::Windows),
        );
        window.key(&format!("prompt-row-{}", ids[0]), "Home");
        window.press("nav-settings");
        prompt_delete(ids[1].clone(), &state).unwrap();
        let pool = state.pool.lock().unwrap().clone().unwrap();
        let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
        window.command("escape");
        tab_to_row(&mut window, &ids[2]);
        if target == "commands-input" {
            window.command("mod+k");
        }
        let control = window.id(target);
        if target == "sort-title" {
            window
                .core
                .set_states(window.id(&format!("prompt-row-{}", ids[2])), 0);
        }
        window.core.set_states(control, FOCUSED);
        window.render();
        window.focus = None;
        drop(held);
        let rows = if target == "commands-input" {
            "commands-prompt-"
        } else {
            "prompt-row-"
        };
        window.until(|w| w.titles(rows).len() == 2);
        assert_eq!(window.id(target), control);
        assert_eq!(window.focus, None);
    }
}

#[test]
fn late_refresh_from_search_returns_a_newly_focused_last_row_to_a_live_control() {
    for filtered in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let state = startup::open(root.path()).unwrap();
        let id = add(&state, "Only");
        let mut window = Window::with_context(
            state.state.clone(),
            SearchQuery {
                keyword: filtered.then(|| "Only".into()),
                ..by_title()
            },
            desktop(nsh_core::platform::Os::Windows),
        );
        window.command("mod+f");
        window.core.set_states(
            window.id("search-input"),
            nsh_core::tailwind::state::FOCUSED,
        );
        window.render();
        window.press("nav-settings");
        prompt_delete(id.clone(), &state).unwrap();
        let pool = state.pool.lock().unwrap().clone().unwrap();
        let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
        window.command("escape");
        let search = window.id("search-input");
        assert_eq!(window.focus, Some(search));
        window
            .core
            .set_states(search, nsh_core::tailwind::state::FOCUSED);
        window.render();
        window.core.set_states(search, 0);
        tab_to_row(&mut window, &id);
        window.focus = None;
        drop(held);
        window.until(|w| w.find("prompt-list").is_none());
        let target = if filtered {
            "search-input"
        } else {
            "prompt-new"
        };
        assert_eq!(window.focus, Some(window.id(target)));
    }
}

#[test]
fn back_preserves_a_scrolled_past_selection_and_an_explicit_batch() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let (mut window, ids, offset) = filtered(state.state.clone());
    window.press("batch-toggle");
    for id in &ids[15..17] {
        window.invoke(&format!("prompt-row-{id}"));
    }
    let top = offset / 6.;
    window.scroll_to("prompt-list", top);
    window.press("nav-dashboard");
    window.press("nav-library");
    let list = window.id("prompt-list");
    assert!((window.scroll[&list] - top).abs() < 1.);
    assert_eq!(window.label("batch-count"), "Selected: 2 · Off page: 0");
    window.scroll_to("prompt-list", offset);
    for id in &ids[15..17] {
        assert!(
            window
                .label(&format!("prompt-row-{id}"))
                .contains("Selected")
        );
    }
}

#[test]
fn commands_supersede_the_away_page_and_cancel_returns_only_to_the_launcher() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let (mut window, ids, _) = filtered(state.state.clone());
    let selected = format!("prompt-row-{}", ids[15]);
    window.press("nav-commands");
    window.until(|w| !w.titles("commands-prompt-").is_empty());
    let suggestion = window.titles("commands-prompt-")[0].to_owned();
    window.press(&format!("commands-prompt-{suggestion}"));
    window.until(|w| w.find("editor-title").is_some());
    window.command("escape");
    assert_eq!(window.focus, Some(window.id("commands-input")));
    window.press("nav-back");
    window.until(|w| w.find(&selected).is_some_and(|id| w.focus == Some(id)));
    let pool = state.pool.lock().unwrap().clone().unwrap();
    for (route, command) in [
        ("nav-dashboard", "commands-view"),
        ("nav-settings", "commands-favorites"),
    ] {
        window.press(route);
        window.command("mod+k");
        let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
        window.press(command);
        drop(held);
        window.until(|w| w.settled() && w.find("prompt-grid").is_some());
        assert!(window.find("prompt-list").is_none());
        if command == "commands-view" {
            assert!(window.find("remove-tag-alpha").is_some());
            assert!(
                window
                    .label(&format!("prompt-card-{}", ids[15]))
                    .contains("Selected")
            );
        } else {
            assert!(
                window.nodes[&window.id("filter-favorites")]
                    .accessibility
                    .state
                    .selected
            );
            assert!(window.find("remove-tag-alpha").is_none());
            assert!(window.find("search-clear").is_none());
            assert_eq!(window.focus, Some(window.id("search-input")));
        }
    }
}

#[test]
fn unlocking_before_return_does_not_revive_the_selected_identity() {
    use prompthub_core::commands::security::security_unlock;
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    security_set_master_password("synthetic".into(), &state).unwrap();
    let (mut window, ids, offset) = filtered(state.state.clone());
    window.press("nav-settings");
    security_lock(&state).unwrap();
    security_unlock("synthetic".into(), &state).unwrap();
    window.command("escape");
    window.until(|w| w.find("prompt-list").is_some());
    let selected = format!("prompt-row-{}", ids[15]);
    window.scroll_to("prompt-list", offset);
    assert!(!window.label(&selected).contains("Selected"));
    assert_ne!(window.focus, Some(window.id(&selected)));
}

#[test]
fn removing_the_last_filtered_favorite_moves_the_keyboard_to_search() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let id = seed(&state, 1).pop().unwrap();
    let mut window = Window::with_context(
        state.state.clone(),
        SearchQuery {
            is_favorite: Some(true),
            ..by_title()
        },
        desktop(nsh_core::platform::Os::Windows),
    );
    let row = format!("prompt-row-{id}");
    window.key(&row, "Home");
    window.key(&row, "f");
    window.until(|w| w.find("prompt-list").is_none() && w.find("search-reset").is_some());
    assert_eq!(window.focus, Some(window.id("search-input")));
}

#[test]
fn localized_navigation_stays_named_and_reachable_on_solid_light_and_dark_surfaces() {
    use prompthub_core::commands::settings::settings_update;
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    for (i, tag) in locale::LANGUAGES.into_iter().enumerate() {
        let theme = if i % 2 == 0 { "light" } else { "dark" };
        settings_update(&serde_json::json!({ "theme": theme }), &state).unwrap();
        let copy = LibraryText::for_tag(tag);
        let (send, reading) = tokio::sync::watch::channel(Reading::default());
        let mut window = Window::with_context(
            state.state.clone(),
            by_title(),
            desktop(nsh_core::platform::Os::Windows)
                .with(tag)
                .with(reading),
        );
        for width in [800., 760., 720., 761.] {
            window.core.set_viewport(size(px(width), px(600.)));
            send.send(Reading {
                percent: if width == 720. { 200 } else { 100 },
                contrast: width == 761.,
            })
            .unwrap();
            window.render();
            assert_eq!(window.label("nav-library"), copy.library);
            assert_eq!(window.label("nav-dashboard"), copy.dashboard);
            assert_eq!(window.label("nav-settings"), copy.settings_label);
            for id in [
                "nav-dashboard",
                "nav-settings",
                "nav-commands",
                "search-input",
            ] {
                let b = window.core.measure(window.id(id)).unwrap();
                assert!(b.frame.size.width.0 > 0., "{tag} at {width}: {id}");
                assert!(b.page.x.0 + b.frame.size.width.0 <= width);
                assert!(b.page.y.0 + b.frame.size.height.0 <= 600.);
            }
        }
    }
}
