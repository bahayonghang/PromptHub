use super::*;

#[test]
fn opening_and_failed_claim_announce_status_without_actions_and_honor_native_close() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let (send, failure) = tokio::sync::watch::channel(None::<AppError>);
    let mut w = Window::with_context(
        state.state.clone(),
        SearchQuery::default(),
        desktop(nsh_core::platform::Os::Windows).with(failure),
    );
    let status = |w: &Window| {
        assert!(!w.nodes.values().any(|node| {
            node.focus_stop(false) || node.accessibility.role == AccessibilityRole::Button
        }));
        for key in ["mod+f", "mod+k", "mod+n"] {
            assert!(w.binding(key, false).is_none());
        }
        let status = &w.nodes[&w.id("search-results")].accessibility;
        assert_eq!(status.role, AccessibilityRole::Status);
        assert_eq!(w.label("search-results"), w.text[&w.id("search-results")]);
    };
    assert!(w.focus.is_none());
    status(&w);
    assert_eq!(
        w.label("search-results"),
        LibraryText::for_tag("en").loading
    );
    w.request_close();
    assert!(w.find("window-dialog").is_none());
    send.send(Some(AppError::internal("private diagnostic")))
        .unwrap();
    w.until(|w| w.find("window-cancel").is_some());
    assert_eq!(w.focus, Some(w.id("window-cancel")));
    w.press("window-cancel");
    status(&w);
    assert!(
        w.label("search-results")
            .starts_with("Could not open library")
    );
    assert!(!w.label("search-results").contains("private diagnostic"));
    w.request_close();
    w.press("window-exit");
    assert!(w.find("window-cancel").is_none());
    assert_eq!(w.label("window-dialog"), "Finishing pending operations…");
}

#[test]
fn explicit_quit_is_last_in_window_behavior_not_a_change_to_the_close_policy() {
    use prompthub_core::commands::settings::settings_update;

    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    settings_update(&serde_json::json!({"closeAction":"minimize"}), &state).unwrap();
    let mut w = workbench(state.state.clone());
    w.press("nav-settings");
    w.type_text("settings-search", "Quit PromptHub", 1);
    w.press("settings-result-quit");
    let quit = w.id("window-quit");
    assert_eq!(w.focus, Some(quit));
    assert_eq!(w.label("window-quit"), "Quit PromptHub");
    let group = w.core.measure(w.id("settings-startup")).unwrap();
    let close = w.core.measure(w.id("window-close")).unwrap();
    let exit = w.core.measure(quit).unwrap();
    assert!(exit.page.y >= close.page.y + close.frame.size.height);
    assert!(exit.page.y + exit.frame.size.height <= group.page.y + group.frame.size.height);
    assert!(w.find("window-dialog").is_none());
    w.request_close();
    assert!(w.find("window-dialog").is_none());
    w.press("window-quit");
    assert_eq!(w.label("window-dialog"), "Finishing pending operations…");
    assert!(w.find("window-cancel").is_none());
    assert_eq!(
        settings_get(&state).unwrap().close_action.as_deref(),
        Some("minimize")
    );
}

#[test]
fn back_leads_each_title_and_refresh_follows_search_in_every_language() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    add(&state, "Atlas");
    for tag in locale::LANGUAGES {
        let copy = LibraryText::for_tag(tag);
        let mut w = Window::with_context(
            state.state.clone(),
            SearchQuery::default(),
            desktop(nsh_core::platform::Os::Windows).with(tag),
        );
        let before = |w: &Window, a: &str, b: &str| {
            let index = |name| w.order.iter().position(|id| *id == w.id(name)).unwrap();
            assert!(index(a) < index(b), "{tag}: {a}, {b}");
        };
        for (nav, title) in [
            ("nav-dashboard", copy.dashboard),
            ("nav-settings", copy.general),
            ("nav-appearance", copy.appearance),
            ("nav-security", copy.security),
            ("nav-data-backups", copy.data_backups),
            ("nav-commands", copy.commands),
        ] {
            if matches!(nav, "nav-dashboard" | "nav-settings") {
                let refresh = w.id("search-refresh");
                assert_eq!(w.label("search-refresh"), copy.refresh_label);
                assert!(w.nodes[&refresh].focus_stop(true));
                before(&w, "search-input", "search-refresh");
                assert!(w.find("window-quit").is_none());
                assert!(
                    !w.nodes.values().any(|node| {
                        node.accessibility.label.as_deref() == Some(copy.quit_label)
                    })
                );
                for width in [1200., 761., 720.] {
                    w.core.set_viewport(size(px(width), px(600.)));
                    w.render();
                    let field = w.core.measure(w.id("search-input")).unwrap();
                    let button = w.core.measure(refresh).unwrap();
                    assert!(field.frame.size.width >= px(240.));
                    assert_eq!(button.frame.size.width == px(36.), width == 761.);
                    assert_eq!(
                        field.page.x + field.frame.size.width + px(8.),
                        button.page.x
                    );
                    assert!(button.page.x + button.frame.size.width <= px(width - 4.));
                    assert!(button.frame.size.height >= px(36.));
                }
            }
            w.press(nav);
            let back = w.id("nav-back");
            match nav {
                "nav-security" => {
                    w.until(|w| w.find("security-new").is_some());
                    assert_eq!(w.focus, Some(w.id("security-new")));
                }
                "nav-commands" => assert_eq!(w.focus, Some(w.id("commands-input"))),
                _ => assert_eq!(w.focus, Some(back)),
            }
            assert_eq!(w.label("nav-back"), copy.return_library);
            assert!(w.nodes[&back].focus_stop(true));
            assert!(w.find("search-refresh").is_none());
            if nav != "nav-dashboard" {
                before(&w, "nav-back", "settings-search");
            }
            for width in [1200., 761., 720.] {
                w.core.set_viewport(size(px(width), px(600.)));
                w.render();
                let button = w.core.measure(back).unwrap();
                assert_eq!(button.frame.size.width == px(36.), width == 761.);
                let heading = w.id("destination-title");
                assert_eq!(w.text[&heading], title);
                let heading = w.core.measure(heading).unwrap();
                assert_eq!(
                    button.page.x + button.frame.size.width + px(8.),
                    heading.page.x
                );
                assert!(heading.page.x + heading.frame.size.width <= px(width - 4.));
                assert!(button.frame.size.height >= px(36.));
            }
            if matches!(nav, "nav-dashboard" | "nav-commands") {
                w.press("nav-back");
                assert!(w.find("search-input").is_some());
                assert!(w.find("nav-back").is_none());
            }
        }
    }
}

fn with_tray(
    state: Arc<AppState>,
) -> (
    Window,
    tokio::sync::mpsc::UnboundedSender<crate::tray::Event>,
) {
    let (send, events) = tokio::sync::mpsc::unbounded_channel();
    let w = Window::with_context(
        state,
        by_title(),
        desktop(nsh_core::platform::Os::Windows).with(std::sync::Mutex::new(Some(events))),
    );
    (w, send)
}

#[test]
fn losing_a_live_tray_restores_the_hidden_window_with_a_working_exit() {
    use prompthub_core::commands::settings::settings_update;

    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    settings_update(&serde_json::json!({"closeAction":"minimize"}), &state).unwrap();
    let (mut w, tray) = with_tray(state.state.clone());
    w.press("nav-settings");
    assert!(w.binding("mod+f", false).is_some());
    let quit = w.id("window-quit");
    w.press("window-close");
    assert!(w.binding("mod+f", false).is_none());
    tray.send(crate::tray::Event::Unavailable).unwrap();
    w.until(|w| w.binding("mod+f", false).is_some());
    assert!(w.text.values().any(|s| s.starts_with("Tray unavailable.")));
    assert_eq!(w.id("window-quit"), quit);
    w.press("window-quit");
    assert_eq!(w.label("window-dialog"), "Finishing pending operations…");
}

#[test]
fn keeping_a_draft_or_failing_its_save_cancels_tray_exit() {
    use prompthub_core::commands::settings::settings_update;

    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    settings_update(&serde_json::json!({"closeAction":"minimize"}), &state).unwrap();
    let (mut w, tray) = with_tray(state.state.clone());
    w.command("mod+n");
    w.until(|w| w.find("editor-title").is_some());
    let field = w.id("editor-title");
    w.type_text("editor-title", "Keep this draft", 1);
    w.type_text("editor-message-0", "Synthetic", 1);
    let request = |w: &mut Window| {
        tray.send(crate::tray::Event::Exit).unwrap();
        w.until(|w| w.find("editor-confirm").is_some());
        assert!(w.find("window-dialog").is_none());
    };
    request(&mut w);
    w.press("editor-cancel");
    assert_eq!(w.id("editor-title"), field);
    request(&mut w);
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let held: Vec<_> = (1..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    pool.get().unwrap().execute_batch("CREATE TEMP TRIGGER reject_insert BEFORE INSERT ON prompts BEGIN SELECT RAISE(ABORT, 'fixture'); END").unwrap();
    w.press("editor-confirm-save");
    w.until(|w| w.text.values().any(|t| t.contains("Couldn’t save")));
    assert_eq!(w.id("editor-title"), field);
    assert!(w.find("window-dialog").is_none());
    assert_eq!(prompt_counts(&state).unwrap().total, 0);
    pool.get()
        .unwrap()
        .execute_batch("DROP TRIGGER reject_insert")
        .unwrap();
    drop(held);
    // A later successful save must not replay the failed exit.
    w.press("editor-save");
    w.until(|w| w.text.values().any(|t| t == "Saved"));
    let saved = prompt_suggestions("Keep this draft", &state)
        .unwrap()
        .remove(0);
    assert_eq!(
        prompt_get(saved.id, &state).unwrap().user_prompt,
        "Synthetic"
    );
    w.command("escape");
    assert!(w.find("window-dialog").is_none());
    w.press("nav-settings");
    w.press("window-quit");
    assert_eq!(w.label("window-dialog"), "Finishing pending operations…");
}

#[test]
fn back_restores_page_two_and_refresh_keeps_checked_versions_and_off_page_counts() {
    use prompthub_core::{commands::prompt::prompt_update, services::prompt::PromptUpdate};

    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 42);
    add(&state, "Outside scope");
    let row = |i: usize| format!("prompt-row-{}", ids[i]);
    let mut w = Window::with_context(
        state.state.clone(),
        SearchQuery {
            keyword: Some("Atlas".into()),
            tags: Some(vec!["alpha".into()]),
            limit: Some(20),
            ..by_title()
        },
        desktop(nsh_core::platform::Os::Windows),
    );
    w.press("batch-toggle");
    w.invoke(&row(1));
    w.press("page-next");
    w.until(|w| w.find(&row(20)).is_some());
    w.invoke(&row(21));
    let (_, content, _, _) = w.core.scroll_listener(w.id("prompt-list")).unwrap();
    let offset = content.height.0 / 20. * 4.25;
    w.scroll_to("prompt-list", offset);
    w.key(&row(25), "ArrowDown");
    w.press("nav-settings");
    w.press("nav-appearance");
    w.press("nav-back");
    assert_eq!(w.focus, Some(w.id(&row(26))));
    assert!((w.scroll[&w.id("prompt-list")] - offset).abs() < 1.);
    assert_eq!(w.label("batch-count"), "Selected: 2 · Off page: 1");
    prompt_update(
        ids[21].clone(),
        PromptUpdate {
            tags: Some(vec!["alpha".into(), "changed".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    w.press("search-refresh");
    w.until(|w| w.find("filter-tag-changed").is_some() && w.find(&row(20)).is_some());
    assert_eq!(w.text[&w.id("search-input")], "Atlas");
    assert!(w.find("remove-tag-alpha").is_some());
    assert_eq!(w.titles("prompt-row-")[0], ids[20]);
    assert_eq!(
        w.text[&w.id("search-results")],
        "21 to 40 of 42 · Library refreshed"
    );
    assert_eq!(w.label("batch-count"), "Selected: 2 · Off page: 1");
    assert!(w.label(&row(21)).contains("Selected"));
    w.press("batch-delete");
    w.press("organize-confirm");
    w.until(|w| w.text.values().any(|t| t.starts_with("Library changed.")));
    assert_eq!(prompt_counts(&state).unwrap().total, 43);
    assert_eq!(
        prompt_get(ids[21].clone(), &state).unwrap().current_version,
        2
    );
}

#[test]
fn busy_refresh_cannot_override_a_newer_search_and_read_errors_offer_retry() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 2);
    let clock = Clock::manual(std::time::SystemTime::now());
    let _clock = clock.enter();
    let mut w = Window::with_context(
        state.state.clone(),
        by_title(),
        desktop(nsh_core::platform::Os::Windows),
    );
    let input = w.id("search-input");
    let refresh = w.id("search-refresh");
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    w.press("search-refresh");
    let status = &w.nodes[&refresh].accessibility.state;
    assert!(status.busy && status.disabled);
    assert_eq!(w.label("search-results"), "Loading prompts…");
    w.press("search-refresh");
    w.type_text("search-input", "absent", 1);
    w.dispatch_search(&clock);
    drop(held);
    w.until(|w| w.find("search-reset").is_some());
    assert_eq!(w.id("search-input"), input);
    assert!(!w.nodes[&refresh].accessibility.state.busy);
    assert!(w.find("prompt-list").is_none());
    w.press("search-reset");
    w.until(|w| w.find("prompt-list").is_some());
    deny_prompt_reads(&state, || {
        w.press("search-refresh");
        w.until(|w| w.find("search-retry").is_some());
        assert!(
            w.label("search-results")
                .starts_with("Could not load prompts")
        );
        let status = &w.nodes[&refresh].accessibility.state;
        assert!(!status.disabled && !status.busy);
    });
    w.press("search-retry");
    w.until(|w| w.find("prompt-list").is_some());
    assert_eq!(w.focus, Some(input));
    assert!(
        ids.iter()
            .all(|id| w.find(&format!("prompt-row-{id}")).is_some())
    );
}
