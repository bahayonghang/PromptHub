use super::*;
use nsh_core::{LiveRegion, time::Clock};
use prompthub_core::commands::{
    prompt::{prompt_counts, prompt_create, prompt_get, prompt_restore_at},
    security::{security_lock, security_set_master_password, security_unlock},
};
use prompthub_core::services::prompt::PromptCreate;
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};

fn workbench_window(state: Arc<AppState>, query: SearchQuery) -> Window {
    let env = nsh_core::element::Environment {
        os: nsh_core::platform::Os::Windows,
        idiom: nsh_core::platform::Idiom::Desktop,
        reduce_motion: true,
        screen_reader: true,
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

#[test]
fn clean_editor_move_to_trash_shows_polite_undo_toast_and_keyboard_undo_restores_focus() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 5);
    let mut w = workbench_window(state.state.clone(), by_title());
    let row = |i: usize| format!("prompt-row-{}", ids[i]);

    w.invoke(&row(2));
    w.until(|w| w.find("editor-body").is_some());
    w.press("editor-delete");
    assert!(w.find("editor-confirm").is_none());
    w.until(|w| {
        w.find("editor-body").is_none()
            && w.find(&row(2)).is_none()
            && w.find("undo-toast").is_some()
            && w.label("filter-trash") == "Trash · 1"
    });
    assert_eq!(prompt_counts(&state).unwrap().trash, 1);

    let toast = &w.nodes[&w.id("undo-toast")].accessibility;
    assert_eq!(toast.role, AccessibilityRole::Status);
    assert_eq!(toast.live_region, LiveRegion::Polite);
    assert!(w.text[&w.id("undo-toast-message")].contains("Atlas 02"));

    // Toast is non-blocking: Library controls stay interactive while visible.
    w.press("batch-toggle");
    assert!(w.find("batch-count").is_some());
    w.press("batch-toggle");

    // Focus Undo before activating it; disabling during async restore must not drop focus return.
    focus(&mut w, "undo-toast-action");
    w.press("undo-toast-action");
    w.until(|w| {
        w.find("undo-toast").is_none()
            && w.find(&row(2)).is_some()
            && w.label("filter-trash") == "Trash · 0"
    });
    assert_eq!(
        w.focus,
        Some(w.id(&row(2))),
        "focus was {:?} (row2={}, row3={}, node_test_id={:?})",
        w.focus,
        w.id(&row(2)),
        w.id(&row(3)),
        w.focus
            .and_then(|id| w.nodes.get(&id).and_then(|p| p.test_id.clone()))
    );
    assert_eq!(prompt_counts(&state).unwrap().trash, 0);
    assert!(prompt_get(ids[2].clone(), &state).is_ok());

    // Close dismisses toast without restoring.
    w.invoke(&row(1));
    w.until(|w| w.find("editor-body").is_some());
    w.press("editor-delete");
    w.until(|w| w.find("undo-toast").is_some() && w.label("filter-trash") == "Trash · 1");
    focus(&mut w, "undo-toast-close");
    w.press("undo-toast-close");
    assert!(w.find("undo-toast").is_none());
    assert_eq!(prompt_counts(&state).unwrap().trash, 1);
}

#[test]
fn dirty_editor_move_to_trash_requires_discard_confirmation_and_uses_committed_title() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let created = prompt_create(
        PromptCreate {
            title: "Original".into(),
            user_prompt: "Initial body".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let mut w = workbench_window(state.state.clone(), by_title());
    let row = format!("prompt-row-{}", created.id);

    w.invoke(&row);
    w.until(|w| w.find("editor-title").is_some());
    w.type_text("editor-title", "Unsaved draft", 1);
    w.press("editor-delete");

    let confirm = w.id("editor-confirm");
    assert_eq!(
        w.nodes[&confirm].accessibility.role,
        AccessibilityRole::AlertDialog
    );
    assert!(w.find("editor-confirm-save").is_none());
    assert!(w.find("editor-discard").is_none());
    assert_eq!(w.label("editor-cancel"), "Keep editing");
    assert_eq!(
        w.label("editor-confirm-delete"),
        "Discard and move to Trash"
    );

    w.press("editor-cancel");
    assert!(w.find("editor-confirm").is_none());
    assert!(prompt_get(created.id.clone(), &state).is_ok());

    // Re-opening Move to Trash still requires confirmation, proving Keep editing kept the draft.
    w.press("editor-delete");
    assert!(w.find("editor-confirm").is_some());
    w.press("editor-confirm-delete");
    w.until(|w| {
        w.find("editor-body").is_none()
            && w.find("undo-toast").is_some()
            && w.label("filter-trash") == "Trash · 1"
    });
    let message = &w.text[&w.id("undo-toast-message")];
    assert!(message.contains("Original"), "{message}");
    assert!(!message.contains("Unsaved draft"), "{message}");
    assert_eq!(
        prompt_get(created.id, &state).unwrap_err().code_str(),
        "NOT_FOUND"
    );
}

#[test]
fn duplicate_then_trash_undo_restores_only_the_duplicate() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let source = prompt_create(
        PromptCreate {
            title: "Source".into(),
            user_prompt: "Keep me".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let mut w = workbench_window(state.state.clone(), by_title());
    let row = format!("prompt-row-{}", source.id);

    w.invoke(&row);
    w.until(|w| w.find("editor-title").is_some());
    w.press("editor-duplicate");
    w.type_text("editor-duplicate-input", "Source Copy", 1);
    w.press("editor-confirm-duplicate");
    w.until(|w| w.text.get(&w.id("editor-title")).map(String::as_str) == Some("Source Copy"));
    let copy_id = fetch_page(by_title(), &state)
        .unwrap()
        .items
        .into_iter()
        .find(|item| item.title == "Source Copy")
        .unwrap()
        .id;

    w.press("editor-delete");
    assert!(w.find("editor-confirm").is_none());
    w.until(|w| {
        w.find("editor-body").is_none()
            && w.find("undo-toast").is_some()
            && w.label("filter-trash") == "Trash · 1"
    });
    assert!(w.text[&w.id("undo-toast-message")].contains("Source Copy"));
    assert!(prompt_get(source.id.clone(), &state).is_ok());
    assert_eq!(
        prompt_get(copy_id.clone(), &state).unwrap_err().code_str(),
        "NOT_FOUND"
    );

    w.press("undo-toast-action");
    w.until(|w| {
        w.find("undo-toast").is_none()
            && w.find(&format!("prompt-row-{copy_id}")).is_some()
            && w.label("filter-trash") == "Trash · 0"
    });
    assert!(prompt_get(source.id, &state).is_ok());
    assert!(prompt_get(copy_id, &state).is_ok());
    assert_eq!(fetch_page(by_title(), &state).unwrap().total, 2);
}

#[test]
fn commands_originated_editor_trash_shows_working_undo_toast_and_updates_counts() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let clock = Clock::manual(std::time::SystemTime::now());
    let _clock = clock.enter();
    let ids = seed(&state, 2);
    let mut w = workbench_window(state.state.clone(), by_title());

    w.command("mod+k");
    w.type_text("commands-input", "Atlas 00", 1);
    clock.advance_to(w.core.next_task_timer().expect("pending commands search"));
    w.render();
    let hit = format!("commands-prompt-{}", ids[0]);
    w.until(|w| w.find(&hit).is_some());
    w.press(&hit);
    w.until(|w| w.find("editor-body").is_some());

    w.press("editor-delete");
    assert!(w.find("editor-confirm").is_none());
    w.until(|w| w.find("editor-body").is_none() && w.find("undo-toast").is_some());
    assert!(w.text[&w.id("undo-toast-message")].contains("Atlas 00"));
    assert_eq!(prompt_counts(&state).unwrap().trash, 1);

    w.press("undo-toast-action");
    w.until(|w| w.find("undo-toast").is_none());
    assert_eq!(prompt_counts(&state).unwrap().trash, 0);
    assert!(prompt_get(ids[0].clone(), &state).is_ok());

    w.press("nav-back");
    w.until(|w| {
        w.find(&format!("prompt-row-{}", ids[0])).is_some()
            && w.label("filter-trash") == "Trash · 0"
    });
}

#[test]
fn undo_toast_auto_dismisses_replaces_and_clears_on_lock_and_immediate_unlock() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let key = "Test-Passphrase-93";
    security_set_master_password(key.into(), &state).unwrap();
    security_unlock(key.into(), &state).unwrap();
    let clock = Clock::manual(std::time::SystemTime::now());
    let _clock = clock.enter();
    let start = clock.now();
    let ids = seed(&state, 4);
    let secret = prompt_create(
        PromptCreate {
            title: "Secret target".into(),
            user_prompt: "protected".into(),
            is_private: Some(true),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let mut w = workbench_window(state.state.clone(), by_title());
    let row = |i: usize| format!("prompt-row-{}", ids[i]);

    // Trash A at t=0; still present at t=7s.
    w.invoke(&row(0));
    w.until(|w| w.find("editor-body").is_some());
    w.press("editor-delete");
    w.until(|w| w.find("undo-toast").is_some());
    assert!(w.text[&w.id("undo-toast-message")].contains("Atlas 00"));
    clock.advance_to(start + Duration::from_secs(7));
    w.render();
    assert!(w.find("undo-toast").is_some());

    // Trash B at t=7s; replaces A and stays visible past A's original 8s deadline.
    w.invoke(&row(1));
    w.until(|w| w.find("editor-body").is_some());
    w.press("editor-delete");
    w.until(|w| {
        w.find("undo-toast").is_some() && w.text[&w.id("undo-toast-message")].contains("Atlas 01")
    });
    clock.advance_to(start + Duration::from_secs(11));
    w.render();
    assert!(w.find("undo-toast").is_some());
    assert!(w.text[&w.id("undo-toast-message")].contains("Atlas 01"));

    // Advancing to B's 8s timer dismisses it.
    clock.advance_to(w.core.next_task_timer().expect("pending toast timer"));
    w.render();
    assert!(w.find("undo-toast").is_none());

    // Lock then immediate unlock clears an existing toast.
    w.invoke(&row(2));
    w.until(|w| w.find("editor-body").is_some());
    w.press("editor-delete");
    w.until(|w| w.find("undo-toast").is_some());
    security_lock(&state).unwrap();
    security_unlock(key.into(), &state).unwrap();
    w.until(|w| w.find("undo-toast").is_none());

    // Lock then immediate unlock during Trash completion never publishes a revoked toast.
    let secret_row = format!("prompt-row-{}", secret.id);
    w.until(|w| w.find(&secret_row).is_some());
    w.invoke(&secret_row);
    w.until(|w| w.find("editor-body").is_some());
    // Hold SQLite's write lock (allowing WAL reads for unlock) while Trash completes.
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let blocker = pool.get().unwrap();
    blocker.execute_batch("BEGIN IMMEDIATE;").unwrap();
    w.press("editor-delete");
    security_lock(&state).unwrap();
    security_unlock(key.into(), &state).unwrap();
    blocker.execute_batch("ROLLBACK;").unwrap();
    drop(blocker);
    w.until(|w| w.find("editor-body").is_none());
    assert!(w.find("undo-toast").is_none());
}

#[test]
fn active_library_batch_move_to_trash_shows_counts_reversible_note_and_updates_trash_count() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 5);
    let mut w = workbench_window(
        state.state.clone(),
        SearchQuery {
            limit: Some(2),
            ..by_title()
        },
    );
    let row = |i: usize| format!("prompt-row-{}", ids[i]);

    w.press("batch-toggle");
    w.invoke(&row(0));
    w.invoke(&row(1));
    w.press("page-next");
    w.until(|w| w.find(&row(2)).is_some());
    w.invoke(&row(2));
    assert_eq!(w.label("batch-count"), "Selected: 3 · Off page: 2");

    w.press("batch-delete");
    let dialog = w.id("organize-dialog");
    assert_eq!(
        w.nodes[&dialog].accessibility.role,
        AccessibilityRole::Dialog
    );
    assert_eq!(w.text[&w.id("organize-count")], "Selected: 3 · Off page: 2");
    assert_eq!(
        w.text[&w.id("organize-note")],
        "Selected prompts will move to Trash and can be restored later."
    );
    assert_eq!(w.label("organize-confirm"), "Move to Trash");

    w.press("organize-confirm");
    w.until(|w| {
        w.find("organize-dialog").is_none() && w.label("filter-trash") == "Trash · 3" && w.settled()
    });
    assert_eq!(prompt_counts(&state).unwrap().trash, 3);
    assert_eq!(fetch_page(by_title(), &state).unwrap().total, 2);
}

#[test]
fn undo_toast_restore_failure_shows_error_and_allows_retry() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 1);
    let mut w = workbench_window(state.state.clone(), by_title());
    let row = format!("prompt-row-{}", ids[0]);

    w.invoke(&row);
    w.until(|w| w.find("editor-body").is_some());
    w.press("editor-delete");
    w.until(|w| w.find("undo-toast").is_some() && w.label("filter-trash") == "Trash · 1");

    // Force a transient UPDATE failure on the pooled SQLite connection.
    let pool = state.pool.lock().unwrap().clone().unwrap();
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
    w.press("undo-toast-action");
    drop(held);
    w.until(|w| {
        w.find("undo-toast").is_some()
            && w.text[&w.id("undo-toast-message")] == "Couldn’t restore prompt. Try again."
            && !w.nodes[&w.id("undo-toast-action")]
                .accessibility
                .state
                .disabled
    });
    assert_eq!(prompt_counts(&state).unwrap().trash, 1);

    // Clear the authorizer and confirm retry succeeds.
    let mut held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    for conn in &held {
        conn.authorizer(None::<fn(AuthContext<'_>) -> Authorization>);
    }
    held.clear();
    w.press("undo-toast-action");
    w.until(|w| {
        w.find("undo-toast").is_none()
            && w.find(&row).is_some()
            && w.label("filter-trash") == "Trash · 0"
    });
    assert!(
        prompt_restore_at(
            ids[0].clone(),
            state.authorization_snapshot().unwrap(),
            &state
        )
        .is_err()
    );
}
