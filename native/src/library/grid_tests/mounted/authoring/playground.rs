use super::*;
use prompthub_core::commands::evaluation::{profile_list, run_list};

#[test]
fn private_echo_keeps_profile_edits_but_not_a_stream_across_relock() {
    use prompthub_core::commands::security::security_unlock;

    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let password = "synthetic echo test";
    security_set_master_password(password.into(), &state).unwrap();
    let body = "Protected response";
    let prompt = prompt_create(
        PromptCreate {
            title: "Authoring".into(),
            user_prompt: body.into(),
            is_private: Some(true),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let mut window = Window::new(state.state.clone(), by_title());
    window.key(&format!("prompt-row-{}", prompt.id), "Enter");
    window.until(|w| w.find("editor-playground").is_some());
    window.press("editor-playground");
    window.until(|w| w.find("play-setup").is_some());
    window.key("play-setup", "ArrowRight");
    assert_eq!(window.focus, Some(window.id("play-profiles")));
    window.type_value("play-name", "Offline");
    window.type_value("play-parameters", r#"{"delayMs":2500}"#);
    window.press("play-setup");
    window.press("play-profiles");
    window.press("play-save");
    window.until(|w| w.find("play-profile-0").is_some());
    assert_eq!(profile_list(&state).unwrap()[0].name, "Offline");
    window.press("play-setup");
    window.press("play-run");
    // The adapter can receive the output node before its first text update.
    window.until(|w| {
        w.find("play-output")
            .and_then(|id| w.text.get(&id))
            .is_some_and(|text| text == body)
    });
    assert_eq!(run_list(&state).unwrap()[0].status, "running");
    window.press("editor-lock");
    security_unlock(password.into(), &state).unwrap();
    window.until(|_| run_list(&state).unwrap()[0].status != "running");
    assert!(window.find("editor-notice").is_some());
    assert!(window.find("play-output").is_none());
    assert!(!window.text.values().any(|value| value.contains(body)));
    assert!(!window.nodes.values().any(|node| {
        node.accessibility
            .label
            .as_deref()
            .is_some_and(|s| s.contains(body))
    }));
}

#[test]
fn playground_uses_saved_messages_and_immutable_profiles_and_reopens_history() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let id = prompt_create(
        PromptCreate {
            title: "Conversation".into(),
            messages: Some(
                [
                    ("system", "{{tone}}"),
                    ("assistant", "Bonjour"),
                    ("user", "Hello {{who}}"),
                ]
                .into_iter()
                .map(|(role, content)| PromptMessage {
                    role: role.into(),
                    content: content.into(),
                })
                .collect(),
            ),
            variables: Some(
                [("tone", Some("静か")), ("who", None)]
                    .into_iter()
                    .map(|(name, default)| Variable {
                        name: name.into(),
                        label: None,
                        r#type: "text".into(),
                        required: true,
                        default_value: default.map(str::to_owned),
                        options: None,
                    })
                    .collect(),
            ),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;
    let open = |state: Arc<AppState>| {
        let mut window = Window::new(state, by_title());
        window.key(&format!("prompt-row-{id}"), "Enter");
        window.until(|w| w.find("editor-title").is_some());
        window.type_value("editor-message-2", "Unsaved draft");
        window.press("editor-playground");
        window.until(|w| w.find("play-profiles").is_some());
        window
    };
    let mut window = open(state.state.clone());
    window.press("play-profiles");
    window.type_value("play-name", "Offline");
    window.press("play-save");
    window.until(|w| w.find("play-profile-0").is_some());
    window.type_value("play-parameters", r#"{"response":"alternate"}"#);
    window.press("play-save");
    window.until(|w| w.find("play-profile-1").is_some());
    window.press("play-profile-1");
    window.press("play-setup");
    window.press("play-run");
    window.until(|w| w.text.values().any(|s| s.contains("Required: who")));
    assert!(run_list(&state).unwrap().is_empty());
    window.type_value("play-input-1", "旅人");
    window.press("play-render");
    window.until(|w| w.text.values().any(|s| s.contains("Hello 旅人")));
    window.press("play-run");
    window.until(|w| w.find("play-result").is_some());
    let runs = run_list(&state).unwrap();
    assert_eq!(runs.len(), 1);
    let run = &runs[0];
    assert_eq!(run.profile_revision_id, profile_list(&state).unwrap()[1].id);
    assert_eq!(run.status, "success");
    assert!(run.duration_ms.is_some());
    assert_eq!(run.usage.as_ref().unwrap()["source"], "mock");
    assert_eq!(run.output.as_deref(), Some("Hello 旅人"));
    assert_eq!(
        run.rendered_messages
            .iter()
            .map(|m| (m.role.as_str(), m.content.as_str()))
            .collect::<Vec<_>>(),
        [
            ("system", "静か"),
            ("assistant", "Bonjour"),
            ("user", "Hello 旅人")
        ]
    );
    drop(window);
    drop(state);
    let state = startup::open(root.path()).unwrap();
    let mut window = open(state.state.clone());
    window.press("play-history");
    window.until(|w| w.find("play-record-0").is_some());
    window.press("play-record-0");
    window.until(|w| w.find("play-result").is_some());
    assert!(window.text.values().any(|s| s == "Hello 旅人"));
    let selected = |window: &Window| {
        window.nodes[&window.id("play-record-0")]
            .accessibility
            .state
            .pressed
    };
    assert_eq!(selected(&window), Some(Checked::True));
    window.press("play-refresh");
    window.until(|w| w.find("play-notice").is_none() && w.find("play-result").is_none());
    assert_eq!(selected(&window), Some(Checked::False));
    window.press("play-record-0");
    window.until(|w| w.find("play-result").is_some());
    window.press("play-again");
    window.press("editor-save");
    window.until(|w| w.text.values().any(|s| s == "Saved"));
    window.press("play-reload");
    window.until(|w| w.find("play-revision-1").is_some());
    window.press("play-render");
    window.until(|w| w.text.values().any(|s| s == "Hello 旅人"));
    window.press("play-revision-0");
    window.type_value("play-input-1", "旅人");
    window.press("play-render");
    window.until(|w| w.text.values().any(|s| s == "Unsaved draft"));
    window.press("play-revision-1");
    window.type_value("play-input-1", "旅人");
    window.press("play-run");
    window.until(|w| w.find("play-result").is_some());
    let replay = run_list(&state).unwrap();
    assert_eq!(replay.len(), 2);
    assert_eq!(replay[0].prompt_revision_id, run.prompt_revision_id);
    assert_eq!(replay[0].profile_revision_id, run.profile_revision_id);
    assert_eq!(replay[0].output, run.output);
}

#[test]
fn playground_stream_accepts_input_before_completion_and_cancels_without_partial_history() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let id = prompt_create(
        PromptCreate {
            title: "Paced".into(),
            user_prompt: "界".repeat(6000),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;
    let mut window = Window::new(state.state.clone(), by_title());
    window.key(&format!("prompt-row-{id}"), "Enter");
    window.until(|w| w.find("editor-playground").is_some());
    window.press("editor-playground");
    window.until(|w| w.find("play-profiles").is_some());
    window.press("play-profiles");
    window.type_value("play-name", "Paced");
    window.type_value("play-parameters", r#"{"delayMs":2500}"#);
    window.press("play-save");
    window.until(|w| w.find("play-profile-0").is_some());
    window.press("play-setup");
    window.press("play-run");
    window.until(|w| w.find("play-output-prev").is_some());
    assert_eq!(run_list(&state).unwrap()[0].status, "running");
    window.type_value("editor-title", "Still interactive");
    // NSH does not send the user's own text back to the input adapter.
    assert!(window.text.values().any(|s| s == "Unsaved changes"));
    window.press("play-output-prev");
    window.press("play-output-prev");
    assert_eq!(window.text[&window.id("play-output")], "界".repeat(1365));
    window.press("play-cancel");
    window.until(|w| w.find("play-result").is_some());
    assert!(window.find("play-output").is_none());
    let runs = run_list(&state).unwrap();
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].status, "cancelled");
    assert!(runs[0].output.is_none());
    assert!(runs[0].completed_at.is_some());
    window.press("editor-save");
    window.until(|w| w.text.values().any(|s| s == "Saved"));
    assert_eq!(prompt_get(id, &state).unwrap().title, "Still interactive");
    assert_eq!(profile_list(&state).unwrap().len(), 1);
}

#[test]
fn history_explains_recorded_failures_without_exposing_urls() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let id = seed(&state, 1).pop().unwrap();
    let mut window = Window::new(state.state.clone(), by_title());
    window.key(&format!("prompt-row-{id}"), "Enter");
    window.until(|w| w.find("editor-playground").is_some());
    window.press("editor-playground");
    window.until(|w| w.find("play-profiles").is_some());
    window.press("play-profiles");
    window.type_value("play-name", "Offline");
    window.press("play-save");
    window.until(|w| w.find("play-profile-0").is_some());
    window.press("play-setup");
    window.press("play-run");
    window.until(|w| w.find("play-result").is_some());
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let db = pool.get().unwrap();
    for (message, explanation) in [
        ("provider returned HTTP 429", "HTTP 429"),
        (
            "provider request failed: https://example.org/?key=not-for-display",
            "Could not reach the provider.",
        ),
    ] {
        db.execute(
            "UPDATE prompt_runs SET status='error', output=NULL, error=?1",
            [message],
        )
        .unwrap();
        window.press("play-history");
        window.until(|w| w.find("play-record-0").is_some());
        window.press("play-record-0");
        window.until(|w| w.find("play-result").is_some());
        assert!(window.text[&window.id("play-error")].contains(explanation));
        assert!(!window.text.values().any(|s| s.contains("not-for-display")));
        window.press("play-setup");
    }
}

#[test]
fn playground_blocks_local_destinations_and_keeps_profile_revisions() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let id = prompt_create(
        PromptCreate {
            title: "Blocked".into(),
            user_prompt: "test".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;
    let mut window = Window::new(state.state.clone(), by_title());
    window.key(&format!("prompt-row-{id}"), "Enter");
    window.until(|w| w.find("editor-playground").is_some());
    window.press("editor-playground");
    window.until(|w| w.find("play-profiles").is_some());
    window.press("play-profiles");
    window.press("play-remote");
    window.type_value("play-name", "Blocked");
    window.type_value("play-endpoint", "http://127.0.0.1/chat");
    window.press("play-save");
    window.until(|w| w.find("play-profile-0").is_some());
    window.press("play-setup");
    window.press("play-run");
    window.until(|w| w.text.values().any(|s| s.contains("blocked this URL")));
    assert!(run_list(&state).unwrap().is_empty());
    window.press("play-profiles");
    assert!(window.find("play-delete").is_none());
    window.type_value("play-name", "Revised");
    window.press("play-save");
    window.until(|w| w.find("play-profile-1").is_some());
    let profiles = profile_list(&state).unwrap();
    assert_eq!(profiles.len(), 2);
    assert!(
        profiles
            .iter()
            .any(|p| p.revision == 1 && p.name == "Blocked")
    );
    assert!(
        profiles
            .iter()
            .any(|p| p.revision == 2 && p.name == "Revised")
    );
}
