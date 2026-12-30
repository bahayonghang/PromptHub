use super::*;
use nsh_core::{
    ContextMenuEvent, LiveRegion, PointerType, PressEvent,
    desktop::{WindowMode, WindowPlacement, WindowState},
    keymap::Modifiers,
    time::Clock,
};
use prompthub_core::commands::{
    folder::folder_create,
    prompt::{prompt_counts, prompt_create, prompt_get, prompt_search},
    security::{security_lock, security_set_master_password, security_unlock},
};
use prompthub_core::services::{folder::CreateFolderInput, prompt::PromptCreate};
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};

fn desktop_env(focused: bool) -> nsh_core::element::Environment {
    let bounds = Bounds::new(point(px(0.), px(0.)), size(px(1200.), px(800.)));
    let mut state = WindowState::new(bounds, WindowPlacement::new(WindowMode::Normal, bounds));
    state.focused = focused;
    nsh_core::element::Environment {
        os: nsh_core::platform::Os::Windows,
        idiom: nsh_core::platform::Idiom::Desktop,
        reduce_motion: true,
        screen_reader: true,
        window_state: Some(state),
        ..Default::default()
    }
}

fn workbench_window(state: Arc<AppState>, query: SearchQuery) -> Window {
    workbench_window_with(state, query, EngineContext::default())
}

fn workbench_window_with(state: Arc<AppState>, query: SearchQuery, extra: EngineContext) -> Window {
    let env = desktop_env(true);
    Window::with_context(
        state,
        query,
        extra
            .with(commands::Workbench(env))
            .with(commands::WatchAccess),
    )
}

fn cell_name(name: &str) -> String {
    if let Some(id) = name.strip_prefix("prompt-row-") {
        format!("prompt-cell-{id}")
    } else if let Some(id) = name.strip_prefix("prompt-card-") {
        format!("prompt-cell-{id}")
    } else {
        name.to_owned()
    }
}

fn right_click(w: &mut Window, name: &str, page: Point<Points>) {
    let target = cell_name(name);
    let id = w.id(&target);
    let event = ContextMenuEvent::new(
        point(px(8.), px(8.)),
        page,
        Modifiers::default(),
        Some(PointerType::Mouse),
    );
    assert!(w.core.component_event(
        id,
        EventKind::ContextMenu,
        &EventPayload::ContextMenu(event),
    ));
    w.render();
}

fn send_key(w: &mut Window, name: &str, key: &'static str, modifiers: Modifiers) {
    let id = w.id(name);
    let parsed = match key {
        "ArrowUp" => Some(nsh_core::keymap::Key::Up),
        "ArrowDown" => Some(nsh_core::keymap::Key::Down),
        "Home" => Some(nsh_core::keymap::Key::Home),
        "End" => Some(nsh_core::keymap::Key::End),
        "Enter" => Some(nsh_core::keymap::Key::Enter),
        " " => Some(nsh_core::keymap::Key::Char(' ')),
        "Escape" => Some(nsh_core::keymap::Key::Escape),
        "F10" => Some(nsh_core::keymap::Key::F(10)),
        _ => None,
    };
    let captured = parsed
        .map(|k| nsh_core::keymap::Keystroke { key: k, modifiers })
        .is_some_and(|s| w.nodes[&id].key_capture.captures_key(Some(&s)));
    let mut event = KeyEvent::default();
    event.key = key.into();
    event.modifiers = modifiers;
    event.default_prevented = captured;
    w.core
        .component_event(id, EventKind::KeyDown, &EventPayload::Key(event));
    w.render();
}

fn focus(w: &mut Window, name: &str) {
    let target = w.id(name);
    if let Some(previous) = w.focus.replace(target)
        && previous != target
    {
        w.core.set_states(previous, 0);
        w.core
            .component_event(previous, EventKind::Blur, &EventPayload::None);
    }
    w.core
        .set_states(target, nsh_core::tailwind::state::FOCUSED);
    w.core
        .component_event(target, EventKind::Focus, &EventPayload::None);
    w.render();
}

fn menu_item_ids(w: &Window) -> Vec<&str> {
    w.order
        .iter()
        .filter_map(|id| {
            let props = w.nodes.get(id)?;
            if props.accessibility.role == AccessibilityRole::Menuitem {
                props.test_id.as_deref()
            } else {
                None
            }
        })
        .collect()
}

#[test]
fn list_and_grid_menus_anchor_clamp_and_expose_exact_items_and_roles() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 4);
    let mut w = workbench_window(state.state.clone(), by_title());

    // List right-click near bottom-right clamps inside 1200x800 viewport.
    let row = format!("prompt-row-{}", ids[0]);
    right_click(&mut w, &row, point(px(1190.), px(790.)));
    let menu_id = w.id("context-menu");
    assert_eq!(
        w.nodes[&menu_id].accessibility.role,
        AccessibilityRole::Menu
    );
    // Opaque surface (alpha == 0xFF).
    assert_eq!(
        w.fills[&menu_id] & 0xFF,
        0xFF,
        "menu surface must be opaque"
    );
    assert_eq!(
        menu_item_ids(&w),
        vec![
            "context-menu-open",
            "context-menu-copy",
            "context-menu-favorite",
            "context-menu-duplicate",
            "context-menu-move",
            "context-menu-tags",
            "context-menu-trash",
        ]
    );
    let bounds = w.core.measure(menu_id).expect("menu measured");
    assert!(bounds.page.x.0 >= 0.);
    assert!(bounds.page.y.0 >= 0.);
    assert!(bounds.page.x.0 + bounds.frame.size.width.0 <= 1200.);
    assert!(bounds.page.y.0 + bounds.frame.size.height.0 <= 800.);

    // Competing right-click on backdrop dismisses without opening a duplicate menu.
    assert!(w.core.component_event(
        w.id("context-menu-backdrop"),
        EventKind::ContextMenu,
        &EventPayload::ContextMenu(ContextMenuEvent::default()),
    ));
    w.render();
    assert!(w.find("context-menu").is_none());

    // List keyboard Shift+F10 trigger opens and focuses first item.
    focus(&mut w, &row);
    send_key(
        &mut w,
        &row,
        "F10",
        Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    w.until(|w| w.find("context-menu").is_some() && w.focus == Some(w.id("context-menu-open")));
    // Escape closes and returns focus to invoking row.
    send_key(&mut w, "context-menu-open", "Escape", Modifiers::default());
    assert!(w.find("context-menu").is_none());
    assert_eq!(w.focus, Some(w.id(&row)));

    // Switch to Grid view and verify both right-click and Menu key triggers.
    w.press("layout-grid");
    w.until(|w| w.find(&format!("prompt-card-{}", ids[1])).is_some());
    let card = format!("prompt-card-{}", ids[1]);
    right_click(&mut w, &card, point(px(300.), px(220.)));
    assert!(w.find("context-menu").is_some());
    let grid_menu = w.core.measure(w.id("context-menu")).unwrap();
    assert!((grid_menu.page.x.0 - 300.).abs() < 2.);
    assert!((grid_menu.page.y.0 - 220.).abs() < 2.);
    // Outside press dismisses and restores focus to the card.
    assert!(w.core.component_event(
        w.id("context-menu-backdrop"),
        EventKind::PressDown,
        &EventPayload::Press(PressEvent::default()),
    ));
    w.render();
    assert!(w.find("context-menu").is_none());
    assert_eq!(w.focus, Some(w.id(&card)));

    // Keyboard Apps/ContextMenu key on Grid card.
    send_key(&mut w, &card, "ContextMenu", Modifiers::default());
    w.until(|w| w.find("context-menu").is_some());
    send_key(&mut w, "context-menu-open", "Escape", Modifiers::default());
    assert!(w.find("context-menu").is_none());
}

#[test]
fn lightweight_fixture_mount_also_mounts_context_menu_and_clamps() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 2);
    let mut w = Window::with_context(
        state.state.clone(),
        by_title(),
        EngineContext::default().with(crate::copy::Clipboard(Arc::new(|_| Ok(())))),
    );
    let row = format!("prompt-row-{}", ids[0]);
    right_click(&mut w, &row, point(px(1180.), px(780.)));
    let bounds = w.core.measure(w.id("context-menu")).unwrap();
    assert!(bounds.page.x.0 + bounds.frame.size.width.0 <= 1200.);
    assert!(bounds.page.y.0 + bounds.frame.size.height.0 <= 800.);
    send_key(&mut w, "context-menu-open", "Escape", Modifiers::default());
    assert!(w.find("context-menu").is_none());
}

#[test]
fn locked_private_menu_keeps_only_view_info_enabled_and_skips_disabled_items() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let key = "ContextMenu-Lock-94";
    security_set_master_password(key.into(), &state).unwrap();
    security_unlock(key.into(), &state).unwrap();
    let secret = prompt_create(
        PromptCreate {
            title: "Vault Entry".into(),
            user_prompt: "private body".into(),
            is_private: Some(true),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    security_lock(&state).unwrap();

    let mut w = workbench_window(state.state.clone(), by_title());
    let row = format!("prompt-row-{}", secret.id);
    right_click(&mut w, &row, point(px(260.), px(200.)));

    assert_eq!(w.label("context-menu-open"), "View info");
    assert!(
        !w.nodes[&w.id("context-menu-open")]
            .accessibility
            .state
            .disabled
    );
    for disabled_id in [
        "context-menu-copy",
        "context-menu-favorite",
        "context-menu-duplicate",
        "context-menu-move",
        "context-menu-tags",
        "context-menu-trash",
    ] {
        assert!(
            w.nodes[&w.id(disabled_id)].accessibility.state.disabled,
            "{disabled_id} must be disabled when locked"
        );
    }

    // Navigation keys skip every disabled item and stay on View info.
    for key_name in ["ArrowDown", "ArrowUp", "End", "Home"] {
        send_key(&mut w, "context-menu-open", key_name, Modifiers::default());
        assert_eq!(w.focus, Some(w.id("context-menu-open")));
    }
    send_key(&mut w, "context-menu-open", "Enter", Modifiers::default());
    assert!(w.find("context-menu").is_none());
    assert!(w.find(&format!("prompt-info-{}", secret.id)).is_some());
}

#[test]
fn dismissal_on_scroll_layout_change_deactivation_and_revocation() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let key = "ContextMenu-Revoke-94";
    security_set_master_password(key.into(), &state).unwrap();
    security_unlock(key.into(), &state).unwrap();
    let ids = seed(&state, 40);
    let mut w = workbench_window(state.state.clone(), by_title());
    let row = format!("prompt-row-{}", ids[0]);

    // Scroll dismissal.
    right_click(&mut w, &row, point(px(280.), px(220.)));
    assert!(w.find("context-menu").is_some());
    w.scroll_to("prompt-list", 120.);
    assert!(w.find("context-menu").is_none());

    // Layout mode change dismissal.
    w.scroll_to("prompt-list", 0.);
    right_click(&mut w, &row, point(px(280.), px(220.)));
    assert!(w.find("context-menu").is_some());
    w.press("layout-grid");
    assert!(w.find("context-menu").is_none());
    w.press("layout-list");
    w.until(|w| w.find(&row).is_some());

    // Root viewport resize dismissal.
    right_click(&mut w, &row, point(px(280.), px(220.)));
    assert!(w.find("context-menu").is_some());
    w.core.set_viewport(size(px(1024.), px(720.)));
    w.render();
    assert!(w.find("context-menu").is_none());
    w.core.set_viewport(size(px(1200.), px(800.)));
    w.render();

    // Window deactivation dismissal.
    right_click(&mut w, &row, point(px(280.), px(220.)));
    assert!(w.find("context-menu").is_some());
    w.core.set_environment(desktop_env(false));
    w.render();
    assert!(w.find("context-menu").is_none());
    w.core.set_environment(desktop_env(true));
    w.render();

    // Authorization change (lock + immediate unlock) dismisses menu.
    right_click(&mut w, &row, point(px(280.), px(220.)));
    assert!(w.find("context-menu").is_some());
    security_lock(&state).unwrap();
    security_unlock(key.into(), &state).unwrap();
    w.until(|w| w.find("context-menu").is_none() && w.find(&row).is_some());
}

#[test]
fn open_copy_and_favorite_actions_work_via_keyboard_navigation() {
    let copied = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let sink = copied.clone();
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let p = prompt_create(
        PromptCreate {
            title: "Alpha Action".into(),
            user_prompt: "Hello copy".into(),
            is_favorite: Some(false),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let mut w = workbench_window_with(
        state.state.clone(),
        by_title(),
        EngineContext::default().with(crate::copy::Clipboard(Arc::new(move |text| {
            sink.lock().unwrap().push(text);
            Ok(())
        }))),
    );
    let row = format!("prompt-row-{}", p.id);

    // Copy prompt via ArrowDown + Space.
    let copy_btn = format!("prompt-copy-{}", p.id);
    right_click(&mut w, &row, point(px(280.), px(200.)));
    assert_eq!(w.label("context-menu-favorite"), "Favorite");
    send_key(
        &mut w,
        "context-menu-open",
        "ArrowDown",
        Modifiers::default(),
    );
    assert_eq!(w.focus, Some(w.id("context-menu-copy")));
    send_key(&mut w, "context-menu-copy", " ", Modifiers::default());
    w.until(|w| {
        copied.lock().unwrap().len() == 1
            && w.find(&copy_btn)
                .is_some_and(|id| !w.nodes[&id].accessibility.state.busy)
            && w.settled()
    });
    assert_eq!(copied.lock().unwrap()[0], "Hello copy");
    assert!(w.find("context-menu").is_none());

    // Favorite via ArrowDown x2 + Enter, then Unfavorite.
    let fav_btn = format!("prompt-favorite-{}", p.id);
    right_click(&mut w, &row, point(px(280.), px(200.)));
    send_key(
        &mut w,
        "context-menu-open",
        "ArrowDown",
        Modifiers::default(),
    );
    send_key(
        &mut w,
        "context-menu-copy",
        "ArrowDown",
        Modifiers::default(),
    );
    assert_eq!(w.focus, Some(w.id("context-menu-favorite")));
    send_key(
        &mut w,
        "context-menu-favorite",
        "Enter",
        Modifiers::default(),
    );
    w.until(|w| {
        prompt_get(p.id.clone(), &state).unwrap().is_favorite
            && w.find(&fav_btn).is_some_and(|id| {
                let st = &w.nodes[&id].accessibility.state;
                st.pressed == Some(Checked::True) && !st.busy
            })
            && w.settled()
    });
    right_click(&mut w, &row, point(px(280.), px(200.)));
    assert_eq!(w.label("context-menu-favorite"), "Unfavorite");
    w.press("context-menu-favorite");
    w.until(|w| {
        !prompt_get(p.id.clone(), &state).unwrap().is_favorite
            && w.find(&fav_btn).is_some_and(|id| {
                let st = &w.nodes[&id].accessibility.state;
                st.pressed == Some(Checked::False) && !st.busy
            })
            && w.settled()
    });

    // Open launches editor.
    right_click(&mut w, &row, point(px(280.), px(200.)));
    send_key(&mut w, "context-menu-open", "Home", Modifiers::default());
    assert_eq!(w.focus, Some(w.id("context-menu-open")));
    send_key(&mut w, "context-menu-open", "Enter", Modifiers::default());
    w.until(|w| w.find("editor-body").is_some());
}

#[test]
fn duplicate_dialog_handles_validation_in_view_and_out_of_view_keyword_and_pagination() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let clock = Clock::manual(std::time::SystemTime::now());
    let _clock = clock.enter();
    let alpha = prompt_create(
        PromptCreate {
            title: "Alpha One".into(),
            user_prompt: "body one".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let mut w = workbench_window(
        state.state.clone(),
        SearchQuery {
            limit: Some(2),
            ..by_title()
        },
    );
    let alpha_row = format!("prompt-row-{}", alpha.id);

    // Open Duplicate dialog, verify pre-filled default, reject whitespace inline.
    right_click(&mut w, &alpha_row, point(px(260.), px(200.)));
    w.press("context-menu-duplicate");
    assert!(w.find("duplicate-dialog").is_some());
    assert_eq!(w.text[&w.id("duplicate-input")], "Alpha One (Copy)");
    w.type_text("duplicate-input", "   ", 1);
    w.press("duplicate-confirm");
    assert!(w.find("duplicate-dialog").is_some());
    assert!(w.find("duplicate-error").is_some());
    // While Duplicate dialog is open, right-clicking a row cannot open a context menu.
    right_click(&mut w, &alpha_row, point(px(260.), px(200.)));
    assert!(w.find("context-menu").is_none());

    // In-view duplication selects and focuses new duplicate, no Open button needed.
    w.type_text("duplicate-input", "Alpha Two", 2);
    w.press("duplicate-confirm");
    let copy_two = prompt_search(by_title(), &state)
        .unwrap()
        .items
        .into_iter()
        .find(|p| p.title == "Alpha Two")
        .map(|p| p.id)
        .unwrap();
    w.until(|w| {
        w.find("duplicate-dialog").is_none()
            && w.find(&format!("prompt-row-{copy_two}")).is_some()
            && w.find("duplicate-notice-toast").is_some()
    });
    assert!(w.find("duplicate-notice-open").is_none());
    let toast = &w.nodes[&w.id("duplicate-notice-toast")].accessibility;
    assert_eq!(toast.role, AccessibilityRole::Status);
    assert_eq!(toast.live_region, LiveRegion::Polite);
    assert_eq!(w.focus, Some(w.id(&format!("prompt-row-{copy_two}"))));

    // Pagination out-of-view: limit=2 sorted by title asc, "Zebra Copy" lands on page 2.
    right_click(&mut w, &alpha_row, point(px(260.), px(200.)));
    w.press("context-menu-duplicate");
    w.type_text("duplicate-input", "Zebra Copy", 1);
    w.press("duplicate-confirm");
    w.until(|w| {
        w.find("duplicate-dialog").is_none()
            && w.find("duplicate-notice-toast").is_some()
            && w.find("duplicate-notice-open").is_some()
    });
    let zebra_id = prompt_search(by_title(), &state)
        .unwrap()
        .items
        .into_iter()
        .find(|p| p.title == "Zebra Copy")
        .unwrap()
        .id;
    assert!(w.find(&format!("prompt-row-{zebra_id}")).is_none());
    assert!(w.find(&alpha_row).is_some());
    assert_eq!(w.focus, Some(w.id(&alpha_row)));
    assert!(w.text[&w.id("duplicate-notice-message")].contains("outside the current view"));
    w.press("duplicate-notice-open");
    w.until(|w| w.text.get(&w.id("editor-title")).map(String::as_str) == Some("Zebra Copy"));
    w.press("editor-close");
    w.until(|w| w.find("editor-body").is_none());

    // Keyword filter out-of-view: search "Alpha", duplicate with title "Beta Only".
    w.type_text("search-input", "Alpha", 1);
    clock.advance_to(w.core.next_task_timer().expect("search debounce timer"));
    w.render();
    w.until(|w| w.find(&alpha_row).is_some() && w.settled());
    right_click(&mut w, &alpha_row, point(px(260.), px(200.)));
    w.press("context-menu-duplicate");
    w.type_text("duplicate-input", "Beta Only", 1);
    w.press("duplicate-confirm");
    w.until(|w| {
        w.find("duplicate-dialog").is_none()
            && w.find("duplicate-notice-open").is_some()
            && w.text[&w.id("duplicate-notice-message")].contains("Beta Only")
    });
    // Search query and filtered page are untouched.
    let beta_id = prompt_search(by_title(), &state)
        .unwrap()
        .items
        .into_iter()
        .find(|p| p.title == "Beta Only")
        .unwrap()
        .id;
    assert!(w.find(&format!("prompt-row-{beta_id}")).is_none());
    assert!(w.find(&format!("prompt-row-{zebra_id}")).is_none());
    assert!(w.find(&alpha_row).is_some());
    assert!(w.find("search-clear").is_some());
    assert!(
        w.text
            .get(&w.id("search-input"))
            .is_none_or(|value| value == "Alpha")
    );
    assert_eq!(w.focus, Some(w.id(&alpha_row)));
    w.press("duplicate-notice-open");
    w.until(|w| w.text.get(&w.id("editor-title")).map(String::as_str) == Some("Beta Only"));
}

#[test]
fn single_target_move_and_tags_preserve_batch_selection_and_work_outside_multiselect() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let folder = folder_create(
        CreateFolderInput {
            name: "Specs".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let ids = seed(&state, 4);
    let mut w = workbench_window(
        state.state.clone(),
        SearchQuery {
            limit: Some(2),
            ..by_title()
        },
    );
    let row = |i: usize| format!("prompt-row-{}", ids[i]);

    // Outside Multi-select: single-target Add tags must not enter Multi-select.
    right_click(&mut w, &row(0), point(px(260.), px(200.)));
    w.press("context-menu-tags");
    assert!(w.find("organize-dialog").is_some());
    assert!(w.find("organize-count").is_none());
    assert!(w.find("organize-target-title").is_some());
    w.enter("solo-tag");
    w.press("organize-confirm");
    w.until(|w| w.find("organize-dialog").is_none() && w.settled());
    assert!(w.find("batch-count").is_none());
    assert!(
        prompt_get(ids[0].clone(), &state)
            .unwrap()
            .tags
            .contains(&"solo-tag".to_owned())
    );
    assert_eq!(w.focus, Some(w.id(&row(0))));

    // Enter Multi-select and check 1 on-page + 1 off-page prompt.
    w.press("batch-toggle");
    w.invoke(&row(0));
    w.press("page-next");
    w.until(|w| w.find(&row(2)).is_some());
    w.invoke(&row(2));
    assert_eq!(w.label("batch-count"), "Selected: 2 · Off page: 1");

    // Cancel single-target Move on row(3): batch selection stays untouched.
    right_click(&mut w, &row(3), point(px(260.), px(200.)));
    w.press("context-menu-move");
    assert!(w.find("organize-dialog").is_some());
    w.press("organize-cancel");
    assert!(w.find("organize-dialog").is_none());
    assert_eq!(w.label("batch-count"), "Selected: 2 · Off page: 1");
    assert_eq!(w.focus, Some(w.id(&row(3))));

    // Confirm single-target Move on row(3): moves ONLY row(3), keeps batch checks intact.
    right_click(&mut w, &row(3), point(px(260.), px(200.)));
    w.press("context-menu-move");
    w.press(&format!("organize-destination-{}", folder.id));
    w.press("organize-confirm");
    w.until(|w| w.find("organize-dialog").is_none() && w.settled());
    assert_eq!(w.label("batch-count"), "Selected: 2 · Off page: 1");
    assert_eq!(
        prompt_get(ids[3].clone(), &state)
            .unwrap()
            .folder_id
            .as_deref(),
        Some(folder.id.as_str())
    );
    assert_eq!(prompt_get(ids[0].clone(), &state).unwrap().folder_id, None);
    assert_eq!(prompt_get(ids[2].clone(), &state).unwrap().folder_id, None);
}

#[test]
fn move_to_trash_runs_immediately_with_undo_and_suppresses_revoked_toast() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let key = "ContextMenu-Trash-94";
    security_set_master_password(key.into(), &state).unwrap();
    security_unlock(key.into(), &state).unwrap();
    let clock = Clock::manual(std::time::SystemTime::now());
    let _clock = clock.enter();
    let ids = seed(&state, 3);
    let writes = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut w = workbench_window_with(
        state.state.clone(),
        by_title(),
        EngineContext::default().with(commands::TrackWrites(writes.clone())),
    );
    let row = |i: usize| format!("prompt-row-{}", ids[i]);

    // Immediate trash without confirmation dialog, then Undo restores.
    right_click(&mut w, &row(1), point(px(260.), px(200.)));
    send_key(&mut w, "context-menu-open", "End", Modifiers::default());
    assert_eq!(w.focus, Some(w.id("context-menu-trash")));
    send_key(&mut w, "context-menu-trash", "Enter", Modifiers::default());
    assert!(w.find("organize-dialog").is_none());
    assert!(w.find("editor-confirm").is_none());
    w.until(|w| {
        w.find(&row(1)).is_none()
            && w.find("undo-toast").is_some()
            && w.label("filter-trash") == "Trash · 1"
    });
    w.press("undo-toast-action");
    w.until(|w| {
        w.find("undo-toast").is_none()
            && w.find(&row(1)).is_some()
            && w.label("filter-trash") == "Trash · 0"
    });
    assert!(prompt_get(ids[1].clone(), &state).is_ok());

    // Lock + immediate unlock during in-flight trash never publishes revoked undo toast.
    right_click(&mut w, &row(0), point(px(260.), px(200.)));
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let blocker = pool.get().unwrap();
    blocker.execute_batch("BEGIN IMMEDIATE;").unwrap();
    w.press("context-menu-trash");
    security_lock(&state).unwrap();
    security_unlock(key.into(), &state).unwrap();
    blocker.execute_batch("ROLLBACK;").unwrap();
    drop(blocker);
    w.until(|w| {
        !writes.load(std::sync::atomic::Ordering::Relaxed)
            && w.find(&row(0)).is_some()
            && w.settled()
    });
    assert!(w.find("undo-toast").is_none());
    assert_eq!(prompt_counts(&state).unwrap().trash, 0);

    // Trash error shows error toast and leaves prompt intact.
    right_click(&mut w, &row(2), point(px(260.), px(200.)));
    let mut held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    let db = held.pop().unwrap();
    db.authorizer(Some(|ctx: AuthContext<'_>| match ctx.action {
        AuthAction::Update {
            table_name: "prompts",
            ..
        } => Authorization::Deny,
        _ => Authorization::Allow,
    }));
    drop(db);
    w.press("context-menu-trash");
    drop(held);
    w.until(|w| w.find("prompt-action-error-toast").is_some());
    assert!(prompt_get(ids[2].clone(), &state).is_ok());
    let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    for conn in &held {
        conn.authorizer(None::<fn(AuthContext<'_>) -> Authorization>);
    }
}
