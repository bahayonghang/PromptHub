use super::*;
use nsh_core::time::Clock;
use prompthub_core::commands::{
    folder::{folder_change_at, folder_create, folder_list},
    prompt::{
        prompt_create, prompt_get, prompt_trash_at, prompt_trash_get_at, prompt_trash_search,
    },
    security::{security_lock, security_set_master_password, security_unlock},
};
use prompthub_core::models::TrashSearchQuery;
use prompthub_core::services::{
    folder::{CreateFolderInput, FolderChange},
    prompt::PromptCreate,
};

fn frame(w: &Window, name: &str) -> Bounds<Points> {
    let measured = w.core.measure(w.id(name)).unwrap();
    Bounds::new(measured.page, measured.frame.size)
}

fn workbench_window(state: Arc<AppState>, query: SearchQuery) -> Window {
    let env = nsh_core::element::Environment {
        os: nsh_core::platform::Os::Windows,
        idiom: nsh_core::platform::Idiom::Desktop,
        ..Default::default()
    };
    Window::with_context(
        state,
        query,
        EngineContext::default()
            .with(commands::Workbench(env))
            .with(commands::WatchAccess),
    )
}

fn create_and_trash(state: &Arc<AppState>, input: PromptCreate) -> String {
    let created = prompt_create(input, state).unwrap();
    prompt_trash_at(
        created.id.clone(),
        state.authorization_snapshot().unwrap(),
        state,
    )
    .unwrap();
    created.id
}

fn set_deleted_at(state: &Arc<AppState>, id: &str, millis: i64) {
    let conn = state.pool.lock().unwrap().clone().unwrap().get().unwrap();
    conn.execute(
        "UPDATE prompts SET deleted_at = ?1 WHERE id = ?2",
        rusqlite::params![millis, id],
    )
    .unwrap();
}

fn trash_ids(state: &Arc<AppState>) -> Vec<String> {
    prompt_trash_search(TrashSearchQuery::default(), state)
        .unwrap()
        .items
        .into_iter()
        .map(|item| item.id)
        .collect()
}

fn has_text(w: &Window, needle: &str) -> bool {
    w.text.values().any(|value| value.contains(needle))
        || w.nodes.values().any(|props| {
            props
                .accessibility
                .label
                .as_deref()
                .is_some_and(|label| label.contains(needle))
        })
}

fn space_key(w: &mut Window, name: &str) {
    let mut key = KeyEvent::default();
    key.key = " ".into();
    key.default_prevented = true;
    assert!(
        w.core
            .component_event(w.id(name), EventKind::KeyDown, &EventPayload::Key(key))
    );
    w.render();
}

fn key_with_mod(w: &mut Window, name: &str, key: &'static str, ctrl: bool, shift: bool) {
    let mut event = KeyEvent::default();
    event.key = key.into();
    event.modifiers = nsh_core::keymap::Modifiers {
        ctrl: ctrl && !cfg!(target_os = "macos"),
        cmd: ctrl && cfg!(target_os = "macos"),
        shift,
        ..Default::default()
    };
    event.default_prevented = true;
    w.core
        .component_event(w.id(name), EventKind::KeyDown, &EventPayload::Key(event));
    w.render();
}

fn enter_key(w: &mut Window, name: &str) {
    key_with_mod(w, name, "Enter", false, false);
}

#[test]
fn trash_scope_transitions_clear_checks_drop_late_reads_and_never_combine_with_ctrl() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap().state.clone();
    let folder = folder_create(
        CreateFolderInput {
            name: "Specs".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let active_a = prompt_create(
        PromptCreate {
            title: "Active A".into(),
            user_prompt: "a".into(),
            is_favorite: Some(true),
            folder_id: Some(folder.id.clone()),
            tags: Some(vec!["alpha".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;
    let active_b = prompt_create(
        PromptCreate {
            title: "Active B".into(),
            user_prompt: "b".into(),
            is_favorite: Some(true),
            folder_id: Some(folder.id.clone()),
            tags: Some(vec!["alpha".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;
    let trashed = create_and_trash(
        &state,
        PromptCreate {
            title: "Trashed One".into(),
            user_prompt: "t".into(),
            ..Default::default()
        },
    );

    let mut w = workbench_window(
        state.clone(),
        SearchQuery {
            limit: Some(1),
            ..by_title()
        },
    );
    w.until(|w| w.settled() && w.label("filter-trash") == "Trash · 1");

    // Directly below Favorites, aligned on the exact same left/right edges.
    let fav_frame = frame(&w, "filter-favorites");
    let trash_frame = frame(&w, "filter-trash");
    assert!(trash_frame.top() >= fav_frame.bottom());
    assert_eq!(trash_frame.left(), fav_frame.left());
    assert_eq!(trash_frame.right(), fav_frame.right());

    // Select a filter and check two IDs across pages (1 off-page).
    w.press("filter-favorites");
    w.until(|w| w.settled());
    w.press("batch-toggle");
    w.invoke(&format!("prompt-row-{active_a}"));
    w.press("page-next");
    w.until(|w| w.settled() && w.find(&format!("prompt-row-{active_b}")).is_some());
    w.invoke(&format!("prompt-row-{active_b}"));
    assert_eq!(w.label("batch-count"), "Selected: 2 · Off page: 1");

    // Hold DB pool connections so Trash read stays pending.
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();

    // Ctrl-click on Trash enters Trash exclusively, clears filters & checks immediately,
    // and keeps retained Active rows inert while pending.
    w.ctrl_press("filter-trash");
    assert!(w.nodes[&w.id("filter-trash")].accessibility.state.selected);
    assert!(
        !w.nodes[&w.id("filter-favorites")]
            .accessibility
            .state
            .selected
    );
    assert!(!w.nodes[&w.id("nav-library")].accessibility.state.selected);
    assert_eq!(w.label("batch-count"), "Selected: 0 · Off page: 0");
    assert_eq!(
        w.label("batch-notice"),
        "Search changed. Selection cleared."
    );
    // Retained Active row must stay inert during pending Trash read.
    w.invoke(&format!("prompt-row-{active_b}"));
    assert!(w.find("trash-detail-dialog").is_none());
    assert!(w.find("editor-dialog").is_none());
    assert_eq!(w.label("batch-count"), "Selected: 0 · Off page: 0");

    drop(held);
    w.until(|w| w.settled() && w.find(&format!("prompt-row-{trashed}")).is_some());
    assert!(w.find("scope-trash").is_some());
    assert!(w.find(&format!("prompt-row-{active_a}")).is_none());
    assert!(w.find(&format!("prompt-row-{active_b}")).is_none());

    // Clicking nav-library exits Trash back to Active Library.
    w.press("nav-library");
    w.until(|w| w.settled() && w.find(&format!("prompt-row-{active_a}")).is_some());
    assert!(!w.nodes[&w.id("filter-trash")].accessibility.state.selected);
    assert!(w.nodes[&w.id("nav-library")].accessibility.state.selected);

    // Re-enter Trash, then Ctrl-clicking a rail filter exits Trash instead of combining.
    w.press("filter-trash");
    w.until(|w| w.settled() && w.find(&format!("prompt-row-{trashed}")).is_some());
    w.ctrl_press("filter-favorites");
    w.until(|w| w.settled() && w.find(&format!("prompt-row-{active_a}")).is_some());
    assert!(!w.nodes[&w.id("filter-trash")].accessibility.state.selected);
    assert!(
        w.nodes[&w.id("filter-favorites")]
            .accessibility
            .state
            .selected
    );
    assert!(w.find(&format!("prompt-row-{trashed}")).is_none());

    // Plain click on folder from Trash also exits Trash.
    w.press("filter-trash");
    w.until(|w| w.settled() && w.find(&format!("prompt-row-{trashed}")).is_some());
    w.press(&format!("filter-folder-{}", folder.id));
    w.until(|w| w.settled() && w.find(&format!("prompt-row-{active_a}")).is_some());
    assert!(!w.nodes[&w.id("filter-trash")].accessibility.state.selected);
    assert!(
        w.nodes[&w.id(&format!("filter-folder-{}", folder.id))]
            .accessibility
            .state
            .selected
    );
}

#[test]
fn trash_substring_search_sort_and_zero_match_empty_trash_button() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap().state.clone();
    let password = "synthetic trash password";
    security_set_master_password(password.into(), &state).unwrap();

    let id_double = create_and_trash(
        &state,
        PromptCreate {
            title: "Alpha  Beta".into(),
            user_prompt: "double space".into(),
            ..Default::default()
        },
    );
    let id_single = create_and_trash(
        &state,
        PromptCreate {
            title: "Alpha Beta".into(),
            user_prompt: "single space".into(),
            ..Default::default()
        },
    );
    let id_unicode = create_and_trash(
        &state,
        PromptCreate {
            title: "跨语言 笔记".into(),
            user_prompt: "unicode".into(),
            ..Default::default()
        },
    );
    let id_locked = create_and_trash(
        &state,
        PromptCreate {
            title: "Secret Public Title".into(),
            description: Some("secret-trash-desc".into()),
            user_prompt: "secret body".into(),
            is_private: Some(true),
            ..Default::default()
        },
    );
    set_deleted_at(&state, &id_single, 1_700_000_001_000);
    set_deleted_at(&state, &id_double, 1_700_000_002_000);
    set_deleted_at(&state, &id_unicode, 1_700_000_003_000);
    set_deleted_at(&state, &id_locked, 1_700_000_004_000);
    security_lock(&state).unwrap();

    let clock = Clock::manual(std::time::SystemTime::now());
    let _clock = clock.enter();
    let mut w = workbench_window(state.clone(), by_title());
    w.until(|w| w.settled() && w.label("filter-trash") == "Trash · 4");

    w.press("filter-trash");
    w.until(|w| w.settled() && w.find("scope-trash").is_some());
    assert!(w.nodes[&w.id("sort-deleted")].accessibility.state.selected);
    assert!(w.label("sort-deleted").contains("Descending"));
    assert_eq!(
        w.titles("prompt-row-"),
        vec![&id_locked, &id_unicode, &id_double, &id_single]
    );

    // Reverse Deleted date sort -> Ascending.
    w.press("sort-deleted");
    w.until(|w| w.settled() && w.label("sort-deleted").contains("Ascending"));
    assert_eq!(
        w.titles("prompt-row-"),
        vec![&id_single, &id_double, &id_unicode, &id_locked]
    );

    // Title sort -> Ascending, then Descending.
    w.press("sort-title");
    w.until(|w| w.settled() && w.nodes[&w.id("sort-title")].accessibility.state.selected);
    assert!(w.label("sort-title").contains("Ascending"));
    assert_eq!(
        w.titles("prompt-row-"),
        vec![&id_double, &id_single, &id_locked, &id_unicode]
    );
    w.press("sort-title");
    w.until(|w| w.settled() && w.label("sort-title").contains("Descending"));
    assert_eq!(
        w.titles("prompt-row-"),
        vec![&id_unicode, &id_locked, &id_single, &id_double]
    );

    // Non-FTS substring search preserves double space.
    w.type_text("search-input", "alpha  beta", 1);
    clock.advance_to(w.core.next_task_timer().unwrap());
    w.render();
    w.until(|w| w.settled() && w.find("scope-total").is_some());
    assert_eq!(w.titles("prompt-row-"), vec![&id_double]);
    assert_eq!(w.text[&w.id("scope-total")], "· 1");
    assert!(w.find("trash-empty-button").is_some());
    assert!(
        !w.nodes[&w.id("trash-empty-button")]
            .accessibility
            .state
            .disabled
    );

    // Unicode substring search works.
    w.type_text("search-input", "跨语言", 2);
    clock.advance_to(w.core.next_task_timer().unwrap());
    w.render();
    w.until(|w| w.settled() && w.titles("prompt-row-") == vec![id_unicode.as_str()]);

    // Locked private description is never matched by Trash substring search.
    w.type_text("search-input", "secret-trash-desc", 3);
    clock.advance_to(w.core.next_task_timer().unwrap());
    w.render();
    w.until(|w| w.settled() && w.text[&w.id("scope-total")] == "· 0");
    assert_eq!(
        w.text[&w.id("search-results")],
        "No matching prompts in Trash"
    );
    assert!(w.find("library-scope").is_some());
    assert!(w.find("trash-empty-button").is_some());
    assert!(
        !w.nodes[&w.id("trash-empty-button")]
            .accessibility
            .state
            .disabled
    );
    assert_eq!(
        w.nodes
            .values()
            .filter(|props| props.test_id.as_deref() == Some("search-reset"))
            .count(),
        1
    );
    assert!(!frame(&w, "search-reset").is_contained_within(&frame(&w, "library-scope")));

    // search-reset stays in Trash and restores default Deleted date descending order.
    w.press("search-reset");
    w.until(|w| w.settled() && w.find(&format!("prompt-row-{id_locked}")).is_some());
    assert!(w.find("scope-trash").is_some());
    assert!(w.nodes[&w.id("sort-deleted")].accessibility.state.selected);
    assert!(w.label("sort-deleted").contains("Descending"));
}

#[test]
fn trash_list_and_grid_normal_vs_multiselect_activation() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap().state.clone();
    let id = create_and_trash(
        &state,
        PromptCreate {
            title: "Inspect Me".into(),
            description: Some("Public summary".into()),
            user_prompt: "body".into(),
            ..Default::default()
        },
    );

    let mut w = workbench_window(state.clone(), by_title());
    w.press("filter-trash");
    w.until(|w| w.settled() && w.find(&format!("prompt-row-{id}")).is_some());

    for (layout_btn, prefix) in [
        ("layout-list", "prompt-row"),
        ("layout-grid", "prompt-card"),
    ] {
        w.press(layout_btn);
        let row_id = format!("{prefix}-{id}");
        w.until(|w| w.find(&row_id).is_some());
        assert!(w.find(&format!("prompt-favorite-{id}")).is_none());
        assert!(w.find(&format!("prompt-copy-{id}")).is_none());
        assert!(
            w.label(&format!("prompt-reading-{id}"))
                .contains("Deleted:")
        );

        // f and mod+enter are disabled in Trash.
        key_with_mod(&mut w, &row_id, "f", false, false);
        key_with_mod(&mut w, &row_id, "Enter", true, false);
        assert!(w.find("trash-detail-dialog").is_none());
        assert!(w.find("editor-dialog").is_none());

        // Normal body click / invoke opens read-only detail (never editor).
        w.invoke(&row_id);
        w.until(|w| w.find("trash-detail-title").is_some());
        assert!(w.find("editor-dialog").is_none());
        w.press("trash-detail-close");
        w.until(|w| w.find("trash-detail-dialog").is_none());

        // Enter also opens read-only detail.
        enter_key(&mut w, &row_id);
        w.until(|w| w.find("trash-detail-title").is_some());
        w.press("trash-detail-close");
        w.until(|w| w.find("trash-detail-dialog").is_none());

        // Multi-select mode: invoke, press, Enter, and Space toggle membership ONLY.
        w.press("batch-toggle");
        w.invoke(&row_id);
        assert!(w.find("trash-detail-dialog").is_none());
        assert_eq!(w.label("batch-count"), "Selected: 1 · Off page: 0");
        enter_key(&mut w, &row_id);
        assert!(w.find("trash-detail-dialog").is_none());
        assert_eq!(w.label("batch-count"), "Selected: 0 · Off page: 0");
        space_key(&mut w, &row_id);
        assert!(w.find("trash-detail-dialog").is_none());
        assert_eq!(w.label("batch-count"), "Selected: 1 · Off page: 0");
        w.press("batch-toggle");
    }
}

#[test]
fn trash_detail_shows_folder_status_locked_redaction_and_revokes_on_lock_unlock() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap().state.clone();
    let password = "synthetic detail password";
    security_set_master_password(password.into(), &state).unwrap();

    let kept_folder = folder_create(
        CreateFolderInput {
            name: "Surviving Folder".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let removed_folder = folder_create(
        CreateFolderInput {
            name: "Deleted Folder".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();

    let id_in_folder = create_and_trash(
        &state,
        PromptCreate {
            title: "In Folder".into(),
            description: Some("Visible description".into()),
            system_prompt: Some("Visible system".into()),
            user_prompt: "Visible user".into(),
            folder_id: Some(kept_folder.id.clone()),
            ..Default::default()
        },
    );
    let id_orphan = create_and_trash(
        &state,
        PromptCreate {
            title: "Orphaned".into(),
            user_prompt: "No folder prompt".into(),
            folder_id: Some(removed_folder.id.clone()),
            ..Default::default()
        },
    );
    let folders = folder_list(&state).unwrap();
    folder_change_at(
        &folders,
        FolderChange::Delete(removed_folder.id),
        state.authorization_snapshot().unwrap(),
        &state,
    )
    .unwrap();

    let id_private = create_and_trash(
        &state,
        PromptCreate {
            title: "Private Trashed".into(),
            description: Some("TOP-SECRET-DESC".into()),
            system_prompt: Some("TOP-SECRET-SYS".into()),
            user_prompt: "TOP-SECRET-USER".into(),
            is_private: Some(true),
            ..Default::default()
        },
    );

    let mut w = workbench_window(state.clone(), by_title());
    w.press("filter-trash");
    w.until(|w| w.settled() && w.find(&format!("prompt-row-{id_in_folder}")).is_some());

    // Surviving folder name and read-only content.
    w.invoke(&format!("prompt-row-{id_in_folder}"));
    w.until(|w| w.find("trash-detail-folder").is_some());
    assert!(w.text[&w.id("trash-detail-folder")].contains("Surviving Folder"));
    assert!(has_text(&w, "Visible description"));
    assert!(has_text(&w, "Visible system"));
    assert!(has_text(&w, "Visible user"));
    w.press("trash-detail-close");

    // Deleted folder shows "No folder".
    w.invoke(&format!("prompt-row-{id_orphan}"));
    w.until(|w| w.find("trash-detail-folder").is_some());
    assert!(w.text[&w.id("trash-detail-folder")].contains("No folder"));
    w.press("trash-detail-close");

    // Lock and inspect private prompt -> redacted, Restore & Permanent Delete disabled.
    security_lock(&state).unwrap();
    w.until(|w| w.settled() && w.find(&format!("prompt-locked-{id_private}")).is_some());
    w.invoke(&format!("prompt-row-{id_private}"));
    w.until(|w| w.find("trash-detail-locked").is_some());
    assert!(!has_text(&w, "TOP-SECRET-DESC"));
    assert!(!has_text(&w, "TOP-SECRET-SYS"));
    assert!(!has_text(&w, "TOP-SECRET-USER"));
    assert!(
        w.nodes[&w.id("trash-detail-restore")]
            .accessibility
            .state
            .disabled
    );
    assert!(
        w.nodes[&w.id("trash-detail-delete")]
            .accessibility
            .state
            .disabled
    );
    w.press("trash-detail-close");

    // Unlock, open detail, then lock and immediately unlock -> detail dialog revoked!
    security_unlock(password.into(), &state).unwrap();
    w.until(|w| {
        w.settled()
            && w.find(&format!("prompt-row-{id_private}")).is_some()
            && w.find(&format!("prompt-locked-{id_private}")).is_none()
    });
    w.invoke(&format!("prompt-row-{id_private}"));
    w.until(|w| w.find("trash-detail-metadata").is_some() && has_text(w, "TOP-SECRET-USER"));
    security_lock(&state).unwrap();
    security_unlock(password.into(), &state).unwrap();
    w.until(|w| w.find("trash-detail-dialog").is_none());
}

#[test]
fn trash_restore_single_permanent_delete_and_batch_with_off_page() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap().state.clone();

    let id_restore = create_and_trash(
        &state,
        PromptCreate {
            title: "A Restore Me".into(),
            user_prompt: "r".into(),
            ..Default::default()
        },
    );
    let id_single_del = create_and_trash(
        &state,
        PromptCreate {
            title: "B Delete Me".into(),
            user_prompt: "d".into(),
            ..Default::default()
        },
    );
    let id_batch_r1 = create_and_trash(
        &state,
        PromptCreate {
            title: "C Batch Restore 1".into(),
            user_prompt: "br1".into(),
            ..Default::default()
        },
    );
    let id_batch_r2 = create_and_trash(
        &state,
        PromptCreate {
            title: "D Batch Restore 2".into(),
            user_prompt: "br2".into(),
            ..Default::default()
        },
    );
    let id_batch_d1 = create_and_trash(
        &state,
        PromptCreate {
            title: "E Batch Delete 1".into(),
            user_prompt: "bd1".into(),
            ..Default::default()
        },
    );
    let id_batch_d2 = create_and_trash(
        &state,
        PromptCreate {
            title: "F Batch Delete 2".into(),
            user_prompt: "bd2".into(),
            ..Default::default()
        },
    );

    let mut w = workbench_window(
        state.clone(),
        SearchQuery {
            limit: Some(1),
            ..by_title()
        },
    );
    w.press("filter-trash");
    w.until(|w| w.settled() && w.find("sort-title").is_some());
    w.press("sort-title");
    w.until(|w| w.settled() && w.find(&format!("prompt-row-{id_restore}")).is_some());

    // Single Restore from detail dialog.
    w.invoke(&format!("prompt-row-{id_restore}"));
    w.until(|w| {
        w.find("trash-detail-restore").is_some()
            && !w.nodes[&w.id("trash-detail-restore")]
                .accessibility
                .state
                .disabled
    });
    w.press("trash-detail-restore");
    w.until(|w| w.find("trash-detail-dialog").is_none() && w.label("filter-trash") == "Trash · 5");
    assert!(prompt_get(id_restore.clone(), &state).is_ok());

    // Single Permanent Delete with high-friction AlertDialog.
    w.invoke(&format!("prompt-row-{id_single_del}"));
    w.until(|w| {
        w.find("trash-detail-delete").is_some()
            && !w.nodes[&w.id("trash-detail-delete")]
                .accessibility
                .state
                .disabled
    });
    let delete_btn = w.id("trash-detail-delete");
    w.press("trash-detail-delete");
    assert_eq!(
        w.nodes[&w.id("trash-confirm-dialog")].accessibility.role,
        AccessibilityRole::AlertDialog
    );
    assert_eq!(w.focus, Some(w.id("trash-confirm-cancel")));
    assert!(w.text[&w.id("trash-confirm-body")].contains("revision history"));
    w.press("trash-confirm-cancel");
    assert!(w.find("trash-confirm-dialog").is_none());
    assert_eq!(w.focus, Some(delete_btn));
    assert!(
        prompt_trash_get_at(
            id_single_del.clone(),
            state.authorization_snapshot().unwrap(),
            &state
        )
        .is_ok()
    );

    w.press("trash-detail-delete");
    w.press("trash-confirm-submit");
    w.until(|w| {
        w.find("trash-confirm-dialog").is_none()
            && w.find("trash-detail-dialog").is_none()
            && w.label("filter-trash") == "Trash · 4"
    });
    assert!(
        prompt_trash_get_at(
            id_single_del,
            state.authorization_snapshot().unwrap(),
            &state
        )
        .is_err()
    );

    // Batch toolbar in Trash shows Restore & Permanent Delete only.
    w.press("batch-toggle");
    assert!(w.find("batch-restore").is_some());
    assert!(w.find("batch-delete-permanent").is_some());
    for absent in ["batch-move", "batch-add", "batch-classify", "batch-delete"] {
        assert!(w.find(absent).is_none(), "{absent}");
    }

    // Check 2 items across pages (1 off-page) and batch Restore.
    w.until(|w| w.find(&format!("prompt-row-{id_batch_r1}")).is_some());
    w.invoke(&format!("prompt-row-{id_batch_r1}"));
    w.press("page-next");
    w.until(|w| w.settled() && w.find(&format!("prompt-row-{id_batch_r2}")).is_some());
    w.invoke(&format!("prompt-row-{id_batch_r2}"));
    assert_eq!(w.label("batch-count"), "Selected: 2 · Off page: 1");
    w.press("batch-restore");
    w.until(|w| w.label("filter-trash") == "Trash · 2" && w.settled());
    assert!(prompt_get(id_batch_r1, &state).is_ok());
    assert!(prompt_get(id_batch_r2, &state).is_ok());

    // Check remaining 2 items across pages (1 off-page) and batch Permanent Delete.
    // Restoring from page 2 keeps offset at the last valid page (d2); move back to page 1.
    w.press("page-previous");
    w.until(|w| w.settled() && w.find(&format!("prompt-row-{id_batch_d1}")).is_some());
    w.invoke(&format!("prompt-row-{id_batch_d1}"));
    w.press("page-next");
    w.until(|w| w.settled() && w.find(&format!("prompt-row-{id_batch_d2}")).is_some());
    w.invoke(&format!("prompt-row-{id_batch_d2}"));
    assert_eq!(w.label("batch-count"), "Selected: 2 · Off page: 1");
    w.press("batch-delete-permanent");
    assert_eq!(
        w.nodes[&w.id("organize-dialog")].accessibility.role,
        AccessibilityRole::AlertDialog
    );
    assert_eq!(w.focus, Some(w.id("organize-cancel")));
    assert_eq!(w.text[&w.id("organize-count")], "Selected: 2 · Off page: 1");
    assert!(w.text[&w.id("organize-warning")].contains("2"));
    assert!(w.text[&w.id("organize-warning")].contains("revision history"));
    w.press("organize-confirm");
    w.until(|w| {
        w.find("organize-dialog").is_none()
            && w.label("filter-trash") == "Trash · 0"
            && w.text[&w.id("search-results")] == "Trash is empty"
    });
    assert!(trash_ids(&state).is_empty());
    assert!(w.find("trash-empty-button").is_none());
}

#[test]
fn empty_trash_uses_global_count_and_blocks_hidden_locked_private_prompt() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap().state.clone();
    let password = "synthetic empty trash password";
    security_set_master_password(password.into(), &state).unwrap();

    create_and_trash(
        &state,
        PromptCreate {
            title: "Match Item".into(),
            user_prompt: "m".into(),
            ..Default::default()
        },
    );
    create_and_trash(
        &state,
        PromptCreate {
            title: "Other Item".into(),
            user_prompt: "o".into(),
            ..Default::default()
        },
    );
    let id_private = create_and_trash(
        &state,
        PromptCreate {
            title: "Hidden Private".into(),
            user_prompt: "p".into(),
            is_private: Some(true),
            ..Default::default()
        },
    );
    security_lock(&state).unwrap();

    let clock = Clock::manual(std::time::SystemTime::now());
    let _clock = clock.enter();
    let mut w = workbench_window(state.clone(), by_title());
    w.press("filter-trash");
    w.until(|w| {
        w.settled()
            && w.label("filter-trash") == "Trash · 3"
            && w.find(&format!("prompt-locked-{id_private}")).is_some()
    });

    // Filter to 1 matching item; Empty Trash must still show global count 3.
    w.type_text("search-input", "Match Item", 1);
    clock.advance_to(w.core.next_task_timer().unwrap());
    w.render();
    w.until(|w| w.settled() && w.text[&w.id("scope-total")] == "· 1");
    w.press("trash-empty-button");
    assert_eq!(
        w.nodes[&w.id("trash-confirm-dialog")].accessibility.role,
        AccessibilityRole::AlertDialog
    );
    assert_eq!(w.focus, Some(w.id("trash-confirm-cancel")));
    assert!(w.text[&w.id("trash-confirm-body")].contains("3"));
    assert!(w.text[&w.id("trash-confirm-body")].contains("revision history"));

    // Submitting while locked refuses with unlock guidance and deletes 0 rows.
    w.press("trash-confirm-submit");
    w.until(|w| {
        w.find("trash-confirm-status").is_some()
            && !w.nodes[&w.id("trash-confirm-submit")]
                .accessibility
                .state
                .disabled
    });
    assert!(w.text[&w.id("trash-confirm-status")].contains("Unlock"));
    assert!(w.find("trash-confirm-dialog").is_some());
    assert_eq!(trash_ids(&state).len(), 3);
    w.press("trash-confirm-cancel");

    // Clear the filter, unlock, wait for the authorization refresh to publish the
    // unlocked projection, then filter to zero matches and Empty Trash using global count 3.
    w.press("search-clear");
    w.until(|w| w.settled() && w.find(&format!("prompt-locked-{id_private}")).is_some());
    security_unlock(password.into(), &state).unwrap();
    w.until(|w| w.settled() && w.find(&format!("prompt-private-{id_private}")).is_some());
    w.until(|w| w.label("filter-trash") == "Trash · 3");
    w.type_text("search-input", "zero-matches-here", 2);
    clock.advance_to(w.core.next_task_timer().unwrap());
    w.render();
    w.until(|w| w.settled() && w.text[&w.id("scope-total")] == "· 0");
    assert!(w.find("trash-empty-button").is_some());
    w.press("trash-empty-button");
    assert!(w.text[&w.id("trash-confirm-body")].contains("3"));
    w.press("trash-confirm-submit");
    w.until(|w| {
        w.find("trash-confirm-dialog").is_none()
            && w.label("filter-trash") == "Trash · 0"
            && w.text[&w.id("search-results")] == "Trash is empty"
    });
    assert!(trash_ids(&state).is_empty());
    // No New prompt button in empty Trash view.
    assert!(w.nodes.values().all(|props| {
        props.test_id.as_deref() != Some("prompt-new")
            || frame(&w, "prompt-new").is_contained_within(&frame(&w, "workbench-rail"))
    }));
}

#[test]
fn compact_icon_rail_exposes_trash_with_name_and_tooltip() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap().state.clone();
    create_and_trash(
        &state,
        PromptCreate {
            title: "Rail Trash".into(),
            user_prompt: "t".into(),
            ..Default::default()
        },
    );
    let mut w = workbench_window(state, by_title());
    w.core.set_viewport(size(px(720.), px(600.)));
    w.render();
    w.until(|w| w.settled() && w.label("filter-trash") == "Trash · 1");
    let rail = frame(&w, "workbench-rail");
    let trash = frame(&w, "filter-trash");
    let fav = frame(&w, "filter-favorites");
    assert!(rail.size.width <= px(56.));
    assert!(trash.is_contained_within(&rail));
    assert!(trash.top() >= fav.bottom());
    w.core
        .set_input_modality(nsh_core::platform::InputModality::Keyboard);
    w.core
        .set_states(w.id("filter-trash"), nsh_core::tailwind::state::FOCUSED);
    w.render();
    assert!(w.text.values().any(|s| s == "Trash · 1"));
    w.core.set_states(w.id("filter-trash"), 0);
    w.render();
}
