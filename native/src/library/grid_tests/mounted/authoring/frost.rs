use super::*;
use gpui_renderer_d3d11::frost::{region, requested};

fn editor_window(state: Arc<AppState>) -> (Window, tokio::sync::watch::Sender<bool>) {
    let (effects, receiver) = tokio::sync::watch::channel(true);
    let context = EngineContext::default()
        .with(commands::WatchAccess)
        .with(receiver)
        .with(commands::Workbench(nsh_core::element::Environment {
            os: nsh_core::platform::Os::Windows,
            idiom: nsh_core::platform::Idiom::Desktop,
            ..Default::default()
        }));
    (Window::with_context(state, by_title(), context), effects)
}

#[test]
fn frost_tracks_only_the_live_form_through_composition_and_reopen() {
    let _guard = crate::window::frost::FROST_TEST.lock().unwrap();
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let id = seed(&state, 1).pop().unwrap();
    let (mut window, effects) = editor_window(state.state.clone());
    assert!(!requested());
    window.key(&format!("prompt-row-{id}"), "Enter");
    window.until(|w| w.find("editor-title").is_some());
    assert!(std::thread::spawn(requested).join().unwrap());
    let input = window.id("editor-title");
    let focused = window.focus;
    window.type_value("editor-title", "Draft");
    let compose = |window: &mut Window, composing| {
        let event = EventPayload::Map(vec![("composing", nsh_core::PayloadValue::Bool(composing))]);
        assert!(
            window
                .core
                .component_event(input, EventKind::CompositionChange, &event)
        );
        window.render();
    };
    compose(&mut window, true);
    for enabled in [false, true] {
        effects.send(enabled).unwrap();
        window.until(|_| requested() == enabled);
        assert_eq!(window.id("editor-title"), input);
        assert_eq!(window.focus, focused);
        window.press("editor-save");
        assert!(window.text.values().any(|s| s == "Unsaved changes"));
    }
    compose(&mut window, false);
    window.press("editor-close");
    assert!(window.find("editor-confirm").is_some());
    assert!(requested());
    window.press("editor-cancel");
    assert!(requested());
    assert_eq!(window.id("editor-title"), input);
    window.press("editor-close");
    window.press("editor-discard");
    assert!(!requested());
    window.editor_command("ctrl+n");
    window.until(|w| w.find("editor-title").is_some());
    assert_ne!(window.id("editor-title"), input);
    assert!(requested());
    drop(window);
    assert!(!requested());
}

#[test]
fn frost_is_revoked_before_the_editor_observes_a_lock_and_immediate_unlock() {
    let _guard = crate::window::frost::FROST_TEST.lock().unwrap();
    use prompthub_core::commands::security::security_unlock;

    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let passphrase = "synthetic lease fixture";
    security_set_master_password(passphrase.into(), &state).unwrap();
    let id = prompt_create(
        PromptCreate {
            title: "Frost fixture".into(),
            user_prompt: "Synthetic protected text".into(),
            is_private: Some(true),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;
    let (mut window, _effects) = editor_window(state.state.clone());
    window.key(&format!("prompt-row-{id}"), "Enter");
    window.until(|w| w.find("editor-body").is_some());
    assert!(requested());
    let body = window.id("editor-body");
    security_lock(&state).unwrap();
    security_unlock(passphrase.into(), &state).unwrap();
    assert!(!requested());
    window.until(|w| w.find("editor-notice").is_some());
    window.core.input_changed(body, "stale", 2);
    window.render();
    assert!(window.find("editor-body").is_none());
    assert!(!requested());
}

#[test]
fn frost_failure_reports_the_opaque_fallback_without_replacing_the_draft() {
    let _guard = crate::window::frost::FROST_TEST.lock().unwrap();
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let (mut window, _effects) = editor_window(state.state.clone());
    window.editor_command("ctrl+n");
    window.until(|w| w.find("editor-title").is_some());
    let id = window.id("editor-title");
    let focus = window.focus;
    assert!(requested());
    window.core.set_viewport(size(px(800.), px(600.)));
    window.type_value("editor-title", "Already dirty");
    assert!(window.text.values().any(|s| s == "Unsaved changes"));
    let missing = gpui::Scene::default();
    for _ in 0..2 {
        assert_eq!(region(&missing, (800, 600)).unwrap(), None);
    }
    assert!(region(&missing, (800, 600)).is_err());
    window.render();
    assert!(
        window
            .text
            .values()
            .any(|s| s == "Blur failed. Using a solid panel.")
    );
    assert_eq!(window.id("editor-title"), id);
    window.type_value("editor-title", "Still editable");
    assert!(window.text.values().any(|s| s == "Unsaved changes"));
    let (&notice, _) = window
        .text
        .iter()
        .find(|(_, message)| *message == "Blur failed. Using a solid panel.")
        .expect("a dirty draft must keep the panel failure visible");
    assert_eq!(
        window.nodes[&notice].accessibility.role,
        AccessibilityRole::Status
    );
    let bounds = |node| {
        let m = window.core.measure(node).unwrap();
        Bounds::new(m.page, m.frame.size)
    };
    let panel = bounds(window.id("prompt-editor"));
    for node in [notice, window.id("editor-close"), window.id("editor-save")] {
        let item = bounds(node);
        assert!(!item.is_empty() && item.is_contained_within(&panel));
    }
    assert_eq!(window.id("editor-title"), id);
    assert_eq!(window.focus, focus);
    window.press("editor-close");
    assert!(window.find("editor-confirm").is_some());
}
