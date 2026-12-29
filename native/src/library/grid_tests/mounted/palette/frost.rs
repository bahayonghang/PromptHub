use super::*;
use gpui_renderer_d3d11::frost::requested;
use nsh_core::tailwind::state::FOCUSED;
use prompthub_core::commands::settings::settings_update;

fn mounted(state: Arc<AppState>) -> (Window, tokio::sync::watch::Sender<bool>) {
    let (effects, receiver) = tokio::sync::watch::channel(true);
    let context = desktop(nsh_core::platform::Os::Windows)
        .with(WatchAccess)
        .with(receiver);
    (
        Window::with_context(state, SearchQuery::default(), context),
        effects,
    )
}

// Count the full-window translucent fills actually sent to the adapter.
// The renderer probe alone cannot detect an extra ordinary dimming layer.
fn single_scrim(w: &Window) -> NodeId {
    let masks: Vec<_> = w
        .fills
        .iter()
        .filter_map(|(&id, fill)| (1..255).contains(&(fill & 255)).then_some(id))
        .filter(|id| {
            w.core
                .measure(*id)
                .is_some_and(|b| b.frame.size.width.0 >= 720. && b.frame.size.height.0 >= 600.)
        })
        .collect();
    assert_eq!(masks.len(), 1);
    masks[0]
}

#[test]
fn frost_returns_through_window_and_palette_to_the_same_dirty_field() {
    let _guard = crate::window::frost::FROST_TEST.lock().unwrap();
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    settings_update(&serde_json::json!({"closeAction":"ask"}), &state).unwrap();
    let (mut window, effects) = mounted(state.state.clone());
    window.command("mod+n");
    window.until(|w| w.find("editor-title").is_some());
    window.type_text("editor-title", "Unfinished", 1);
    window.type_text("editor-message-0", "Keep this draft", 1);
    let title = window.id("editor-title");
    let body = window.id("editor-message-0");
    window
        .core
        .component_event(body, EventKind::Focus, &EventPayload::None);
    window.render();
    assert!(window.binding("tab", false).is_some());
    window.core.set_states(title, FOCUSED);
    window.render();
    assert!(requested());
    let editor_mask = single_scrim(&window);
    window.command("mod+k");
    let search = window.id("palette-input");
    // Even before the platform's blur arrives, no underlying field can
    // intercept the adapter's native Tab traversal in the new dialog.
    assert!(window.binding("tab", false).is_none());
    assert!(window.binding("shift+tab", false).is_none());
    assert_eq!(window.focus, Some(search));
    assert!(requested(), "the command palette must take the lease");
    let palette_mask = single_scrim(&window);
    assert_ne!(editor_mask, palette_mask);
    window.core.set_states(title, 0);
    window.core.set_states(search, FOCUSED);
    window.render();
    window.type_text("palette-input", "filter", 1);
    window.compose(true);
    assert!(window.binding("escape", false).is_none());
    window.press("editor-close");
    window.press("palette-close");
    assert!(window.find("command-palette").is_some());
    assert!(window.find("editor-confirm").is_none());
    window.compose(false);
    window.request_close();
    let cancel = window.id("window-cancel");
    assert_eq!(window.focus, Some(cancel));
    assert!(requested(), "the close decision must take the lease");
    assert!(window.binding("mod+s", false).is_none());
    assert!(window.binding("enter", false).is_none());
    let ask_mask = single_scrim(&window);
    assert_ne!(ask_mask, palette_mask);
    window.core.set_states(search, 0);
    window.core.set_states(cancel, FOCUSED);
    window.render();
    window.press("palette-view");
    assert!(window.find("editor-confirm").is_none());
    assert!(window.find("command-palette").is_some());
    for enabled in [false, true] {
        effects.send(enabled).unwrap();
        window.until(|_| requested() == enabled);
        assert_eq!(window.focus, Some(cancel));
    }
    window.command("escape");
    assert_eq!(window.id("palette-input"), search);
    assert_eq!(single_scrim(&window), palette_mask);
    assert_eq!(window.focus, Some(search));
    assert!(requested());
    window.command("escape");
    assert_eq!(window.id("editor-title"), title);
    assert_eq!(window.focus, Some(title));
    assert_eq!(single_scrim(&window), editor_mask);
    assert!(requested());
    assert!(window.find("editor-confirm").is_none());
    window.command("escape");
    let keep = window.id("editor-cancel");
    assert!(requested(), "the unsaved decision must take the lease");
    window.press("editor-save");
    assert_eq!(window.id("editor-cancel"), keep);
    window.request_close();
    window.press("editor-discard");
    assert_eq!(window.id("editor-cancel"), keep);
    window.press("window-cancel");
    assert!(requested());
    window.command("escape");
    assert_eq!(window.id("editor-title"), title);
    assert_eq!(prompt_counts(&state).unwrap().total, 0);
    window.press("editor-save");
    window.until(|w| w.text.values().any(|v| v == "Saved"));
    let hit = prompt_suggestions("Unfinished", &state).unwrap().remove(0);
    assert_eq!(
        prompt_get(hit.id, &state).unwrap().user_prompt,
        "Keep this draft"
    );
}

#[test]
fn frost_copy_owns_the_only_mask_and_transfers_once_after_close_cancel() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let _guard = crate::window::frost::FROST_TEST.lock().unwrap();
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let transfers = Arc::new(AtomicUsize::new(0));
    let count = transfers.clone();
    let (_effects, receiver) = tokio::sync::watch::channel(true);
    let context = desktop(nsh_core::platform::Os::Windows)
        .with(receiver)
        .with(crate::copy::Clipboard(Arc::new(move |_| {
            count.fetch_add(1, Ordering::SeqCst);
            Ok(())
        })));
    let mut window = Window::with_context(state.state.clone(), SearchQuery::default(), context);
    window.command("mod+n");
    window.until(|w| w.find("editor-title").is_some());
    window.type_text("editor-title", "Template", 1);
    window.type_text("editor-message-0", "Hello {{name}}", 1);
    let editor = single_scrim(&window);
    for cancel in [true, false] {
        window.press("editor-copy");
        window.until(|w| w.find("copy-value-0").is_some());
        assert!(requested());
        let copy = single_scrim(&window);
        assert_ne!(copy, editor);
        window.type_text("copy-value-0", "Guest", 1);
        window.request_close();
        assert_ne!(single_scrim(&window), copy);
        window.press("copy-confirm");
        window.press("window-cancel");
        assert_eq!(transfers.load(Ordering::SeqCst), 0);
        assert_eq!(single_scrim(&window), copy);
        if cancel {
            window.press("copy-cancel");
            assert_eq!(window.focus, Some(window.id("editor-copy")));
            assert_eq!(single_scrim(&window), editor);
        } else {
            window.press("copy-confirm");
            window.until(|w| w.find("prompt-copy-feedback").is_some());
            assert_eq!(transfers.load(Ordering::SeqCst), 1);
            assert_eq!(single_scrim(&window), editor);
            window.press("editor-close");
            window.press("editor-discard");
            assert!(window.find("prompt-copy-feedback").is_some());
            assert!(!requested());
        }
    }
}

#[test]
fn frost_tracks_library_choosers_and_preserves_the_folder_input() {
    use prompthub_core::commands::security::{security_lock, security_set_master_password};
    let _guard = crate::window::frost::FROST_TEST.lock().unwrap();
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    security_set_master_password("synthetic".into(), &state).unwrap();
    let id = prompt_create(
        PromptCreate {
            title: "Public title".into(),
            user_prompt: "Hidden contents".into(),
            is_private: Some(true),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;
    security_lock(&state).unwrap();
    let (_effects, receiver) = tokio::sync::watch::channel(true);
    let (update, reading) = tokio::sync::watch::channel(Reading::default());
    let context = desktop(nsh_core::platform::Os::Windows)
        .with(receiver)
        .with(reading);
    let mut w = Window::with_context(state.state.clone(), SearchQuery::default(), context);
    let open = format!("prompt-show-info-{id}");
    w.command("mod+k");
    w.press(&open);
    assert!(w.find(&format!("prompt-info-{id}")).is_none());
    w.command("escape");
    w.press(&open);
    assert!(requested());
    assert!(w.find(&format!("prompt-info-{id}")).is_some());
    assert!(w.find("prompt-editor").is_none());
    assert!(
        !w.text
            .values()
            .any(|value| value.contains("Hidden contents"))
    );
    w.command("escape");
    assert!(!requested());
    assert_eq!(w.focus, Some(w.id(&open)));
    w.press("batch-toggle");
    w.press("batch-page");
    w.press("batch-delete");
    assert!(requested());
    w.press("organize-cancel");
    assert!(!requested());
    w.press("batch-toggle");
    w.core.set_viewport(size(px(720.), px(600.)));
    w.render();
    w.press("nav-context");
    assert!(requested());
    let filters = single_scrim(&w);
    w.press("folder-create");
    let field = w.id("organize-input");
    w.type_text("organize-input", "Folder", 1);
    let folder = single_scrim(&w);
    assert_ne!(folder, filters);
    update.send_replace(Reading {
        percent: 125,
        contrast: true,
    });
    w.until(|_| !requested());
    assert_eq!(w.id("organize-input"), field);
    update.send_replace(Reading::default());
    w.until(|_| requested());
    assert_eq!(w.id("organize-input"), field);
    w.request_close();
    assert_ne!(single_scrim(&w), folder);
    w.press("organize-cancel");
    w.command("escape");
    assert_eq!(w.id("organize-input"), field);
    assert_eq!(single_scrim(&w), folder);
    w.command("escape");
    assert_eq!(single_scrim(&w), filters);
    w.command("escape");
    assert_eq!(w.focus, Some(w.id("nav-context")));
    assert!(!requested());
}

#[test]
fn frost_stays_with_the_settings_confirmation_until_the_last_cancel() {
    let _guard = crate::window::frost::FROST_TEST.lock().unwrap();
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let (mut w, _effects) = mounted(state.state.clone());
    w.press("nav-settings");
    w.type_text("settings-search", "Quit", 1);
    w.press("settings-result-close");
    w.until(|w| w.find("cache-clear").is_some());
    assert!(!requested());
    w.press("cache-clear");
    assert!(w.find("cache-confirmation").is_some());
    assert!(requested());
    let settings = single_scrim(&w);
    w.request_close();
    assert_ne!(single_scrim(&w), settings);
    w.command("escape");
    assert_eq!(single_scrim(&w), settings);
    assert!(requested());
    w.command("escape");
    assert!(!requested());
    assert_eq!(w.focus, Some(w.id("cache-clear")));
}

#[test]
fn frost_revocation_retires_private_fields_and_the_covering_search() {
    use prompthub_core::commands::security::{
        security_lock, security_set_master_password, security_unlock,
    };
    let _guard = crate::window::frost::FROST_TEST.lock().unwrap();
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let pass = "synthetic fixture";
    security_set_master_password(pass.into(), &state).unwrap();
    let id = prompt_create(
        PromptCreate {
            title: "Public title".into(),
            user_prompt: "Hidden body".into(),
            is_private: Some(true),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;
    let (mut w, _effects) = mounted(state.state.clone());
    w.press(&format!("prompt-edit-{id}"));
    w.until(|w| w.find("editor-body").is_some());
    let body = w.id("editor-body");
    w.command("mod+k");
    let input = w.id("palette-input");
    w.type_text("palette-input", "Hidden query", 1);
    assert!(requested());
    security_lock(&state).unwrap();
    security_unlock(pass.into(), &state).unwrap();
    assert!(!requested());
    w.until(|w| w.find("editor-notice").is_some());
    for node in [input, body] {
        w.core.input_changed(node, "Hidden late event", 2);
    }
    w.render();
    assert!(w.find("command-palette").is_none());
    assert!(w.find("editor-body").is_none());
    assert!(!w.text.values().any(|s| s.contains("Hidden")));
    assert!(
        !w.nodes
            .values()
            .any(|n| format!("{:?}", n.accessibility).contains("Hidden"))
    );
    assert!(!requested());
}

#[test]
fn frost_failure_and_solid_contrast_keep_the_palette_input() {
    let _guard = crate::window::frost::FROST_TEST.lock().unwrap();
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let (_effects, receiver) = tokio::sync::watch::channel(true);
    let (update, reading) = tokio::sync::watch::channel(Reading::default());
    let context = desktop(nsh_core::platform::Os::Windows)
        .with(receiver)
        .with(reading);
    let mut w = Window::with_context(state.state.clone(), SearchQuery::default(), context);
    w.command("mod+k");
    let field = w.id("palette-input");
    w.type_text("palette-input", "Filter", 1);
    assert!(requested());
    let missing = gpui::Scene::default();
    for _ in 0..2 {
        assert_eq!(
            gpui_renderer_d3d11::frost::region(&missing, (1200, 800)).unwrap(),
            None
        );
    }
    assert!(gpui_renderer_d3d11::frost::region(&missing, (1200, 800)).is_err());
    w.render();
    let failure = |w: &Window| {
        w.text
            .values()
            .any(|s| s == "Blur failed. Using a solid panel.")
    };
    assert!(failure(&w));
    update.send_replace(Reading {
        percent: 125,
        contrast: true,
    });
    w.until(|w| !failure(w));
    assert!(!requested());
    assert_eq!(w.id("palette-input"), field);
    update.send_replace(Reading::default());
    w.until(|_| requested());
    assert_eq!(w.focus, Some(field));
    w.command("escape");
    assert!(!requested());
}
