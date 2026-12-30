use super::*;
use prompthub_core::commands::{folder::folder_create, prompt::prompt_trash_at};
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
    assert!(!window.nodes[&library].accessibility.state.selected);
    assert!(
        window.nodes[&window.id("nav-context")]
            .accessibility
            .state
            .selected
    );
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
    window.ctrl_press("filter-tag-beta");
    assert!(window.find("nav-context-close").is_some());
    assert_eq!(window.focus, Some(window.id("filter-tag-beta")));
    window.command("escape");
    assert_eq!(window.focus, Some(window.id("nav-context")));
    window.core.set_viewport(size(px(761.), px(600.)));
    window.render();
    assert!(window.find("remove-tag-alpha").is_some());
    assert!(window.find("remove-tag-beta").is_some());
}

#[test]
fn rail_filters_select_combine_mark_active_place_and_preserve_compact_panel() {
    use nsh_core::keymap::Keystroke;
    use prompthub_core::{commands::prompt::prompt_create, services::prompt::PromptCreate};

    let send_key = |w: &mut Window, name: &str, spec: &str, repeat: bool, composing: bool| {
        let stroke = Keystroke::parse_with(spec, cfg!(target_os = "macos")).unwrap();
        let id = w.id(name);
        let captured = w.nodes[&id].key_capture.captures_key(Some(&stroke));
        let mut key = KeyEvent::default();
        key.key = match stroke.key {
            nsh_core::keymap::Key::Enter => "Enter".into(),
            nsh_core::keymap::Key::Char(c) => c.to_string().into(),
            _ => unreachable!(),
        };
        key.default_prevented = captured;
        key.repeat = repeat;
        key.is_composing = composing;
        key.modifiers = stroke.modifiers;
        w.core
            .component_event(id, EventKind::KeyDown, &EventPayload::Key(key));
        w.render();
    };

    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let studio = folder_create(
        CreateFolderInput {
            name: "Studio".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let archive = folder_create(
        CreateFolderInput {
            name: "Archive".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let add = |title: &str, fav: bool, folder: Option<&str>, tags: &[&str]| {
        prompt_create(
            PromptCreate {
                title: title.into(),
                user_prompt: "fixture".into(),
                is_favorite: Some(fav),
                folder_id: folder.map(str::to_owned),
                tags: Some(tags.iter().map(|t| (*t).to_owned()).collect()),
                ..Default::default()
            },
            &state,
        )
        .unwrap()
        .id
    };
    let p1 = add("Keep 1", true, Some(&studio.id), &["alpha", "beta"]);
    let p2 = add("Keep 2", true, Some(&studio.id), &["alpha"]);
    let _p3 = add("Keep 3", false, Some(&studio.id), &["beta"]);
    let p4 = add("Keep 4", true, Some(&archive.id), &["beta", "solo"]);
    let _p5 = add("Other 5", false, Some(&archive.id), &["alpha"]);
    let _p6 = add("Keep 6", false, None, &["solo"]);

    let clock = Clock::manual(std::time::SystemTime::now());
    let _clock = clock.enter();
    let mut w = Window::with_context(
        state.state.clone(),
        SearchQuery {
            limit: Some(2),
            ..by_title()
        },
        desktop(nsh_core::platform::Os::Windows),
    );
    w.core.set_viewport(size(px(800.), px(600.)));
    w.render();

    let studio_id = format!("filter-folder-{}", studio.id);
    let archive_id = format!("filter-folder-{}", archive.id);
    let selected = |w: &Window, name: &str| w.nodes[&w.id(name)].accessibility.state.selected;
    let total = |w: &Window| w.text[&w.id("scope-total")].clone();

    assert!(w.find("filter-recent").is_none());
    assert!(selected(&w, "nav-library"));
    assert_eq!(total(&w), "· 6");

    // Advertise the combine shortcut in tooltip/hint without binding Ctrl+Space.
    let mod_enter = Keystroke::parse_with("mod+enter", cfg!(target_os = "macos")).unwrap();
    let ctrl_space = Keystroke::parse_with("ctrl+space", cfg!(target_os = "macos")).unwrap();
    let en_words = Words::for_tag("en");
    let expected_key = mod_enter.label(nsh_core::platform::Os::Windows, false);
    for name in ["filter-favorites", studio_id.as_str(), "filter-tag-alpha"] {
        let target = w.id(name);
        let props = &w.nodes[&target];
        let hint = props.accessibility.hint.as_deref().unwrap();
        assert!(hint.contains(&expected_key), "{name}: {hint}");
        assert!(props.key_capture.captures_key(Some(&mod_enter)), "{name}");
        assert!(!props.key_capture.captures_key(Some(&ctrl_space)), "{name}");
        w.core
            .set_input_modality(nsh_core::platform::InputModality::Keyboard);
        w.core
            .set_states(target, nsh_core::tailwind::state::FOCUSED);
        w.render();
        assert!(
            w.text.values().any(|s| s.contains(&expected_key)),
            "{name} tooltip missing {expected_key}"
        );
        w.core.set_states(target, 0);
        w.render();
    }
    assert!(en_words.combine_hint.contains("{{mod}}"));
    for tag in ["zh", "zh-TW"] {
        let localized = Words::for_tag(tag);
        assert!(!localized.combine_hint.contains("Prompt"), "{tag}");
        assert!(localized.local.contains(if tag == "zh" {
            "提示词"
        } else {
            "提示詞"
        }));
    }

    // Single filter matches its row count; clicking it again clears back to the library total.
    for (name, expected_total) in [
        ("filter-favorites", "· 3"),
        (studio_id.as_str(), "· 3"),
        ("filter-tag-alpha", "· 3"),
    ] {
        w.press(name);
        w.until(|w| w.settled() && w.find("scope-total").is_some());
        assert!(!selected(&w, "nav-library"), "{name}");
        assert!(selected(&w, name), "{name}");
        assert_eq!(total(&w), expected_total, "{name}");
        assert_eq!(w.label("filter-favorites"), "Favorites · 3");
        assert_eq!(w.label(&studio_id), "Studio · 3");
        assert_eq!(w.label(&archive_id), "Archive · 2");
        assert_eq!(w.label("filter-tag-alpha"), "alpha · 3");
        assert_eq!(w.label("filter-tag-beta"), "beta · 3");
        assert_eq!(w.label("filter-tag-solo"), "solo · 2");
        assert_eq!(w.focus, Some(w.id(name)));
    }
    w.press("filter-tag-alpha");
    w.until(|w| w.settled() && w.find("scope-total").is_some());
    assert!(selected(&w, "nav-library"));
    assert!(!selected(&w, "filter-tag-alpha"));
    assert_eq!(total(&w), "· 6");

    // Combine with Ctrl-click: keeps keyword & sort, resets page, replaces folder.
    w.type_text("search-input", "Keep", 1);
    w.dispatch_search(&clock);
    w.until(|w| w.settled() && w.find("scope-total").is_some());
    w.press("sort-updated");
    w.until(|w| w.settled());
    w.press("page-next");
    w.until(|w| w.settled());
    w.press("filter-tag-alpha");
    w.until(|w| w.settled() && w.find("scope-total").is_some());
    assert_eq!(w.label("scope-keyword"), "\"Keep\"");
    assert!(w.find("search-clear").is_some());
    assert!(selected(&w, "sort-updated"));
    assert!(w.find("page-previous").is_none());
    assert_eq!(total(&w), "· 2");
    w.ctrl_press("filter-tag-beta");
    w.until(|w| w.settled() && w.find("scope-total").is_some());
    assert!(selected(&w, "sort-updated"));
    assert_eq!(total(&w), "· 1");
    assert_eq!(w.titles("prompt-row-"), [p1.as_str()]);
    assert!(selected(&w, "filter-tag-alpha") && selected(&w, "filter-tag-beta"));
    assert_eq!(w.focus, Some(w.id("filter-tag-beta")));
    w.ctrl_press(&studio_id);
    w.until(|w| w.settled() && w.find("scope-total").is_some());
    assert!(selected(&w, &studio_id) && !selected(&w, &archive_id));
    w.ctrl_press(&archive_id);
    w.until(|w| w.settled() && w.find("scope-total").is_some());
    assert!(!selected(&w, &studio_id) && selected(&w, &archive_id));
    assert_eq!(total(&w), "· 0");

    // Clicking one of several active filters keeps only that one; Prompt library clears all three.
    w.press("filter-tag-beta");
    w.until(|w| w.settled() && w.find("scope-total").is_some());
    assert!(
        selected(&w, "filter-tag-beta")
            && !selected(&w, &archive_id)
            && !selected(&w, "filter-favorites")
    );
    assert!(selected(&w, "sort-updated"));
    assert_eq!(total(&w), "· 3");
    w.ctrl_press("filter-favorites");
    w.ctrl_press(&studio_id);
    w.until(|w| w.settled() && w.find("scope-total").is_some());
    assert_eq!(total(&w), "· 1");
    w.press("nav-library");
    w.until(|w| w.settled() && w.find("scope-total").is_some());
    assert!(selected(&w, "nav-library"));
    assert!(selected(&w, "sort-updated"));
    assert_eq!(w.label("scope-keyword"), "\"Keep\"");
    assert!(w.find("search-clear").is_some());
    assert_eq!(total(&w), "· 5");
    assert!(w.text[&w.id("search-results")].starts_with("1 to 2 of 5"));

    // With no rail filter active, clicking Prompt library is a no-op (no read, remount or notice).
    w.press("batch-toggle");
    let first_row = format!("prompt-row-{}", w.titles("prompt-row-")[0]);
    w.invoke(&first_row);
    assert_eq!(w.label("batch-count"), "Selected: 1 · Off page: 0");
    let list_id = w.id("prompt-list");
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    w.press("nav-library");
    assert!(!w.nodes[&w.id("search-refresh")].accessibility.state.busy);
    assert_eq!(w.id("prompt-list"), list_id);
    assert_eq!(w.label("batch-count"), "Selected: 1 · Off page: 0");
    assert!(w.find("batch-notice").is_none());
    drop(held);
    w.press("batch-toggle");

    // Keyboard: Enter/Space act as click; mod+enter combines; repeats and IME composition ignored.
    w.press("search-clear");
    w.until(|w| w.settled() && w.find("scope-total").is_some());
    send_key(&mut w, "filter-tag-alpha", "enter", false, false);
    w.until(|w| w.settled() && w.find("scope-total").is_some());
    assert!(selected(&w, "filter-tag-alpha") && total(&w) == "· 3");
    send_key(&mut w, "filter-tag-beta", "mod+enter", true, false);
    send_key(&mut w, "filter-tag-beta", "mod+enter", false, true);
    assert!(!selected(&w, "filter-tag-beta"));
    send_key(&mut w, "filter-tag-beta", "mod+enter", false, false);
    w.until(|w| w.settled() && w.find("scope-total").is_some());
    assert!(selected(&w, "filter-tag-alpha") && selected(&w, "filter-tag-beta"));
    assert_eq!(total(&w), "· 1");
    send_key(&mut w, "filter-tag-beta", "space", true, false);
    send_key(&mut w, "filter-tag-beta", "space", false, true);
    assert!(selected(&w, "filter-tag-alpha") && selected(&w, "filter-tag-beta"));
    send_key(&mut w, "filter-tag-beta", "space", false, false);
    w.until(|w| w.settled() && w.find("scope-total").is_some());
    assert!(!selected(&w, "filter-tag-alpha") && selected(&w, "filter-tag-beta"));
    assert_eq!(total(&w), "· 3");
    // Known Favorites + Studio + alpha overlap = 2 (p1, p2).
    w.press("filter-favorites");
    w.ctrl_press(&studio_id);
    w.ctrl_press("filter-tag-alpha");
    w.until(|w| w.settled() && w.find("scope-total").is_some());
    assert_eq!(total(&w), "· 2");
    let mut rows = w.titles("prompt-row-");
    rows.sort_unstable();
    let mut expected = [p1.as_str(), p2.as_str()];
    expected.sort_unstable();
    assert_eq!(rows, expected);
    // Known Favorites + Archive overlap = 1 (p4); solo + alpha = 0.
    w.press("filter-favorites");
    w.ctrl_press(&archive_id);
    w.until(|w| w.settled() && w.find("scope-total").is_some());
    assert_eq!(total(&w), "· 1");
    assert_eq!(w.titles("prompt-row-"), [p4.as_str()]);

    // Compact rail marks nav-context only for folder/tag; Ctrl-click/mod+enter keep panel open.
    w.press("filter-favorites");
    w.until(|w| w.settled() && w.find("scope-total").is_some());
    w.core.set_viewport(size(px(720.), px(600.)));
    w.render();
    assert!(w.find("filter-recent").is_none());
    assert!(selected(&w, "filter-favorites"));
    assert!(!selected(&w, "nav-context"));
    assert!(!selected(&w, "nav-library"));
    w.press("nav-context");
    let scroller = w.id("nav-context-list");
    let scroll_before = w.scroll.get(&scroller).copied().unwrap_or(0.);
    w.ctrl_press("filter-tag-alpha");
    assert!(w.find("nav-context-close").is_some());
    assert_eq!(w.focus, Some(w.id("filter-tag-alpha")));
    assert_eq!(
        w.scroll.get(&scroller).copied().unwrap_or(0.),
        scroll_before
    );
    send_key(&mut w, "filter-tag-solo", "mod+enter", false, false);
    assert!(w.find("nav-context-close").is_some());
    assert_eq!(w.focus, Some(w.id("filter-tag-solo")));
    assert_eq!(
        w.scroll.get(&scroller).copied().unwrap_or(0.),
        scroll_before
    );
    w.until(|w| w.settled() && w.find("scope-total").is_some());
    assert!(selected(&w, "nav-context"));
    assert_eq!(total(&w), "· 0");
    // Plain click in the compact dialog replaces filters, closes the dialog and returns focus.
    w.press("filter-tag-solo");
    assert!(w.find("nav-context-close").is_none());
    assert_eq!(w.focus, Some(w.id("nav-context")));
    w.until(|w| w.settled() && w.find("scope-total").is_some());
    assert_eq!(total(&w), "· 2");
    assert!(selected(&w, "nav-context") && !selected(&w, "filter-favorites"));
    // Close button returns focus to the opener.
    w.press("nav-context");
    w.press("nav-context-close");
    assert!(w.find("nav-context-close").is_none());
    assert_eq!(w.focus, Some(w.id("nav-context")));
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
    prompt_trash_at(
        ids[15].clone(),
        state.authorization_snapshot().unwrap(),
        &state,
    )
    .unwrap();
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
    prompt_trash_at(
        ids[15].clone(),
        state.authorization_snapshot().unwrap(),
        &state,
    )
    .unwrap();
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
    prompt_trash_at(
        ids[0].clone(),
        state.authorization_snapshot().unwrap(),
        &state,
    )
    .unwrap();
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
    prompt_trash_at(
        ids[1].clone(),
        state.authorization_snapshot().unwrap(),
        &state,
    )
    .unwrap();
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
    prompt_trash_at(
        ids[14].clone(),
        state.authorization_snapshot().unwrap(),
        &state,
    )
    .unwrap();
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
        prompt_trash_at(
            ids[16].clone(),
            state.authorization_snapshot().unwrap(),
            &state,
        )
        .unwrap();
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
        prompt_trash_at(
            ids[1].clone(),
            state.authorization_snapshot().unwrap(),
            &state,
        )
        .unwrap();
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
        prompt_trash_at(id.clone(), state.authorization_snapshot().unwrap(), &state).unwrap();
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

#[test]
fn rail_aligns_columns_indents_folders_and_moves_create_to_folders_header() {
    use nsh_core::{FontVariant, TouchPhase};
    use prompthub_core::{commands::prompt::prompt_create, services::prompt::PromptCreate};

    let bounds = |w: &Window, id: NodeId| {
        let m = w.core.measure(id).unwrap();
        Bounds::new(m.page, m.frame.size)
    };
    let text_bounds_in = |w: &Window, parent: NodeId, needle: &str| {
        let outer = bounds(w, parent);
        w.text
            .iter()
            .filter_map(|(&id, value)| {
                if value != needle {
                    return None;
                }
                let m = w.core.measure(id)?;
                let b = Bounds::new(m.page, m.frame.size);
                b.is_contained_within(&outer).then_some((id, b))
            })
            .next()
            .unwrap_or_else(|| panic!("missing text {needle:?} inside {parent:?}"))
    };
    let icon_bounds = |w: &Window, parent: &str| {
        let outer = bounds(w, w.id(parent));
        w.nodes
            .iter()
            .filter_map(|(&id, props)| {
                if props.accessibility.role != AccessibilityRole::Image {
                    return None;
                }
                let m = w.core.measure(id)?;
                let b = Bounds::new(m.page, m.frame.size);
                (b.is_contained_within(&outer) && b.size.width > px(0.)).then_some(b)
            })
            .next()
            .unwrap_or_else(|| panic!("missing icon inside {parent}"))
    };

    // Empty library: Folders section shows only its caption and the plus button.
    let empty_root = tempfile::tempdir().unwrap();
    let empty_state = startup::open(empty_root.path()).unwrap();
    let mut empty = Window::with_context(
        empty_state.state.clone(),
        by_title(),
        desktop(nsh_core::platform::Os::Windows),
    );
    assert!(empty.titles("filter-folder-").is_empty());
    let create = bounds(&empty, empty.id("folder-create"));
    assert_eq!(create.size, size(px(36.), px(36.)));
    assert_eq!(empty.label("folder-create"), "New folder");
    assert!(create.is_contained_within(&bounds(&empty, empty.id("folders-header"))));
    assert_eq!(
        text_bounds_in(&empty, empty.id("folders-header"), "Folders")
            .1
            .left(),
        px(20.)
    );
    assert_eq!(icon_bounds(&empty, "folder-create").right(), px(212.));
    empty
        .core
        .set_input_modality(nsh_core::platform::InputModality::Keyboard);
    empty.core.set_states(
        empty.id("folder-create"),
        nsh_core::tailwind::state::FOCUSED,
    );
    empty.render();
    assert!(empty.text.values().any(|s| s == "New folder"));

    // Populated library with nesting depth 0..=5 and long mixed-script names.
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let long_suffix = " · 長い研究用フォルダ and mixed script name for truncation";
    let mut folders = Vec::new();
    let mut parent = None;
    for depth in 0..=5 {
        let name = format!("Depth{depth}{long_suffix}");
        let folder = folder_create(
            CreateFolderInput {
                name: name.clone(),
                parent_id: parent.clone(),
                ..Default::default()
            },
            &state,
        )
        .unwrap();
        parent = Some(folder.id.clone());
        folders.push((depth, folder.id, name));
    }
    let long_tag = "very-long-mixed-tag-長いタグ名-overflow";
    prompt_create(
        PromptCreate {
            title: "Entry".into(),
            user_prompt: "fixture".into(),
            is_favorite: Some(true),
            folder_id: Some(folders[0].1.clone()),
            tags: Some(vec![long_tag.into(), "beta".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();

    let (send, reading) = tokio::sync::watch::channel(Reading::default());
    let mut w = Window::with_context(
        state.state.clone(),
        by_title(),
        desktop(nsh_core::platform::Os::Windows).with(reading),
    );
    w.core.set_viewport(size(px(1200.), px(900.)));
    w.render();

    // Default 232 rail column alignment.
    let rail = bounds(&w, w.id("workbench-rail"));
    assert_eq!(rail.size.width, px(232.));
    assert_eq!(
        text_bounds_in(&w, w.id("nav-identity"), "PromptHub")
            .1
            .left(),
        px(48.)
    );
    assert_eq!(
        text_bounds_in(&w, w.id("nav-library"), "Prompt library")
            .1
            .left(),
        px(48.)
    );
    assert_eq!(
        text_bounds_in(&w, w.id("nav-dashboard"), "Dashboard")
            .1
            .left(),
        px(48.)
    );
    assert_eq!(
        text_bounds_in(&w, w.id("filter-favorites"), "Favorites")
            .1
            .left(),
        px(48.)
    );
    assert_eq!(
        text_bounds_in(&w, w.id("folders-header"), "Folders")
            .1
            .left(),
        px(20.)
    );
    assert_eq!(
        text_bounds_in(&w, w.id("nav-context-list"), "Tags")
            .1
            .left(),
        px(20.)
    );
    assert_eq!(icon_bounds(&w, "folder-create").right(), px(212.));
    assert_eq!(bounds(&w, w.id("folder-create")).right(), px(220.));
    let (lib_total_id, lib_total) = text_bounds_in(&w, w.id("library-total"), "1");
    assert_eq!(lib_total.right(), px(212.));
    assert!(
        w.text_styles[&lib_total_id]
            .font_variant
            .has(FontVariant::TABULAR_NUMS)
    );
    let (fav_count_id, fav_count) = text_bounds_in(&w, w.id("filter-favorites"), "1");
    assert_eq!(fav_count.right(), px(212.));
    assert!(
        w.text_styles[&fav_count_id]
            .font_variant
            .has(FontVariant::TABULAR_NUMS)
    );

    let drag_rail = |w: &mut Window, to: f32| {
        let divider = w.id("workbench-divider");
        let start = bounds(w, w.id("workbench-rail")).size.width.0;
        w.pointer(divider, TouchPhase::Start, point(px(start), px(100.)));
        w.pointer(divider, TouchPhase::Move, point(px(to), px(100.)));
        w.pointer(divider, TouchPhase::End, point(px(to), px(100.)));
    };

    // Check expanded widths 184, 232, and max (719 at 1200 client), plus 200% high contrast.
    for (width, percent, contrast) in [
        (232., 100, false),
        (184., 100, false),
        (719., 100, false),
        (184., 200, true),
        (232., 200, true),
    ] {
        send.send(Reading { percent, contrast }).unwrap();
        w.core.set_font_scale(percent as f32 / 100.);
        w.render();
        drag_rail(&mut w, width);
        assert_eq!(bounds(&w, w.id("workbench-rail")).size.width, px(width));
        let edge = px(width - 20.);
        assert_eq!(icon_bounds(&w, "folder-create").right(), edge);
        for (depth, id, name) in &folders {
            let filter_id = format!("filter-folder-{id}");
            let count_id = format!("count-folder-{id}");
            let edit_id = format!("folder-edit-{id}");
            let expected_left = px(48. + 8. * (*depth).min(4) as f32);
            let (_, label_b) = text_bounds_in(&w, w.id(&filter_id), name);
            let count_b = bounds(&w, w.id(&count_id));
            let expected_count = if *depth == 0 { "1" } else { "0" };
            let (count_text_id, count_text_b) = text_bounds_in(&w, w.id(&count_id), expected_count);
            assert_eq!(
                label_b.left(),
                expected_left,
                "w={width} {percent}% d={depth}"
            );
            assert_eq!(count_b.right(), edge, "w={width} {percent}% d={depth}");
            assert_eq!(count_text_b.right(), edge, "w={width} {percent}% d={depth}");
            assert!(
                w.text_styles[&count_text_id]
                    .font_variant
                    .has(FontVariant::TABULAR_NUMS)
            );
            assert!(
                label_b.right() + px(8.) <= count_b.left(),
                "w={width} {percent}% d={depth}: label={label_b:?} count={count_b:?}"
            );
            let edit_b = bounds(&w, w.id(&edit_id));
            assert_eq!(edit_b.size, size(px(36.), px(36.)));
            assert_eq!(icon_bounds(&w, &edit_id).right(), edge);
        }
        for (tag, expected_count) in [(long_tag, "1"), ("beta", "1")] {
            let filter_id = format!("filter-tag-{tag}");
            let count_id = format!("count-tag-{tag}");
            let (_, label_b) = text_bounds_in(&w, w.id(&filter_id), tag);
            let count_b = bounds(&w, w.id(&count_id));
            let (count_text_id, count_text_b) = text_bounds_in(&w, w.id(&count_id), expected_count);
            assert_eq!(label_b.left(), px(48.), "w={width} {percent}% tag={tag}");
            assert_eq!(count_b.right(), edge, "w={width} {percent}% tag={tag}");
            assert_eq!(count_text_b.right(), edge, "w={width} {percent}% tag={tag}");
            assert!(
                w.text_styles[&count_text_id]
                    .font_variant
                    .has(FontVariant::TABULAR_NUMS)
            );
            assert!(
                label_b.right() + px(8.) <= count_b.left(),
                "w={width} {percent}% tag={tag}: label={label_b:?} count={count_b:?}"
            );
        }
    }

    // Compact filter panel keeps the same relative columns and truncation.
    send.send(Reading::default()).unwrap();
    w.core.set_font_scale(1.);
    w.core.set_viewport(size(px(720.), px(600.)));
    w.render();
    w.press("nav-context");
    let content_left = bounds(&w, w.id("nav-context-list")).left() + px(4.);
    let right_edge = icon_bounds(&w, "folder-create").right();
    assert_eq!(
        text_bounds_in(&w, w.id("folders-header"), "Folders")
            .1
            .left(),
        content_left + px(8.)
    );
    assert_eq!(
        text_bounds_in(&w, w.id("nav-context-list"), "Tags")
            .1
            .left(),
        content_left + px(8.)
    );
    let (_, d0_label) = text_bounds_in(
        &w,
        w.id(&format!("filter-folder-{}", folders[0].1)),
        &folders[0].2,
    );
    let d0_count = bounds(&w, w.id(&format!("count-folder-{}", folders[0].1)));
    assert_eq!(d0_label.left(), content_left + px(36.));
    assert_eq!(d0_count.right(), right_edge);
    assert!(d0_label.right() + px(8.) <= d0_count.left());
    let (_, tag_label) = text_bounds_in(&w, w.id(&format!("filter-tag-{long_tag}")), long_tag);
    let tag_count = bounds(&w, w.id(&format!("count-tag-{long_tag}")));
    assert_eq!(tag_label.left(), content_left + px(36.));
    assert_eq!(tag_count.right(), right_edge);
    assert!(tag_label.right() + px(8.) <= tag_count.left());
    w.command("escape");
}

#[test]
fn rail_manage_button_swaps_by_paint_only_and_opens_from_context_menu_and_keys() {
    use nsh_core::keymap::{Key, Keystroke, Modifiers};
    use nsh_core::tailwind::state::{FOCUSED, HOVERED};
    use prompthub_core::commands::prompt::{prompt_counts, prompt_create};
    use prompthub_core::services::prompt::PromptCreate;

    let bounds = |w: &Window, id: NodeId| {
        let m = w.core.measure(id).unwrap();
        Bounds::new(m.page, m.frame.size)
    };
    let send_raw_key = |w: &mut Window,
                        name: &str,
                        key_name: &'static str,
                        stroke: Option<Keystroke>,
                        modifiers: Modifiers,
                        repeat: bool,
                        composing: bool| {
        let id = w.id(name);
        let captured = stroke
            .as_ref()
            .is_some_and(|s| w.nodes[&id].key_capture.captures_key(Some(s)));
        let mut event = KeyEvent::default();
        event.key = key_name.into();
        event.default_prevented = captured;
        event.modifiers = modifiers;
        event.repeat = repeat;
        event.is_composing = composing;
        w.core
            .component_event(id, EventKind::KeyDown, &EventPayload::Key(event));
        w.render();
    };
    let context_menu = |w: &mut Window, name: &str| {
        let id = w.id(name);
        assert!(w.core.component_event(
            id,
            EventKind::ContextMenu,
            &EventPayload::ContextMenu(nsh_core::ContextMenuEvent::default()),
        ));
        w.render();
    };

    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let folder = folder_create(
        CreateFolderInput {
            name: "Studio".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let pid = prompt_create(
        PromptCreate {
            title: "Entry".into(),
            user_prompt: "fixture".into(),
            is_favorite: Some(true),
            folder_id: Some(folder.id.clone()),
            tags: Some(vec!["alpha".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;

    let shift_f10 = Keystroke {
        key: Key::F(10),
        modifiers: Modifiers {
            shift: true,
            ..Default::default()
        },
    };
    let ctrl_space = Keystroke::parse_with("ctrl+space", cfg!(target_os = "macos")).unwrap();

    let clock = nsh_core::time::Clock::manual(std::time::SystemTime::now());
    let _clock = clock.enter();
    let (send, reading) = tokio::sync::watch::channel(Reading::default());
    let mut w = Window::with_context(
        state.state.clone(),
        by_title(),
        desktop(nsh_core::platform::Os::Windows).with(reading),
    );
    let folder_filter = format!("filter-folder-{}", folder.id);
    let folder_row = format!("row-folder-{}", folder.id);
    let folder_count = format!("count-folder-{}", folder.id);
    let folder_edit = format!("folder-edit-{}", folder.id);

    // Paint-only swap on hover, row focus, and manage-button focus in normal and high contrast.
    for contrast in [false, true] {
        send.send(Reading {
            percent: 100,
            contrast,
        })
        .unwrap();
        w.render();
        for (row_name, filter_name, count_name, edit_name, expected_label, edit_label) in [
            (
                folder_row.as_str(),
                folder_filter.as_str(),
                folder_count.as_str(),
                folder_edit.as_str(),
                "Studio · 1",
                "Edit folder: Studio",
            ),
            (
                "row-tag-alpha",
                "filter-tag-alpha",
                "count-tag-alpha",
                "tag-edit-alpha",
                "alpha · 1",
                "Edit tag: alpha",
            ),
        ] {
            let row = w.id(row_name);
            let filter = w.id(filter_name);
            let count = w.id(count_name);
            let edit = w.id(edit_name);
            let row_before = bounds(&w, row);
            let filter_before = bounds(&w, filter);
            assert!(w.nodes[&edit].focus_stop(true), "{edit_name}");
            assert!(!w.nodes[&edit].accessibility.hidden, "{edit_name}");
            assert_eq!(w.nodes[&edit].accessibility.role, AccessibilityRole::Button);
            assert_eq!(bounds(&w, edit).size, size(px(36.), px(36.)));
            assert_eq!(w.label(edit_name), edit_label);
            assert_eq!(w.label(filter_name), expected_label);
            assert_eq!(w.styles.get(&count).map_or(1., |s| s.opacity), 1.);
            assert_eq!(w.styles[&edit].opacity, 0.);

            // Hover row.
            w.core.set_states(row, HOVERED);
            w.render();
            assert_eq!(w.styles[&count].opacity, 0.);
            assert_eq!(w.styles[&edit].opacity, 1.);
            assert_eq!(bounds(&w, row), row_before);
            assert_eq!(bounds(&w, filter), filter_before);
            assert_eq!(w.label(filter_name), expected_label);
            w.core.set_states(row, 0);
            w.render();
            assert_eq!(w.styles[&count].opacity, 1.);
            assert_eq!(w.styles[&edit].opacity, 0.);

            // Focus filter row.
            w.core.set_states(filter, FOCUSED);
            w.render();
            assert_eq!(w.styles[&count].opacity, 0.);
            assert_eq!(w.styles[&edit].opacity, 1.);
            assert_eq!(bounds(&w, row), row_before);
            assert_eq!(w.label(filter_name), expected_label);

            // Focus manage button.
            w.core.set_states(filter, 0);
            w.core.set_states(edit, FOCUSED);
            w.render();
            assert_eq!(w.styles[&count].opacity, 0.);
            assert_eq!(w.styles[&edit].opacity, 1.);
            assert_eq!(bounds(&w, row), row_before);
            assert_eq!(w.label(filter_name), expected_label);

            // Return to rest.
            w.core.set_states(edit, 0);
            w.core.run_frame(nsh_core::time::now());
            w.render();
            assert_eq!(w.styles[&count].opacity, 1.);
            assert_eq!(w.styles[&edit].opacity, 0.);
        }
    }

    // Key capture rules: Shift+F10 on folders/tags/manage buttons; never Ctrl+Space; not Favorites.
    for name in [
        folder_filter.as_str(),
        "filter-tag-alpha",
        folder_edit.as_str(),
        "tag-edit-alpha",
    ] {
        let capture = &w.nodes[&w.id(name)].key_capture;
        assert!(capture.captures_key(Some(&shift_f10)), "{name}");
        assert!(!capture.captures_key(Some(&ctrl_space)), "{name}");
    }
    assert!(
        !w.nodes[&w.id("filter-favorites")]
            .key_capture
            .captures_key(Some(&shift_f10))
    );

    // Right-click, Shift+F10, and Menu/ContextMenu/Apps open once without changing the filter.
    for (opener, expected_value) in [
        (folder_filter.as_str(), "Studio"),
        ("filter-tag-alpha", "alpha"),
        (folder_edit.as_str(), "Studio"),
        ("tag-edit-alpha", "alpha"),
    ] {
        for trigger in ["context", "shift+f10", "Menu", "ContextMenu", "Apps"] {
            match trigger {
                "context" => context_menu(&mut w, opener),
                "shift+f10" => send_raw_key(
                    &mut w,
                    opener,
                    "F10",
                    Some(shift_f10),
                    shift_f10.modifiers,
                    false,
                    false,
                ),
                key_name => send_raw_key(
                    &mut w,
                    opener,
                    key_name,
                    None,
                    Modifiers::default(),
                    false,
                    false,
                ),
            }
            assert!(
                w.nodes[&w.id("nav-library")].accessibility.state.selected,
                "{opener} {trigger} changed filter"
            );
            assert_eq!(
                w.text[&w.id("organize-input")],
                expected_value,
                "{opener} {trigger}"
            );
            if trigger == "shift+f10" {
                w.press("organize-cancel");
            } else {
                w.command("escape");
            }
            assert!(w.find("organize-dialog").is_none());
            assert_eq!(w.focus, Some(w.id(opener)), "{opener} {trigger}");
        }
    }

    // Repeats, IME composition, and Ctrl+Shift+F10 are ignored.
    send_raw_key(
        &mut w,
        &folder_filter,
        "F10",
        Some(shift_f10),
        shift_f10.modifiers,
        true,
        false,
    );
    send_raw_key(
        &mut w,
        &folder_filter,
        "F10",
        Some(shift_f10),
        shift_f10.modifiers,
        false,
        true,
    );
    send_raw_key(
        &mut w,
        &folder_filter,
        "F10",
        Some(shift_f10),
        Modifiers {
            shift: true,
            ctrl: true,
            ..Default::default()
        },
        false,
        false,
    );
    send_raw_key(
        &mut w,
        "filter-tag-alpha",
        "Menu",
        None,
        Modifiers::default(),
        true,
        false,
    );
    send_raw_key(
        &mut w,
        "filter-tag-alpha",
        "Menu",
        None,
        Modifiers::default(),
        false,
        true,
    );
    assert!(w.find("organize-dialog").is_none());

    // Guards: open dialog, search IME composition, and pending favorite write block reopening.
    context_menu(&mut w, &folder_edit);
    assert_eq!(w.text[&w.id("organize-input")], "Studio");
    context_menu(&mut w, "filter-tag-alpha");
    send_raw_key(
        &mut w,
        "filter-tag-alpha",
        "F10",
        Some(shift_f10),
        shift_f10.modifiers,
        false,
        false,
    );
    assert_eq!(w.text[&w.id("organize-input")], "Studio");
    w.command("escape");
    w.compose_at("search-input", true);
    context_menu(&mut w, &folder_filter);
    send_raw_key(
        &mut w,
        &folder_filter,
        "Menu",
        None,
        Modifiers::default(),
        false,
        false,
    );
    assert!(w.find("organize-dialog").is_none());
    w.compose_at("search-input", false);
    w.dispatch_search(&clock);
    w.until(|w| w.settled());
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    w.press(&format!("prompt-favorite-{pid}"));
    context_menu(&mut w, &folder_filter);
    send_raw_key(
        &mut w,
        "filter-tag-alpha",
        "Menu",
        None,
        Modifiers::default(),
        false,
        false,
    );
    assert!(w.find("organize-dialog").is_none());
    drop(held);
    w.until(|w| w.label("filter-favorites") == "Favorites · 0");

    // Compact filter panel: cancel returns to opener; save closes panel and focuses search.
    w.core.set_viewport(size(px(720.), px(600.)));
    w.render();
    w.press("nav-context");
    context_menu(&mut w, "filter-tag-alpha");
    assert!(w.find("nav-context-close").is_some());
    w.command("escape");
    assert!(w.find("organize-dialog").is_none());
    assert!(w.find("nav-context-close").is_some());
    assert_eq!(w.focus, Some(w.id("filter-tag-alpha")));
    send_raw_key(
        &mut w,
        "tag-edit-alpha",
        "F10",
        Some(shift_f10),
        shift_f10.modifiers,
        false,
        false,
    );
    w.command("escape");
    assert_eq!(w.focus, Some(w.id("tag-edit-alpha")));
    send_raw_key(
        &mut w,
        "filter-tag-alpha",
        "Menu",
        None,
        Modifiers::default(),
        false,
        false,
    );
    w.enter("renamed");
    w.press("organize-confirm");
    w.until(|w| {
        w.find("organize-dialog").is_none() && w.find("nav-context-close").is_none() && w.settled()
    });
    assert_eq!(w.focus, Some(w.id("search-input")));
    assert!(prompt_counts(&state).unwrap().tags.contains_key("renamed"));

    // Deleting a tag from the compact panel also closes it and focuses search.
    w.press("nav-context");
    context_menu(&mut w, "filter-tag-renamed");
    w.press("organize-delete");
    w.press("organize-confirm");
    w.until(|w| {
        w.find("organize-dialog").is_none() && w.find("nav-context-close").is_none() && w.settled()
    });
    assert_eq!(w.focus, Some(w.id("search-input")));
    assert!(!prompt_counts(&state).unwrap().tags.contains_key("renamed"));
}
