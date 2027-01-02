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
    w.until(|w| {
        w.settled() && w.find("filter-tag-changed").is_some() && w.find(&row(20)).is_some()
    });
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
    assert!(status.busy && !status.disabled);
    assert_eq!(w.label("search-results"), "1 to 2 of 2");
    assert!(w.find("prompt-list").is_some());
    clock.advance_to(clock.now() + Duration::from_millis(199));
    w.render();
    let status = &w.nodes[&refresh].accessibility.state;
    assert!(status.busy && !status.disabled);
    assert_eq!(w.label("search-results"), "1 to 2 of 2");
    clock.advance_to(clock.now() + Duration::from_millis(1));
    w.render();
    let status = &w.nodes[&refresh].accessibility.state;
    assert!(status.busy && status.disabled);
    assert_eq!(w.label("search-results"), "Loading prompts…");
    w.press("search-refresh");
    w.type_text("search-input", "absent", 1);
    w.dispatch_search(&clock);
    drop(held);
    w.until(|w| w.settled() && w.find("search-reset").is_some() && w.find("prompt-list").is_none());
    assert_eq!(w.id("search-input"), input);
    let status = &w.nodes[&refresh].accessibility.state;
    assert!(
        !status.busy,
        "refresh still busy after search-reset; results_busy={}, results_text={:?}",
        w.nodes[&w.id("search-results")].accessibility.state.busy,
        w.text.get(&w.id("search-results"))
    );
    assert!(w.find("prompt-list").is_none());
    w.press("search-reset");
    w.until(|w| w.settled() && w.find("prompt-list").is_some());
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
    w.until(|w| w.settled() && w.find("prompt-list").is_some());
    assert_eq!(w.focus, Some(input));
    assert!(
        ids.iter()
            .all(|id| w.find(&format!("prompt-row-{id}")).is_some())
    );
}

#[test]
fn retained_page_keeps_rows_pager_and_toolbar_across_every_commit_and_waits_200ms() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 4);
    let words = LibraryText::for_tag("en");
    let pool = state.pool.lock().unwrap().clone().unwrap();
    for action in [
        "filter-tag-alpha",
        "sort-title",
        "page-next",
        "keyword",
        "search-refresh",
    ] {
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
        let initial_rows: Vec<String> = w
            .titles("prompt-row-")
            .into_iter()
            .map(str::to_owned)
            .collect();
        assert_eq!(initial_rows, [ids[0].as_str(), ids[1].as_str()]);
        let initial_toolbar = w
            .core
            .measure(w.id("library-sort"))
            .unwrap()
            .frame
            .size
            .height;
        let initial_scope = w
            .core
            .measure(w.id("library-scope"))
            .unwrap()
            .frame
            .size
            .height;
        let initial_refresh = w.core.measure(w.id("search-refresh")).unwrap().frame.size;
        let initial_range = words.page_range(1, 2, 4);
        let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();

        let check_pending = |w: &Window, slow: bool| {
            let refresh_id = w.id("search-refresh");
            if !w.nodes[&refresh_id].accessibility.state.busy {
                return;
            }
            assert!(w.find("prompt-list").is_some(), "{action}: lost list");
            assert_eq!(
                w.titles("prompt-row-"),
                initial_rows.iter().map(String::as_str).collect::<Vec<_>>(),
                "{action}: rows changed while pending"
            );
            assert!(
                w.find("page-previous").is_some() && w.find("page-next").is_some(),
                "{action}: lost pager"
            );
            assert_eq!(
                w.core
                    .measure(w.id("library-sort"))
                    .unwrap()
                    .frame
                    .size
                    .height,
                initial_toolbar,
                "{action}: toolbar height changed"
            );
            assert_eq!(
                w.core
                    .measure(w.id("library-scope"))
                    .unwrap()
                    .frame
                    .size
                    .height,
                initial_scope,
                "{action}: scope height changed"
            );
            assert!(
                w.find("scope-total").is_none(),
                "{action}: stale scope-total shown while pending"
            );
            let refresh_state = &w.nodes[&refresh_id].accessibility.state;
            let status_text = &w.text[&w.id("search-results")];
            if slow {
                assert_eq!(
                    status_text, words.loading,
                    "{action}: missing slow loading text"
                );
                assert!(
                    refresh_state.disabled,
                    "{action}: refresh not disabled at 200ms"
                );
            } else {
                assert_eq!(
                    status_text, &initial_range,
                    "{action}: status changed before 200ms"
                );
                assert!(
                    !refresh_state.disabled,
                    "{action}: refresh disabled before 200ms"
                );
                assert_eq!(
                    w.core.measure(refresh_id).unwrap().frame.size,
                    initial_refresh,
                    "{action}: refresh size changed before 200ms"
                );
            }
        };

        if action == "keyword" {
            w.type_text("search-input", "Atlas", 1);
            check_pending(&w, false);
            clock.advance_to(w.core.next_task_timer().unwrap());
            w.render_commits(|w| check_pending(w, false));
            clock.advance_to(clock.now() + Duration::from_millis(159));
            w.render_commits(|w| check_pending(w, false));
            clock.advance_to(clock.now() + Duration::from_millis(1));
            w.render_commits(|w| check_pending(w, true));
        } else {
            w.core
                .component_event(w.id(action), EventKind::Press, &EventPayload::None);
            w.render_commits(|w| check_pending(w, false));
            assert!(w.nodes[&w.id("search-refresh")].accessibility.state.busy);
            clock.advance_to(clock.now() + Duration::from_millis(199));
            w.render_commits(|w| check_pending(w, false));
            clock.advance_to(clock.now() + Duration::from_millis(1));
            w.render_commits(|w| check_pending(w, true));
        }
        drop(held);
        w.until_observing(|w| w.settled(), |w| check_pending(w, true));
        assert!(!w.nodes[&w.id("search-refresh")].accessibility.state.busy);
        assert!(
            !w.nodes[&w.id("search-refresh")]
                .accessibility
                .state
                .disabled
        );
        assert_ne!(w.text[&w.id("search-results")], words.loading);
        // Settling cancels the loading timer so advancing time cannot flip back.
        clock.advance_to(clock.now() + Duration::from_secs(1));
        w.render();
        assert_ne!(w.text[&w.id("search-results")], words.loading);
    }
}

#[test]
fn retained_empty_and_failure_notices_stay_mounted_until_replaced() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let id = add(&state, "Match");
    let words = LibraryText::for_tag("en");
    let clock = Clock::manual(std::time::SystemTime::now());
    let _clock = clock.enter();
    let mut w = workbench(state.state.clone());
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let empty_reset = w.id("search-reset");
    let input = w.id("search-input");
    let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    w.press("search-reset");
    assert_eq!(w.id("search-reset"), empty_reset);
    assert!(w.text[&w.id("search-results")].contains("No prompts found"));
    assert!(w.nodes[&w.id("search-refresh")].accessibility.state.busy);
    assert!(
        !w.nodes[&w.id("search-refresh")]
            .accessibility
            .state
            .disabled
    );
    clock.advance_to(clock.now() + Duration::from_millis(200));
    w.render();
    assert_eq!(w.id("search-reset"), empty_reset);
    assert_eq!(w.text[&w.id("search-results")], words.loading);
    drop(held);
    w.until(|w| w.settled() && w.find(&format!("prompt-row-{id}")).is_some());

    deny_prompt_reads(&state, || {
        w.press("search-refresh");
        w.until(|w| w.find("search-retry").is_some());
    });
    let retry = w.id("search-retry");
    let failure = w.text[&w.id("search-results")].clone();
    let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    w.press("search-retry");
    assert_eq!(w.id("search-retry"), retry);
    assert_eq!(w.id("search-input"), input);
    assert_eq!(w.text[&w.id("search-results")], failure);
    clock.advance_to(clock.now() + Duration::from_millis(200));
    w.render();
    assert_eq!(w.id("search-retry"), retry);
    assert_eq!(w.text[&w.id("search-results")], words.loading);
    drop(held);
    w.until(|w| w.settled() && w.find(&format!("prompt-row-{id}")).is_some());
    assert_eq!(w.id("search-input"), input);
    assert_eq!(w.focus, Some(input));
}

#[test]
fn retained_rows_pager_and_batch_ignore_actions_while_filters_and_scope_clear_stay_active() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 4);
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let mut w = Window::with_context(
        state.state.clone(),
        SearchQuery {
            limit: Some(2),
            ..by_title()
        },
        desktop(nsh_core::platform::Os::Windows),
    );
    let row0 = format!("prompt-row-{}", ids[0]);
    let row1 = format!("prompt-row-{}", ids[1]);
    let star0 = format!("prompt-favorite-{}", ids[0]);
    let copy0 = format!("prompt-copy-{}", ids[0]);
    w.press("batch-toggle");
    w.invoke(&row0);
    assert_eq!(w.label("batch-count"), "Selected: 1 · Off page: 0");

    let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    w.press("sort-title");
    assert!(w.nodes[&w.id("search-refresh")].accessibility.state.busy);

    // Retained rows, pager and batch actions do nothing while pending.
    w.press(&row0);
    w.invoke(&row0);
    w.key(&row0, "Enter");
    w.press(&row1);
    w.invoke(&row1);
    w.press(&star0);
    w.key(&row0, "f");
    w.press(&copy0);
    w.key(&row0, "mod+enter");
    w.press("batch-page");
    w.press("batch-move");
    assert!(w.find("organize-dialog").is_none());
    w.press("batch-add");
    assert!(w.find("organize-dialog").is_none());
    w.press("batch-classify");
    assert!(w.find("organize-dialog").is_none());
    w.press("batch-delete");
    assert!(w.find("organize-dialog").is_none());
    w.press("page-next");
    w.press("search-refresh");
    assert!(w.find("prompt-editor").is_none());
    assert_eq!(w.label("batch-count"), "Selected: 1 · Off page: 0");
    assert_eq!(w.titles("prompt-row-"), [&ids[0], &ids[1]]);

    // A scope change still clears a nonempty batch immediately with its notice.
    w.press("filter-tag-alpha");
    assert_eq!(w.label("batch-count"), "Selected: 0 · Off page: 0");
    assert_eq!(
        w.label("batch-notice"),
        "Search changed. Selection cleared."
    );
    drop(held);
    w.until(|w| w.settled());
    // Still page 1 (offset 0), not page 2 from the ignored page-next press.
    assert_eq!(w.titles("prompt-row-"), [&ids[3], &ids[2]]);
}

#[test]
fn return_keeps_same_query_usable_and_changed_pending_query_inert() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 4);
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let mut w = Window::with_context(
        state.state.clone(),
        SearchQuery {
            limit: Some(2),
            ..by_title()
        },
        desktop(nsh_core::platform::Os::Windows),
    );
    let row0 = format!("prompt-row-{}", ids[0]);

    // Same-query return keeps rows usable while the refresh is held.
    w.press("nav-dashboard");
    let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    w.press("nav-library");
    assert!(!w.nodes[&w.id("search-refresh")].accessibility.state.busy);
    w.invoke(&row0);
    assert!(w.find("editor-notice").is_some());
    drop(held);
    w.until(|w| w.find("editor-body").is_some());
    w.command("escape");
    w.until(|w| w.settled());

    // Changing the query before leaving without settlement returns old rows inert.
    let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    w.press("sort-title");
    assert!(w.nodes[&w.id("search-refresh")].accessibility.state.busy);
    w.press("nav-dashboard");
    w.press("nav-library");
    assert!(w.nodes[&w.id("search-refresh")].accessibility.state.busy);
    assert_eq!(w.titles("prompt-row-"), [&ids[0], &ids[1]]);
    w.invoke(&row0);
    assert!(w.find("editor-notice").is_none() && w.find("prompt-editor").is_none());
    drop(held);
    w.until(|w| w.settled());
    assert_eq!(w.titles("prompt-row-"), [&ids[3], &ids[2]]);
}

#[test]
fn rapid_a_b_c_publishes_only_c_and_late_reads_do_not_end_pending() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 3);
    let pool = state.pool.lock().unwrap().clone().unwrap();
    {
        let db = pool.get().unwrap();
        // Distinct orders: initial updated desc (ids[1,0,2]), created desc (ids[2,1,0]),
        // usage desc (ids[1,2,0]), title asc (ids[0,1,2]).
        db.execute(
            "UPDATE prompts SET created_at = CASE id WHEN ?1 THEN 10 WHEN ?2 THEN 20 ELSE 30 END,
                                usage_count = CASE id WHEN ?1 THEN 1 WHEN ?2 THEN 3 ELSE 2 END,
                                updated_at = CASE id WHEN ?1 THEN 20 WHEN ?2 THEN 30 ELSE 10 END",
            [&ids[0], &ids[1]],
        )
        .unwrap();
    }
    let clock = Clock::manual(std::time::SystemTime::now());
    let _clock = clock.enter();
    let mut w = Window::with_context(
        state.state.clone(),
        SearchQuery::default(),
        desktop(nsh_core::platform::Os::Windows),
    );
    let initial = [&ids[1], &ids[0], &ids[2]];
    assert_eq!(w.titles("prompt-row-"), initial);

    let mut held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    let db = held.pop().unwrap();
    let (entered_a, started_a) = mpsc::channel();
    let (release_a, gate_a) = mpsc::channel();
    let (entered_next, started_next) = mpsc::channel();
    let (release_next, gate_next) = mpsc::channel();
    let mut gate_a = Some(std::sync::Mutex::new(gate_a));
    let mut gate_next = Some(std::sync::Mutex::new(gate_next));
    db.authorizer(Some(move |context: AuthContext<'_>| {
        if matches!(
            context.action,
            AuthAction::Read {
                table_name: "prompts",
                column_name: "description"
            }
        ) {
            if let Some(gate) = gate_a.take() {
                let _ = entered_a.send(());
                let _ = gate
                    .into_inner()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(5));
            } else if let Some(gate) = gate_next.take() {
                let _ = entered_next.send(());
                let _ = gate
                    .into_inner()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(5));
            }
        }
        Authorization::Allow
    }));
    drop(db);

    w.press("sort-created");
    started_a.recv_timeout(Duration::from_secs(5)).unwrap();
    clock.advance_to(clock.now() + Duration::from_millis(120));
    w.press("sort-usage");
    clock.advance_to(clock.now() + Duration::from_millis(120));
    w.press("sort-title");
    release_a.send(()).unwrap();
    started_next.recv_timeout(Duration::from_secs(5)).unwrap();
    w.render();
    let refresh = w.id("search-refresh");
    assert!(w.nodes[&refresh].accessibility.state.busy);
    assert!(!w.nodes[&refresh].accessibility.state.disabled);
    assert_eq!(w.titles("prompt-row-"), initial);
    // C's own 200 ms timer fires 200 ms after C, unaffected by A completing.
    clock.advance_to(clock.now() + Duration::from_millis(199));
    w.render();
    assert!(w.nodes[&refresh].accessibility.state.busy);
    assert!(!w.nodes[&refresh].accessibility.state.disabled);
    assert_eq!(w.text[&w.id("search-results")], "1 to 3 of 3");
    clock.advance_to(clock.now() + Duration::from_millis(1));
    w.render();
    assert!(w.nodes[&refresh].accessibility.state.disabled);
    assert_eq!(w.text[&w.id("search-results")], "Loading prompts…");
    release_next.send(()).unwrap();
    w.until(|w| w.settled());
    assert_eq!(w.titles("prompt-row-"), [&ids[0], &ids[1], &ids[2]]);
    let db = pool.get().unwrap();
    db.authorizer(None::<fn(AuthContext<'_>) -> Authorization>);
    drop(db);
    drop(held);
}

#[test]
fn favorite_finishing_during_title_sort_read_and_debounce_still_publishes_newest_page() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 2);
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let star0 = format!("prompt-favorite-{}", ids[0]);

    // Case 1: Title sort, Favorite finishes while read B is paused inside SQLite.
    {
        let mut w = Window::with_context(
            state.state.clone(),
            by_title(),
            desktop(nsh_core::platform::Os::Windows),
        );
        let mut held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
        let (read_tx, read_started) = mpsc::channel();
        let (read_rel_tx, read_rel_rx) = mpsc::channel();
        let mut read_gate = Some(std::sync::Mutex::new(read_rel_rx));
        let fav_updated = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = fav_updated.clone();

        // Queue Favorite on pool.get() before blocking with_admitted_key so
        // sort-title runs immediately on the UI thread without deadlocking.
        w.press(&star0);
        std::thread::sleep(Duration::from_millis(20));
        w.press("sort-title");
        assert!(w.nodes[&w.id("search-refresh")].accessibility.state.busy);

        let db = held.pop().unwrap();
        db.authorizer(Some(move |context: AuthContext<'_>| {
            if matches!(
                context.action,
                AuthAction::Update {
                    table_name: "prompts",
                    column_name: "is_favorite"
                }
            ) {
                flag.store(true, std::sync::atomic::Ordering::SeqCst);
            } else if context.accessor.is_none()
                && matches!(
                    context.action,
                    AuthAction::Read {
                        table_name: "prompts",
                        column_name: "description"
                    }
                )
                && flag.swap(false, std::sync::atomic::Ordering::SeqCst)
                && let Some(gate) = read_gate.take()
            {
                let _ = read_tx.send(());
                let _ = gate
                    .into_inner()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(5));
            }
            Authorization::Allow
        }));
        drop(db);

        read_started.recv_timeout(Duration::from_secs(5)).unwrap();
        // Favorite completes on the UI thread and revokes read B while B is paused.
        w.until(|w| w.label("filter-favorites") == "Favorites · 1");
        assert!(w.find("prompt-list").is_some());
        assert_eq!(w.titles("prompt-row-"), [&ids[0], &ids[1]]);
        assert!(w.nodes[&w.id("search-refresh")].accessibility.state.busy);
        read_rel_tx.send(()).unwrap();
        w.until(|w| w.settled());
        assert_eq!(w.titles("prompt-row-"), [&ids[1], &ids[0]]);
        assert!(w.label(&star0).ends_with(" · Add to favorites"));
        let db = pool.get().unwrap();
        db.authorizer(None::<fn(AuthContext<'_>) -> Authorization>);
        drop(db);
        drop(held);
    }

    // Case 2: Favorite finishes during keyword debounce without flashing Screen::Loading.
    {
        let clock = Clock::manual(std::time::SystemTime::now());
        let _clock = clock.enter();
        let mut w = Window::with_context(
            state.state.clone(),
            by_title(),
            desktop(nsh_core::platform::Os::Windows),
        );
        let mut held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
        let db = held.pop().unwrap();
        let (fav_tx, fav_started) = mpsc::channel();
        let (fav_rel_tx, fav_rel_rx) = mpsc::channel();
        let mut fav_gate = Some(std::sync::Mutex::new(fav_rel_rx));
        db.authorizer(Some(move |context: AuthContext<'_>| {
            if matches!(
                context.action,
                AuthAction::Update {
                    table_name: "prompts",
                    column_name: "is_favorite"
                }
            ) && let Some(gate) = fav_gate.take()
            {
                let _ = fav_tx.send(());
                let _ = gate
                    .into_inner()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(5));
            }
            Authorization::Allow
        }));
        drop(db);

        w.press(&star0);
        fav_started.recv_timeout(Duration::from_secs(5)).unwrap();
        w.type_text("search-input", "Atlas", 1);
        fav_rel_tx.send(()).unwrap();
        w.until(|w| w.label("filter-favorites") == "Favorites · 2");
        assert!(w.find("prompt-list").is_some());
        assert_eq!(w.titles("prompt-row-"), [&ids[0], &ids[1]]);
        assert!(w.nodes[&w.id("search-refresh")].accessibility.state.busy);
        assert!(
            !w.nodes[&w.id("search-refresh")]
                .accessibility
                .state
                .disabled
        );
        w.dispatch_search(&clock);
        w.until(|w| w.settled());
        assert!(w.label(&star0).ends_with(" · Remove from favorites"));
        let db = pool.get().unwrap();
        db.authorizer(None::<fn(AuthContext<'_>) -> Authorization>);
        drop(db);
        drop(held);
    }
}

#[test]
fn page_change_focuses_first_row_or_search_on_failure_and_respects_user_focus() {
    use nsh_core::tailwind::state::FOCUSED;

    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 4);
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let mut w = Window::with_context(
        state.state.clone(),
        SearchQuery {
            limit: Some(2),
            ..by_title()
        },
        desktop(nsh_core::platform::Os::Windows),
    );
    let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    w.focus = None;
    w.press("page-next");
    assert_eq!(w.focus, None);
    drop(held);
    w.until(|w| w.settled());
    assert_eq!(w.focus, Some(w.id(&format!("prompt-row-{}", ids[2]))));

    // Focus moved to sort-title during the page change wins on success.
    let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    let row2 = w.id(&format!("prompt-row-{}", ids[2]));
    w.press("page-previous");
    let sort = w.id("sort-title");
    w.core.set_states(row2, 0);
    w.core.set_states(sort, FOCUSED);
    w.render();
    w.focus = None;
    drop(held);
    w.until(|w| w.settled());
    assert_eq!(w.titles("prompt-row-"), [&ids[0], &ids[1]]);
    assert_eq!(w.focus, None);

    // Focus moved to sort-title during a failing page change also wins.
    let mut held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    let db = held.pop().unwrap();
    db.authorizer(Some(|ctx: AuthContext<'_>| match ctx.action {
        AuthAction::Read {
            table_name: "prompts",
            ..
        } => Authorization::Deny,
        _ => Authorization::Allow,
    }));
    drop(db);
    w.press("page-next");
    w.core.set_states(sort, FOCUSED);
    w.render();
    w.focus = None;
    w.until(|w| w.find("search-retry").is_some());
    assert_eq!(w.focus, None);
    pool.get()
        .unwrap()
        .authorizer(None::<fn(AuthContext<'_>) -> Authorization>);
    drop(held);
}

#[test]
fn lock_and_immediate_unlock_clears_retained_page_and_blocks_late_completion() {
    use prompthub_core::commands::security::security_unlock;

    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let password = "synthetic still fixture";
    security_set_master_password(password.into(), &state).unwrap();
    let private = prompt_create(
        PromptCreate {
            title: "Public name".into(),
            description: Some("SECRET_DESC_SENTINEL".into()),
            is_private: Some(true),
            user_prompt: "SECRET_BODY_SENTINEL".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let (publish, gate) = tokio::sync::watch::channel(());
    let mut w = Window::with_context(
        state.state.clone(),
        by_title(),
        desktop(nsh_core::platform::Os::Windows)
            .with(WatchAccess)
            .with(gate),
    );
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let old_row = w.id(&format!("prompt-row-{}", private.id));
    security_lock(&state).unwrap();
    security_unlock(password.into(), &state).unwrap();
    let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    publish.send(()).unwrap();
    w.render();
    assert!(!w.nodes.contains_key(&old_row));
    assert!(
        !w.text
            .values()
            .any(|text| text.contains("SECRET_DESC_SENTINEL")
                || text.contains("SECRET_BODY_SENTINEL"))
    );
    assert_eq!(w.text[&w.id("search-results")], "Loading prompts…");
    drop(held);
    w.until(|w| w.settled() && w.find(&format!("prompt-row-{}", private.id)).is_some());
    assert_ne!(w.id(&format!("prompt-row-{}", private.id)), old_row);
}

#[test]
fn rail_context_stays_mounted_across_refresh_until_new_counts_publish() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    seed(&state, 2);
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let mut w = Window::with_context(
        state.state.clone(),
        by_title(),
        desktop(nsh_core::platform::Os::Windows),
    );
    let tag_id = w.id("filter-tag-alpha");
    let total_id = w.id("library-total");
    assert_eq!(w.label("filter-favorites"), "Favorites · 2");
    assert_eq!(w.text[&total_id], "2");
    let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    w.press("search-refresh");
    assert_eq!(w.id("filter-tag-alpha"), tag_id);
    assert_eq!(w.text[&total_id], "2");
    assert_eq!(w.label("filter-favorites"), "Favorites · 2");
    assert!(!w.text.values().any(|s| s == "…"));
    drop(held);
    w.until(|w| w.settled());
    assert_eq!(w.id("filter-tag-alpha"), tag_id);
    assert_eq!(w.label("filter-favorites"), "Favorites · 2");
}
