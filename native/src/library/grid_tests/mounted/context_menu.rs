use super::*;
use nsh_core::{
    ContextMenuEvent, LiveRegion, PointerType, PressEvent,
    desktop::{WindowMode, WindowPlacement, WindowState},
    keymap::Modifiers,
    time::Clock,
};
use prompthub_core::commands::{
    folder::folder_create,
    prompt::{
        prompt_counts, prompt_create, prompt_get, prompt_search, prompt_trash_at,
        prompt_trash_get_at,
    },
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
            "context-menu-classification",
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
        "context-menu-classification",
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
    w.until(|w| {
        w.find("editor-title")
            .and_then(|id| w.text.get(&id))
            .map(String::as_str)
            == Some("Zebra Copy")
    });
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
    w.until(|w| {
        w.find("editor-title")
            .and_then(|id| w.text.get(&id))
            .map(String::as_str)
            == Some("Beta Only")
    });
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

fn create_trashed(state: &Arc<AppState>, input: PromptCreate) -> String {
    let created = prompt_create(input, state).unwrap();
    let auth = state.authorization_snapshot().unwrap();
    prompt_trash_at(created.id.clone(), auth, state).unwrap();
    created.id
}

fn locked_status_text(w: &Window) -> &str {
    w.text
        .get(&w.id("organize-status"))
        .map(String::as_str)
        .unwrap_or("")
}

#[test]
fn active_multiselect_checked_menu_handles_batch_and_locked_private_atomically() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let key = "ContextMenu-ActiveBatch-95";
    security_set_master_password(key.into(), &state).unwrap();
    security_unlock(key.into(), &state).unwrap();
    let pub_a = prompt_create(
        PromptCreate {
            title: "Alpha Pub".into(),
            user_prompt: "a".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let pub_b = prompt_create(
        PromptCreate {
            title: "Beta Pub".into(),
            user_prompt: "b".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let secret = prompt_create(
        PromptCreate {
            title: "Gamma Secret".into(),
            user_prompt: "hidden".into(),
            is_private: Some(true),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    security_lock(&state).unwrap();

    let mut w = workbench_window(
        state.state.clone(),
        SearchQuery {
            limit: Some(2),
            ..by_title()
        },
    );
    let row = |id: &str| format!("prompt-row-{id}");
    let card = |id: &str| format!("prompt-card-{id}");

    // Check pub_a on page 1 and secret on page 2 (off-page locked private member).
    w.press("batch-toggle");
    w.invoke(&row(&pub_a.id));
    w.press("page-next");
    w.until(|w| w.find(&row(&secret.id)).is_some() && w.settled());
    w.invoke(&row(&secret.id));
    assert_eq!(w.label("batch-count"), "Selected: 2 · Off page: 1");

    // Triggering menu on checked locked private prompt opens enabled batch menu.
    right_click(&mut w, &row(&secret.id), point(px(1190.), px(790.)));
    assert_eq!(
        menu_item_ids(&w),
        vec![
            "context-menu-batch-move",
            "context-menu-batch-tags",
            "context-menu-batch-classification",
            "context-menu-batch-trash",
        ]
    );
    assert_eq!(
        w.label("context-menu-batch-move"),
        "Move 2 prompts to folder…"
    );
    assert_eq!(w.label("context-menu-batch-tags"), "Add tags to 2 prompts…");
    assert_eq!(
        w.label("context-menu-batch-classification"),
        "Set Agents / Models for 2 prompts…"
    );
    assert_eq!(
        w.label("context-menu-batch-trash"),
        "Move 2 prompts to Trash"
    );
    for id in [
        "context-menu-batch-move",
        "context-menu-batch-tags",
        "context-menu-batch-classification",
        "context-menu-batch-trash",
    ] {
        assert!(!w.nodes[&w.id(id)].accessibility.state.disabled, "{id}");
    }
    let bounds = w.core.measure(w.id("context-menu")).unwrap();
    assert!(bounds.page.x.0 + bounds.frame.size.width.0 <= 1200.);
    assert!(bounds.page.y.0 + bounds.frame.size.height.0 <= 800.);

    // Submitting Move to Trash fails atomically with UNAUTHORIZED unlock guidance,
    // without dropping any checked ID.
    w.press("context-menu-batch-trash");
    assert!(w.find("organize-dialog").is_some());
    assert_eq!(w.text[&w.id("organize-count")], "Selected: 2 · Off page: 1");
    w.press("organize-confirm");
    w.until(|w| {
        w.find("organize-status").is_some()
            && locked_status_text(w).to_lowercase().contains("unlock")
    });
    assert_eq!(prompt_counts(&state).unwrap().trash, 0);
    assert_eq!(w.label("batch-count"), "Selected: 2 · Off page: 1");
    w.press("organize-cancel");
    assert_eq!(w.focus, Some(w.id(&row(&secret.id))));

    // On-page checked locked member in Grid also exposes batch menu; off-page public member fails atomically.
    w.press("layout-grid");
    w.until(|w| w.find(&card(&secret.id)).is_some() && w.settled());
    right_click(&mut w, &card(&secret.id), point(px(260.), px(200.)));
    assert_eq!(w.label("context-menu-batch-tags"), "Add tags to 2 prompts…");
    w.press("context-menu-batch-tags");
    w.enter("blocked-tag");
    w.press("organize-confirm");
    w.until(|w| {
        w.find("organize-status").is_some()
            && locked_status_text(w).to_lowercase().contains("unlock")
    });
    assert!(
        !prompt_get(pub_a.id.clone(), &state)
            .unwrap()
            .tags
            .contains(&"blocked-tag".to_owned())
    );
    assert_eq!(w.label("batch-count"), "Selected: 2 · Off page: 1");
    w.press("organize-cancel");

    // Go back to page 1 in List and check off-page locked member rejects from public checked item too.
    w.press("layout-list");
    w.until(|w| w.find(&row(&secret.id)).is_some() && w.settled());
    w.press("page-previous");
    w.until(|w| w.find(&row(&pub_a.id)).is_some() && w.settled());
    focus(&mut w, &row(&pub_a.id));
    send_key(
        &mut w,
        &row(&pub_a.id),
        "F10",
        Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    w.until(|w| w.find("context-menu-batch-trash").is_some());
    w.press("context-menu-batch-trash");
    w.press("organize-confirm");
    w.until(|w| {
        w.find("organize-status").is_some()
            && locked_status_text(w).to_lowercase().contains("unlock")
    });
    assert_eq!(prompt_counts(&state).unwrap().trash, 0);
    assert_eq!(w.label("batch-count"), "Selected: 2 · Off page: 1");
    w.press("organize-cancel");

    // Uncheck secret, check pub_b instead, then batch Trash via context menu succeeds.
    w.press("page-next");
    w.until(|w| w.find(&row(&secret.id)).is_some() && w.settled());
    w.invoke(&row(&secret.id));
    w.press("page-previous");
    w.until(|w| w.find(&row(&pub_b.id)).is_some() && w.settled());
    w.invoke(&row(&pub_b.id));
    assert_eq!(w.label("batch-count"), "Selected: 2 · Off page: 0");
    right_click(&mut w, &row(&pub_a.id), point(px(260.), px(200.)));
    w.press("context-menu-batch-trash");
    w.press("organize-confirm");
    w.until(|w| w.find("organize-dialog").is_none() && w.label("filter-trash") == "Trash · 2");
}

#[test]
fn active_multiselect_unchecked_locked_prompt_keeps_only_view_info_and_preserves_batch() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let key = "ContextMenu-UncheckedLocked-95";
    security_set_master_password(key.into(), &state).unwrap();
    security_unlock(key.into(), &state).unwrap();
    let pub_a = prompt_create(
        PromptCreate {
            title: "Alpha Pub".into(),
            user_prompt: "a".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let pub_b = prompt_create(
        PromptCreate {
            title: "Beta Pub".into(),
            user_prompt: "b".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let secret = prompt_create(
        PromptCreate {
            title: "Gamma Secret".into(),
            user_prompt: "hidden".into(),
            is_private: Some(true),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    security_lock(&state).unwrap();

    let mut w = workbench_window(
        state.state.clone(),
        SearchQuery {
            limit: Some(2),
            ..by_title()
        },
    );
    let row = |id: &str| format!("prompt-row-{id}");

    // Check pub_a (page 1) and leave secret (page 2) unchecked.
    w.press("batch-toggle");
    w.invoke(&row(&pub_a.id));
    w.press("page-next");
    w.until(|w| w.find(&row(&secret.id)).is_some() && w.settled());
    assert_eq!(w.label("batch-count"), "Selected: 1 · Off page: 1");

    right_click(&mut w, &row(&secret.id), point(px(260.), px(200.)));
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
        "context-menu-classification",
        "context-menu-trash",
    ] {
        assert!(
            w.nodes[&w.id(disabled_id)].accessibility.state.disabled,
            "{disabled_id}"
        );
    }
    w.press("context-menu-open");
    assert!(w.find(&format!("prompt-info-{}", secret.id)).is_some());
    w.press("prompt-info-close");
    assert_eq!(w.label("batch-count"), "Selected: 1 · Off page: 1");
    assert!(prompt_get(pub_b.id.clone(), &state).is_ok());
}

#[test]
fn trash_single_context_menu_works_in_list_and_grid_and_enforces_locked_guard() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let key = "ContextMenu-TrashSingle-95";
    security_set_master_password(key.into(), &state).unwrap();
    security_unlock(key.into(), &state).unwrap();
    let alpha = create_trashed(
        &state.state,
        PromptCreate {
            title: "Alpha Trash".into(),
            user_prompt: "alpha body".into(),
            ..Default::default()
        },
    );
    let beta = create_trashed(
        &state.state,
        PromptCreate {
            title: "Beta Trash".into(),
            user_prompt: "beta body".into(),
            ..Default::default()
        },
    );
    let secret = create_trashed(
        &state.state,
        PromptCreate {
            title: "Gamma Secret".into(),
            user_prompt: "secret body".into(),
            is_private: Some(true),
            ..Default::default()
        },
    );
    security_lock(&state).unwrap();

    let mut w = workbench_window(state.state.clone(), by_title());
    let row = |id: &str| format!("prompt-row-{id}");
    let card = |id: &str| format!("prompt-card-{id}");
    w.press("filter-trash");
    w.until(|w| w.find(&row(&alpha)).is_some() && w.settled());

    // Exact single Trash menu items & viewport clamping in List.
    right_click(&mut w, &row(&alpha), point(px(1190.), px(790.)));
    assert_eq!(
        menu_item_ids(&w),
        vec![
            "context-menu-trash-details",
            "context-menu-trash-restore",
            "context-menu-trash-delete",
        ]
    );
    assert_eq!(w.label("context-menu-trash-details"), "View details");
    assert_eq!(w.label("context-menu-trash-restore"), "Restore");
    assert_eq!(w.label("context-menu-trash-delete"), "Permanent Delete");
    let bounds = w.core.measure(w.id("context-menu")).unwrap();
    assert!(bounds.page.x.0 + bounds.frame.size.width.0 <= 1200.);
    assert!(bounds.page.y.0 + bounds.frame.size.height.0 <= 800.);

    // View details opens read-only Trash detail dialog.
    w.press("context-menu-trash-details");
    w.until(|w| w.find("trash-detail-dialog").is_some());
    w.press("trash-detail-close");
    assert!(w.find("trash-detail-dialog").is_none());

    // Locked private Trash prompt keeps only View details enabled and skips disabled items.
    right_click(&mut w, &row(&secret), point(px(260.), px(200.)));
    assert!(
        !w.nodes[&w.id("context-menu-trash-details")]
            .accessibility
            .state
            .disabled
    );
    for disabled_id in ["context-menu-trash-restore", "context-menu-trash-delete"] {
        assert!(
            w.nodes[&w.id(disabled_id)].accessibility.state.disabled,
            "{disabled_id}"
        );
    }
    for key_name in ["ArrowDown", "ArrowUp", "End", "Home"] {
        send_key(
            &mut w,
            "context-menu-trash-details",
            key_name,
            Modifiers::default(),
        );
        assert_eq!(w.focus, Some(w.id("context-menu-trash-details")));
    }
    send_key(
        &mut w,
        "context-menu-trash-details",
        "Escape",
        Modifiers::default(),
    );
    assert_eq!(w.focus, Some(w.id(&row(&secret))));

    // Permanent Delete opens AlertDialog defaulting focus to Cancel; Cancel restores row focus.
    focus(&mut w, &row(&beta));
    send_key(
        &mut w,
        &row(&beta),
        "F10",
        Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    w.until(|w| w.find("context-menu-trash-delete").is_some());
    w.press("context-menu-trash-delete");
    assert_eq!(
        w.nodes[&w.id("trash-confirm-dialog")].accessibility.role,
        AccessibilityRole::AlertDialog
    );
    assert!(w.text[&w.id("trash-confirm-body")].contains("revision history"));
    assert_eq!(w.focus, Some(w.id("trash-confirm-cancel")));
    w.press("trash-confirm-cancel");
    assert!(w.find("trash-confirm-dialog").is_none());
    assert_eq!(w.focus, Some(w.id(&row(&beta))));

    // Switch to Grid: Menu key opens Trash menu, Restore succeeds, then Permanent Delete confirms.
    w.press("layout-grid");
    w.until(|w| w.find(&card(&alpha)).is_some() && w.settled());
    focus(&mut w, &card(&alpha));
    send_key(&mut w, &card(&alpha), "Menu", Modifiers::default());
    w.until(|w| w.find("context-menu-trash-restore").is_some());
    // Auth change dismisses Trash menu immediately.
    security_unlock(key.into(), &state).unwrap();
    security_lock(&state).unwrap();
    w.until(|w| w.find("context-menu").is_none() && w.find(&card(&alpha)).is_some() && w.settled());

    // Restore alpha from Grid context menu.
    right_click(&mut w, &card(&alpha), point(px(260.), px(200.)));
    w.press("context-menu-trash-restore");
    w.until(|w| w.find(&card(&alpha)).is_none() && w.label("filter-trash") == "Trash · 2");
    assert!(prompt_get(alpha, &state).is_ok());

    // Permanent delete beta from Grid context menu.
    right_click(&mut w, &card(&beta), point(px(260.), px(200.)));
    w.press("context-menu-trash-delete");
    w.press("trash-confirm-submit");
    w.until(|w| {
        w.find("trash-confirm-dialog").is_none()
            && w.find(&card(&beta)).is_none()
            && w.label("filter-trash") == "Trash · 1"
    });
    assert!(prompt_trash_get_at(beta, state.authorization_snapshot().unwrap(), &state).is_err());

    // Non-auth single restore failure shows prompt-action-error-toast and keeps item in Trash.
    security_unlock(key.into(), &state).unwrap();
    w.until(|w| {
        w.find(&card(&secret)).is_some()
            && !w.label(&card(&secret)).contains("Locked")
            && w.settled()
    });
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    for conn in &held {
        conn.authorizer(Some(|ctx: AuthContext<'_>| match ctx.action {
            AuthAction::Update {
                table_name: "prompts",
                ..
            } => Authorization::Deny,
            _ => Authorization::Allow,
        }));
    }
    right_click(&mut w, &card(&secret), point(px(260.), px(200.)));
    w.press("context-menu-trash-restore");
    drop(held);
    w.until(|w| w.find("prompt-action-error-toast").is_some());
    assert_eq!(prompt_counts(&state).unwrap().trash, 1);
    let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    for conn in &held {
        conn.authorizer(None::<fn(AuthContext<'_>) -> Authorization>);
    }
}

#[test]
fn trash_multiselect_checked_and_unchecked_menus_enforce_atomic_lock_and_preserve_selection() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let key = "ContextMenu-TrashBatch-95";
    security_set_master_password(key.into(), &state).unwrap();
    security_unlock(key.into(), &state).unwrap();
    let alpha = create_trashed(
        &state.state,
        PromptCreate {
            title: "Alpha Trash".into(),
            user_prompt: "a".into(),
            ..Default::default()
        },
    );
    let beta = create_trashed(
        &state.state,
        PromptCreate {
            title: "Beta Trash".into(),
            user_prompt: "b".into(),
            ..Default::default()
        },
    );
    let delta = create_trashed(
        &state.state,
        PromptCreate {
            title: "Delta Trash".into(),
            user_prompt: "d".into(),
            ..Default::default()
        },
    );
    let secret = create_trashed(
        &state.state,
        PromptCreate {
            title: "Zeta Secret".into(),
            user_prompt: "hidden".into(),
            is_private: Some(true),
            ..Default::default()
        },
    );
    security_lock(&state).unwrap();

    let mut w = workbench_window(
        state.state.clone(),
        SearchQuery {
            limit: Some(2),
            ..by_title()
        },
    );
    let row = |id: &str| format!("prompt-row-{id}");
    w.press("filter-trash");
    w.until(|w| w.settled() && w.find("sort-title").is_some());
    w.press("sort-title");
    w.until(|w| w.find(&row(&alpha)).is_some() && w.settled());

    // Enter Trash Multi-select and check alpha (page 1) + secret (page 2).
    w.press("batch-toggle");
    w.invoke(&row(&alpha));
    w.press("page-next");
    w.until(|w| w.find(&row(&secret)).is_some() && w.settled());
    w.invoke(&row(&secret));
    assert_eq!(w.label("batch-count"), "Selected: 2 · Off page: 1");

    // Checked locked private prompt opens count-labeled batch Trash menu with both items enabled.
    right_click(&mut w, &row(&secret), point(px(260.), px(200.)));
    assert_eq!(
        menu_item_ids(&w),
        vec![
            "context-menu-batch-restore",
            "context-menu-batch-delete-permanent",
        ]
    );
    assert_eq!(w.label("context-menu-batch-restore"), "Restore 2 prompts");
    assert_eq!(
        w.label("context-menu-batch-delete-permanent"),
        "Permanently delete 2 prompts"
    );
    assert!(
        !w.nodes[&w.id("context-menu-batch-restore")]
            .accessibility
            .state
            .disabled
    );
    assert!(
        !w.nodes[&w.id("context-menu-batch-delete-permanent")]
            .accessibility
            .state
            .disabled
    );

    // Batch Restore fails atomically with UNAUTHORIZED unlock guidance; neither ID dropped or restored.
    w.press("context-menu-batch-restore");
    w.until(|w| {
        w.find("organize-dialog").is_some()
            && w.find("organize-status").is_some()
            && locked_status_text(w).to_lowercase().contains("unlock")
    });
    assert_eq!(w.text[&w.id("organize-count")], "Selected: 2 · Off page: 1");
    assert_eq!(prompt_counts(&state).unwrap().trash, 4);
    assert_eq!(w.label("batch-count"), "Selected: 2 · Off page: 1");
    w.press("organize-cancel");
    assert_eq!(w.focus, Some(w.id(&row(&secret))));

    // Batch Permanent Delete also fails atomically with UNAUTHORIZED unlock guidance.
    right_click(&mut w, &row(&secret), point(px(260.), px(200.)));
    w.press("context-menu-batch-delete-permanent");
    assert_eq!(
        w.nodes[&w.id("organize-dialog")].accessibility.role,
        AccessibilityRole::AlertDialog
    );
    w.press("organize-confirm");
    w.until(|w| {
        w.find("organize-status").is_some()
            && locked_status_text(w).to_lowercase().contains("unlock")
    });
    assert_eq!(prompt_counts(&state).unwrap().trash, 4);
    assert_eq!(w.label("batch-count"), "Selected: 2 · Off page: 1");
    w.press("organize-cancel");

    // Unchecked delta on page 2 opens single Trash menu and preserves checked selection across cancel & restore.
    right_click(&mut w, &row(&delta), point(px(260.), px(200.)));
    assert_eq!(
        menu_item_ids(&w),
        vec![
            "context-menu-trash-details",
            "context-menu-trash-restore",
            "context-menu-trash-delete",
        ]
    );
    w.press("context-menu-trash-delete");
    w.press("trash-confirm-cancel");
    assert_eq!(w.label("batch-count"), "Selected: 2 · Off page: 1");
    assert_eq!(w.focus, Some(w.id(&row(&delta))));

    right_click(&mut w, &row(&delta), point(px(260.), px(200.)));
    w.press("context-menu-trash-restore");
    w.until(|w| w.find(&row(&delta)).is_none() && w.label("filter-trash") == "Trash · 3");
    assert_eq!(w.label("batch-count"), "Selected: 2 · Off page: 1");
    assert!(prompt_get(delta, &state).is_ok());

    // Uncheck secret, switch to page 1, check beta, verify off-page checked secret check path, then batch restore alpha+beta.
    w.invoke(&row(&secret));
    w.press("page-previous");
    w.until(|w| w.find(&row(&beta)).is_some() && w.settled());
    w.invoke(&row(&beta));
    assert_eq!(w.label("batch-count"), "Selected: 2 · Off page: 0");
    right_click(&mut w, &row(&alpha), point(px(260.), px(200.)));
    w.press("context-menu-batch-restore");
    w.until(|w| w.find("organize-dialog").is_none() && w.label("filter-trash") == "Trash · 1");
    assert!(prompt_get(alpha, &state).is_ok());
    assert!(prompt_get(beta, &state).is_ok());

    // Unchecked locked secret in Trash Multi-select keeps only View details enabled.
    right_click(&mut w, &row(&secret), point(px(260.), px(200.)));
    assert!(
        !w.nodes[&w.id("context-menu-trash-details")]
            .accessibility
            .state
            .disabled
    );
    assert!(
        w.nodes[&w.id("context-menu-trash-restore")]
            .accessibility
            .state
            .disabled
    );
    assert!(
        w.nodes[&w.id("context-menu-trash-delete")]
            .accessibility
            .state
            .disabled
    );
    send_key(
        &mut w,
        "context-menu-trash-details",
        "Escape",
        Modifiers::default(),
    );
    assert_eq!(w.focus, Some(w.id(&row(&secret))));
}
