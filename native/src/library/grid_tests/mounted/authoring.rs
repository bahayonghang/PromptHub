use super::*;
use prompthub_core::{
    commands::{dashboard::dashboard_stats, prompt::prompt_get},
    models::{PromptMessage, Variable},
};
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

mod labels;
mod matrix;
mod playground;
mod review;
mod sets;

impl Window {
    fn editor_command(&mut self, stroke: &str) {
        let key = nsh_core::keymap::Keystroke::parse_with(stroke, false).unwrap();
        let hit = self.bindings.find(key, true, false);
        assert!(
            hit.consumed(),
            "{stroke} leaked into the focused editor input"
        );
        let command = hit.fired().unwrap();
        self.core.component_event(
            nsh_core::ROOT_ID,
            EventKind::KeyCommand,
            &EventPayload::Value(nsh_core::PayloadValue::Number(command as f64)),
        );
        self.render();
    }
    pub(super) fn type_value(&mut self, id: &str, value: &str) {
        let id = self.id(id);
        self.core.input_changed(id, value, 1);
        self.core.component_event(
            id,
            EventKind::ChangeText,
            &EventPayload::Text {
                text: value.into(),
                count: 1,
            },
        );
        self.render();
    }
}

#[test]
fn draft_survives_composition_tab_navigation_and_cancel() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let id = prompt_create(
        PromptCreate {
            title: "Composition".into(),
            user_prompt: "Original".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;
    let mut window = Window::with_context(
        state.state.clone(),
        by_title(),
        EngineContext::default().with(commands::Workbench(nsh_core::element::Environment {
            os: nsh_core::platform::Os::Windows,
            idiom: nsh_core::platform::Idiom::Desktop,
            ..Default::default()
        })),
    );
    window.key(&format!("prompt-row-{id}"), "Enter");
    window.until(|w| w.find("editor-body").is_some());
    let input = window.id("editor-body");
    let body = "Long draft\n".repeat(200);
    window.type_value("editor-body", &body);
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
    window.press("editor-save");
    assert!(window.text.values().any(|s| s == "Unsaved changes"));
    compose(&mut window, false);
    let committed = format!("{body}中");
    window.type_value("editor-body", &committed);
    window.key("editor-definition", "ArrowRight");
    assert_eq!(window.focus, Some(window.id("editor-preview")));
    window.key("editor-preview", "ArrowRight");
    assert_eq!(window.focus, Some(window.id("editor-variables")));
    assert!(window.find("editor-discover").is_some());
    window.key("editor-variables", "Home");
    // The native text control owns the selection, caret and undo stack.
    assert_eq!(window.id("editor-body"), input);
    window.press("editor-close");
    window.editor_command("escape");
    assert_eq!(window.focus, Some(window.id("editor-close")));
    assert_eq!(
        prompt_get(id.clone(), &state).unwrap().user_prompt,
        "Original"
    );
    window.editor_command("ctrl+s");
    window.until(|w| w.text.values().any(|s| s == "Saved"));
    assert_eq!(prompt_get(id, &state).unwrap().user_prompt, committed);
}

#[test]
fn authoring_mounted_chat_variables_media_types_and_reference_guard() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let target = prompt_create(
        PromptCreate {
            title: "First".into(),
            user_prompt: "日本語".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;
    let id = prompt_create(
        PromptCreate {
            title: "Second".into(),
            user_prompt: "@@First@@".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;
    let mut window = Window::new(state.state.clone(), by_title());
    window.key(&format!("prompt-row-{id}"), "Enter");
    window.until(|w| w.find("editor-title").is_some());
    window.press("editor-mode-chat");
    window.press("editor-add-assistant");
    let input = window.id("editor-message-1");
    window.type_value("editor-message-1", "{{who}}");
    assert_eq!(window.id("editor-message-1"), input);
    window.press("editor-variables");
    window.press("editor-discover");
    window.type_value("editor-default-0", "旅人");
    window.press("editor-metadata");
    window.press("editor-pin");
    window.type_value("editor-notes", "Résumé");
    window.until(|w| w.find("editor-custom-name").is_some());
    window.press("editor-base-video");
    window.type_value("editor-custom-name", "  Film ");
    window.press("editor-create-type");
    window.until(|w| w.find("editor-custom-0").is_some());
    window.press("editor-media");
    window.type_value("editor-video", "missing.mp4");
    window.press("editor-add-video");
    window.press("editor-check-files");
    window.until(|w| w.text.values().any(|s| s == "Not found: missing.mp4"));
    window.type_value("editor-image-url", "file:///forbidden.png");
    window.press("editor-download");
    window.until(|w| {
        w.text
            .values()
            .any(|s| s.starts_with("Could not add that file."))
    });
    window.press("editor-save");
    window.until(|w| w.text.values().any(|s| s == "Saved"));
    let p = prompt_get(id.clone(), &state).unwrap();
    assert!(p.is_pinned);
    assert_eq!(p.messages[1].content, "{{who}}");
    assert_eq!(p.variables[0].default_value.as_deref(), Some("旅人"));
    assert_eq!(p.videos, ["missing.mp4"]);
    assert!(p.images.is_empty());
    assert_eq!(p.notes.as_deref(), Some("Résumé"));
    assert_eq!(p.prompt_type, prompthub_core::models::PromptType::Video);
    assert!(p.type_definition_id.is_some());
    window.press("editor-preview");
    window.until(|w| w.find("editor-preview-text").is_some());
    assert_eq!(
        window.text[&window.id("editor-preview-text")],
        "[User]\n日本語\n\n[Assistant]\n旅人"
    );
    window.press("editor-references");
    let open = format!("editor-outgoing-{target}");
    window.until(|w| w.find(&open).is_some());
    window.type_value("editor-title", "Later");
    window.press(&open);
    window.press("editor-cancel");
    window.press(&open);
    window.press("editor-discard");
    window.until(|w| w.find("editor-body").is_some());
    window.press("editor-references");
    window.until(|w| w.find(&format!("editor-incoming-{id}")).is_some());
    assert_eq!(prompt_get(id, &state).unwrap().title, "Second");
}

#[test]
fn confirm_duplicate_dialog_validation_discard_save_and_focus() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let id = prompt_create(
        PromptCreate {
            title: "Source".into(),
            user_prompt: "Original".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;
    let prompt_count = || dashboard_stats(&state).unwrap().totals.prompts;
    let mut window = Window::with_context(
        state.state.clone(),
        by_title(),
        EngineContext::default().with(commands::Workbench(nsh_core::element::Environment {
            os: nsh_core::platform::Os::Windows,
            idiom: nsh_core::platform::Idiom::Desktop,
            ..Default::default()
        })),
    );
    window.key(&format!("prompt-row-{id}"), "Enter");
    window.until(|w| w.find("editor-duplicate").is_some());

    // Clicking Duplicate opens the confirmation dialog without writing.
    window.press("editor-duplicate");
    window.until(|w| w.find("editor-duplicate-input").is_some());
    assert_eq!(prompt_count(), 1);
    let input = window.id("editor-duplicate-input");
    assert_eq!(window.focus, Some(input));
    assert_eq!(window.text[&input], "Source (Copy)");

    // IME composition keeps Escape from dismissing the confirmation dialog.
    let compose = |window: &mut Window, composing| {
        let id = window.id("editor-duplicate-input");
        let event = EventPayload::Map(vec![("composing", nsh_core::PayloadValue::Bool(composing))]);
        assert!(
            window
                .core
                .component_event(id, EventKind::CompositionChange, &event)
        );
        window.render();
    };
    compose(&mut window, true);
    let esc = nsh_core::keymap::Keystroke::parse_with("escape", false).unwrap();
    assert!(!window.bindings.find(esc, true, false).consumed());
    compose(&mut window, false);

    // Blank submission shows inline feedback, keeps focus on input, and does not write.
    window.type_value("editor-duplicate-input", "   ");
    window.press("editor-confirm-duplicate");
    assert!(window.find("editor-duplicate-error").is_some());
    assert!(window.find("editor-confirm").is_some());
    assert_eq!(window.focus, Some(window.id("editor-duplicate-input")));
    assert_eq!(prompt_count(), 1);

    // Cancel and Escape both dismiss without writing and restore focus to Duplicate.
    window.press("editor-cancel");
    assert!(window.find("editor-confirm").is_none());
    assert_eq!(window.focus, Some(window.id("editor-duplicate")));
    window.press("editor-duplicate");
    window.until(|w| w.find("editor-duplicate-input").is_some());
    window.editor_command("escape");
    assert!(window.find("editor-confirm").is_none());
    assert_eq!(window.focus, Some(window.id("editor-duplicate")));
    assert_eq!(prompt_count(), 1);

    // Dirty edits -> Discard reverts immediately before opening Duplicate.
    window.type_value("editor-title", "Unsaved title");
    window.type_value("editor-body", "Unsaved body");
    window.press("editor-duplicate");
    window.until(|w| w.find("editor-discard").is_some());
    window.press("editor-discard");
    window.until(|w| w.find("editor-duplicate-input").is_some());
    assert_eq!(
        window.text[&window.id("editor-duplicate-input")],
        "Source (Copy)"
    );
    assert_eq!(window.text[&window.id("editor-title")], "Source");
    assert_eq!(window.text[&window.id("editor-body")], "Original");
    window.press("editor-cancel");
    assert!(window.find("editor-confirm").is_none());
    assert!(!window.text.values().any(|s| s == "Unsaved changes"));
    assert_eq!(window.focus, Some(window.id("editor-duplicate")));

    // Dirty edits -> Save -> Duplicate dialog -> Cancel keeps only the saved source.
    window.type_value("editor-title", "Saved source");
    window.press("editor-duplicate");
    window.until(|w| w.find("editor-confirm-save").is_some());
    window.press("editor-confirm-save");
    window.until(|w| w.find("editor-duplicate-input").is_some());
    assert_eq!(
        window.text[&window.id("editor-duplicate-input")],
        "Saved source (Copy)"
    );
    window.press("editor-cancel");
    assert!(window.find("editor-confirm").is_none());
    assert_eq!(
        prompt_get(id.clone(), &state).unwrap().title,
        "Saved source"
    );
    assert_eq!(prompt_count(), 1);

    // Confirming switches to the new Duplicate and shows the confirmation notice.
    window.press("editor-duplicate");
    window.until(|w| w.find("editor-duplicate-input").is_some());
    window.type_value("editor-duplicate-input", "  My Copy  ");
    window.press("editor-confirm-duplicate");
    window.until(|w| w.text.values().any(|s| s == "Duplicate created"));
    assert_eq!(window.text[&window.id("editor-title")], "My Copy");
    assert_eq!(prompt_count(), 2);

    // Localized default title in Simplified Chinese.
    let mut zh = Window::with_context(
        state.state.clone(),
        by_title(),
        EngineContext::default().with("zh"),
    );
    zh.key(&format!("prompt-row-{id}"), "Enter");
    zh.until(|w| w.find("editor-duplicate").is_some());
    zh.press("editor-duplicate");
    zh.until(|w| w.find("editor-duplicate-input").is_some());
    assert_eq!(
        zh.text[&zh.id("editor-duplicate-input")],
        "Saved source（副本）"
    );
}

#[test]
fn list_grid_and_editor_share_exact_clipboard_decisions_and_usage() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    prompt_create(
        PromptCreate {
            title: "Context".into(),
            user_prompt: "{{where}}".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let id = prompt_create(
        PromptCreate {
            title: "Scene".into(),
            prompt_type: Some("image".into()),
            messages: Some(vec![
                PromptMessage {
                    role: "system".into(),
                    content: "@@Context@@".into(),
                },
                PromptMessage {
                    role: "user".into(),
                    content: "{{who}}".into(),
                },
                PromptMessage {
                    role: "assistant".into(),
                    content: "見た".into(),
                },
            ]),
            variables: Some(vec![Variable {
                name: "who".into(),
                label: None,
                r#type: "text".into(),
                required: true,
                default_value: Some("友人".into()),
                options: None,
            }]),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;
    let transfers = Arc::new(Mutex::new(Vec::new()));
    let deny = Arc::new(AtomicBool::new(false));
    let out = transfers.clone();
    let blocked = deny.clone();
    let context = EngineContext::default().with(crate::copy::Clipboard(Arc::new(move |value| {
        if blocked.load(Ordering::Acquire) {
            return Err(AppError::io("denied"));
        }
        out.lock().unwrap().push(value);
        Ok(())
    })));
    let mut window = Window::with_context(state.state.clone(), by_title(), context);
    let count = |n: i64| {
        assert_eq!(prompt_get(id.clone(), &state).unwrap().usage_count, n);
        assert_eq!(
            dashboard_stats(&state)
                .unwrap()
                .usage_trend
                .iter()
                .map(|d| d.count)
                .sum::<u64>(),
            n as u64
        );
        assert_eq!(transfers.lock().unwrap().len(), n as usize);
    };
    let button = format!("prompt-copy-{id}");
    for (surface, control) in [&button[..], &button, "editor-copy"]
        .into_iter()
        .enumerate()
    {
        if surface == 1 {
            window.press("layout-grid");
        }
        if surface == 2 {
            window.key(&format!("prompt-card-{id}"), "Enter");
            window.until(|w| w.find(control).is_some());
        }
        let before = surface as i64;
        window.press(control);
        window.until(|w| w.find("copy-value-0").is_some());
        window.press("copy-confirm");
        assert!(window.find("prompt-copy-fill").is_some());
        window.press("copy-cancel");
        count(before);
        for denied in [true, false] {
            deny.store(denied, Ordering::Release);
            if surface == 2 && !denied {
                window.editor_command("ctrl+enter");
            } else {
                window.press(control);
            }
            window.until(|w| w.find("copy-value-0").is_some());
            window.type_value("copy-value-0", "東京");
            window.press("copy-confirm");
            window.until(|w| w.find("prompt-copy-feedback").is_some());
            count(before + i64::from(!denied));
        }
        assert_eq!(
            transfers.lock().unwrap()[surface],
            "[System]\n東京\n\n[User]\n友人\n\n[Assistant]\n見た"
        );
    }
    window.editor_command("ctrl+n");
    assert!(
        window.find("editor-confirm").is_none(),
        "copy dirtied the saved prompt"
    );
    window.until(|w| w.find("editor-message-0").is_some());
    window.type_value("editor-message-0", "Été\n{{city}}");
    window.press("editor-variables");
    window.press("editor-discover");
    window.press("editor-variable-select-0");
    window.type_value("editor-options-0", "Paris\n東京");
    window.editor_command("ctrl+enter");
    window.until(|w| w.find("copy-value-0").is_some());
    window.press("copy-choice-0-1");
    window.press("copy-confirm");
    window.until(|w| {
        w.find("prompt-copy-feedback").is_some() && transfers.lock().unwrap().len() == 4
    });
    assert_eq!(transfers.lock().unwrap()[3], "Été\n東京");
    let summary = dashboard_stats(&state).unwrap();
    assert_eq!(summary.totals.prompts, 2);
    assert_eq!(summary.usage_trend.iter().map(|d| d.count).sum::<u64>(), 3);
}

mod classification_e2e;
mod history;
mod redesign;

#[cfg(windows)]
mod frost;
