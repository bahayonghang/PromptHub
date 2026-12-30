use super::*;
use prompthub_core::{
    commands::{
        prompt::prompt_update,
        prompt_type::prompt_type_create,
        version::{prompt_version_list, prompt_version_rollback},
    },
    models::{PromptRevisionSource, PromptType},
    services::{prompt::PromptUpdate, prompt_type::PromptTypeCreate},
};

#[test]
fn chat_and_revision_comparison_reflow_without_losing_the_draft_in_each_locale() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let messages = |content: &str| {
        Some(vec![PromptMessage {
            role: "user".into(),
            content: content.into(),
        }])
    };
    let id = prompt_create(
        PromptCreate {
            title: "Conversation".into(),
            messages: messages("Question"),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;
    prompt_update(
        id.clone(),
        PromptUpdate {
            messages: messages("改訂版"),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    for language in prompthub_native::locale::LANGUAGES {
        let (sender, reading) = tokio::sync::watch::channel(Reading::default());
        let mut window = Window::with_context(
            state.state.clone(),
            by_title(),
            EngineContext::default().with(language).with(reading),
        );
        window.key(&format!("prompt-row-{id}"), "Enter");
        window.until(|w| w.find("editor-message-0").is_some());
        window.press("editor-history");
        window.until(|w| w.find("history-added-0").is_some());
        let bounds = |w: &Window, name: &str| w.core.measure(w.id(name)).unwrap();
        let before = bounds(&window, "history-removed-0");
        let after = bounds(&window, "history-added-0");
        assert!(
            before.page.x + before.frame.size.width <= after.page.x,
            "{language}"
        );
        let original = bounds(&window, "editor-navigation").frame.size.width;
        window.core.set_viewport(size(px(720.), px(600.)));
        sender.send_replace(Reading {
            percent: 150,
            contrast: false,
        });
        window.render();
        window.until(|w| bounds(w, "editor-navigation").frame.size.width > original);
        let before = bounds(&window, "history-removed-0");
        let after = bounds(&window, "history-added-0");
        assert!(
            before.page.y + before.frame.size.height <= after.page.y,
            "{language}"
        );
        for name in [
            "history-added-0",
            "editor-title",
            "editor-save",
            "editor-copy",
            "editor-close",
        ] {
            let field = bounds(&window, name);
            assert!(
                field.frame.size.width.0 >= 48.
                    && field.page.x.0 >= 0.
                    && field.page.x.0 + field.frame.size.width.0 <= 720.,
                "{language} {name}: {field:?}"
            );
        }
        window.press("editor-definition");
        window.press("editor-add-assistant");
        assert_eq!(window.focus, Some(window.id("editor-message-1")));
        window.type_value("editor-message-1", "旅人");
        let input = window.id("editor-message-1");
        window.press("editor-history");
        assert!(window.find("history-dirty").is_some());
        window.press("editor-definition");
        assert_eq!(window.id("editor-message-1"), input);
    }
}

#[test]
fn keyboard_selects_an_older_revision_and_preserves_long_cjk_changes() {
    let dir = tempfile::tempdir().unwrap();
    let state = startup::open(dir.path()).unwrap();
    let original = "初稿：長い文章を省略しない。".repeat(500);
    let id = prompt_create(
        PromptCreate {
            title: "History".into(),
            user_prompt: original.clone(),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;
    prompt_update(
        id.clone(),
        PromptUpdate {
            user_prompt: Some("改訂版".into()),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let mut window = Window::new(state.state.clone(), by_title());
    window.key(&format!("prompt-row-{id}"), "Enter");
    window.until(|w| w.find("editor-body").is_some());
    window.press("editor-history");
    window.until(|w| w.find("history-v2").is_some());
    window.key("history-v2", "ArrowLeft");
    window.until(|w| w.focus == w.find("history-v1"));
    assert_eq!(window.focus, Some(window.id("history-v1")));
    assert!(window.label("history-added-0").contains(&original));
    assert!(window.label("history-removed-0").contains("改訂版"));
    assert!(window.label("history-removed-0").contains("Removed"));
    assert!(window.label("history-added-0").contains("Added"));
    window.key("history-added-0", "PageDown");
    window.until(|w| {
        w.scroll
            .get(&w.id("editor-scroll"))
            .is_some_and(|offset| *offset > 0.)
    });
    window.press("editor-definition");
    window.press("editor-history");
    window.until(|w| w.find("history-restore").is_some());
    assert!(window.text.values().any(|text| text.contains(&original)));
    assert!(window.text.values().any(|text| text.contains("改訂版")));
    assert_eq!(prompt_version_list(id.clone(), &state).unwrap().len(), 2);
    window.type_value("editor-title", "Edited in history");
    window.press("editor-close");
    window.press("editor-cancel");
    assert!(window.find("history-dirty").is_some());
    assert!(window.find("history-restore").is_none());
    window.press("editor-save");
    window.until(|w| w.find("history-v3").is_some());
    assert!(window.find("history-create").is_some());
    assert!(window.find("history-dirty").is_none());
    assert_eq!(prompt_get(id, &state).unwrap().title, "Edited in history");
}

#[test]
fn definition_is_independent_of_history_and_empty_deleted_and_failed_are_distinct() {
    use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
    let dir = tempfile::tempdir().unwrap();
    let state = startup::open(dir.path()).unwrap();
    let id = prompt_create(
        PromptCreate {
            title: "Legacy".into(),
            user_prompt: "Unversioned".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let blocked = Arc::new(AtomicBool::new(true));
    let queried = Arc::new(AtomicBool::new(false));
    let dbs: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    dbs[0]
        .execute_batch("DELETE FROM prompt_versions; UPDATE prompts SET current_version=0")
        .unwrap();
    for db in dbs {
        let deny = blocked.clone();
        let observed = queried.clone();
        db.authorizer(Some(move |context: AuthContext<'_>| {
            if matches!(
                context.action,
                AuthAction::Read {
                    table_name: "prompt_versions",
                    ..
                }
            ) {
                observed.store(true, Ordering::Release);
                if deny.load(Ordering::Acquire) {
                    return Authorization::Deny;
                }
            }
            Authorization::Allow
        }));
    }
    let mut window = Window::new(state.state.clone(), by_title());
    window.key(&format!("prompt-row-{id}"), "Enter");
    window.until(|w| w.find("editor-body").is_some());
    assert_eq!(window.text[&window.id("editor-body")], "Unversioned");
    assert!(!queried.load(Ordering::Acquire));
    window.press("editor-history");
    window.until(|w| w.find("history-failed").is_some());
    assert!(queried.load(Ordering::Acquire));
    blocked.store(false, Ordering::Release);
    window.press("history-retry");
    window.until(|w| w.find("history-empty").is_some());
    window.press("editor-definition");
    prompthub_core::commands::prompt::prompt_trash_at(
        id,
        state.authorization_snapshot().unwrap(),
        &state,
    )
    .unwrap();
    window.press("editor-history");
    window.until(|w| w.find("history-missing").is_some());
    assert!(window.find("history-create").is_none());
}

#[test]
fn stale_access_or_head_cannot_authorize_a_history_write() {
    use prompthub_core::commands::{
        security::security_change_master_password,
        version::{prompt_version_create_at, prompt_version_rollback_at},
    };
    let dir = tempfile::tempdir().unwrap();
    let state = startup::open(dir.path()).unwrap();
    let password = "synthetic history passphrase";
    security_set_master_password(password.into(), &state).unwrap();
    let id = prompt_create(
        PromptCreate {
            title: "Private".into(),
            is_private: Some(true),
            user_prompt: "@@First@@".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;
    let public = prompt_update(
        id.clone(),
        PromptUpdate {
            user_prompt: Some("Published".into()),
            is_private: Some(false),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let prior = state.authorization_snapshot().unwrap();
    let mut window = Window::new(state.state.clone(), by_title());
    window.key(&format!("prompt-row-{id}"), "Enter");
    window.until(|w| w.find("editor-body").is_some());
    window.press("editor-history");
    window.until(|w| w.find("history-v1").is_some());
    window.press("history-v1");
    assert!(window.text.values().any(|s| s.contains("@@First@@")));
    window.press("history-restore");
    security_change_master_password(password.into(), "new isolated test password".into(), &state)
        .unwrap();
    let rekeyed = stored_history(&state);
    window.press("history-confirm");
    assert!(window.find("history-confirm").is_none());
    let denied = prompt_version_rollback_at(&id, 1, 2, prior, &state);
    assert!(matches!(denied, Err(e) if e.code_str() == "UNAUTHORIZED"));
    let denied = prompt_version_create_at(&id, "outdated".into(), 2, prior, &state);
    assert!(matches!(denied, Err(e) if e.code_str() == "UNAUTHORIZED"));
    assert!(stored_history(&state) == rekeyed);
    assert!(prompt_get(id.clone(), &state).unwrap() == public);
    window.until(|w| w.find("history-v1").is_some());
    window.press("editor-lock");
    assert!(!window.text.values().any(|s| s.contains("@@First@@")));
    window.until(|w| w.find("history-locked").is_some());
    drop(window);
    prompthub_core::commands::security::security_unlock(
        "new isolated test password".into(),
        &state,
    )
    .unwrap();
    let fresh = state.authorization_snapshot().unwrap();
    let restored = prompt_version_rollback_at(&id, 1, 2, fresh, &state).unwrap();
    assert!(restored.is_private && restored.user_prompt == "@@First@@");
    let links = prompthub_core::commands::prompt::reference_list(id.clone(), &state).unwrap();
    assert_eq!(links.outgoing[0].token_title, "First");
    assert!(stored_history(&state)[..2] == rekeyed);
    let conflict = prompt_version_rollback_at(&id, 2, 2, fresh, &state);
    assert!(matches!(conflict, Err(e) if e.code_str() == "CONFLICT"));
    let conflict = prompt_version_create_at(&id, "stale".into(), 2, fresh, &state);
    assert!(matches!(conflict, Err(e) if e.code_str() == "CONFLICT"));
    assert!(prompt_get(id, &state).unwrap() == restored);
}

#[test]
fn displaying_a_different_prompt_discards_a_delayed_history_read() {
    use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
    let dir = tempfile::tempdir().unwrap();
    let state = startup::open(dir.path()).unwrap();
    let add = |title: &str| {
        prompt_create(
            PromptCreate {
                title: title.into(),
                user_prompt: format!("Body {title}"),
                ..Default::default()
            },
            &state,
        )
        .unwrap()
        .id
    };
    let first = add("First");
    let second = add("Second");
    let mut window = Window::new(state.state.clone(), by_title());
    window.key(&format!("prompt-row-{first}"), "Enter");
    window.until(|w| w.find("editor-body").is_some());

    let pool = state.pool.lock().unwrap().clone().unwrap();
    let mut held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    let (seen, started) = mpsc::channel();
    let (release, resume) = mpsc::channel();
    let mut pause = Some((seen, resume));
    let db = held.pop().unwrap();
    db.authorizer(Some(move |ctx: AuthContext<'_>| {
        if matches!(
            ctx.action,
            AuthAction::Read {
                table_name: "prompt_versions",
                ..
            }
        ) && let Some((seen, resume)) = pause.take()
        {
            seen.send(()).unwrap();
            resume.recv_timeout(Duration::from_secs(5)).unwrap();
        }
        Authorization::Allow
    }));
    drop(db);
    window.press("editor-history");
    started.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(window.find("history-loading").is_some());
    window.press("editor-close");
    drop(held);
    window.key(&format!("prompt-row-{second}"), "Enter");
    window.until(|w| w.find("editor-body").is_some());
    window.press("editor-history");
    window.until(|w| w.find("history-v1").is_some());
    release.send(()).unwrap();
    let released: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    drop(released);
    window.render();
    assert!(window.text.values().any(|s| s.contains("Body Second")));
    assert!(!window.text.values().any(|s| s.contains("Body First")));
}

#[test]
fn comparison_identifies_ordered_chat_variable_reference_and_metadata_changes() {
    let dir = tempfile::tempdir().unwrap();
    let state = startup::open(dir.path()).unwrap();
    let messages = vec![
        PromptMessage {
            role: "user".into(),
            content: "Question".into(),
        },
        PromptMessage {
            role: "assistant".into(),
            content: "Answer".into(),
        },
    ];
    let id = prompt_create(
        PromptCreate {
            title: "Before".into(),
            messages: Some(messages.clone()),
            user_prompt: "intro\n@@Old@@\nend".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;
    prompt_update(
        id.clone(),
        PromptUpdate {
            title: Some("New".into()),
            messages: Some(messages.into_iter().rev().collect()),
            system_prompt: Some("System content".into()),
            user_prompt: Some("intro\n@@New@@\nend".into()),
            variables: Some(vec![Variable {
                name: "who".into(),
                r#type: "select".into(),
                required: true,
                label: Some("選択".into()),
                default_value: Some("A".into()),
                options: Some(vec!["A".into(), "B".into()]),
            }]),
            source: Some("example".into()),
            notes: Some("notes".into()),
            description: Some("description".into()),
            tags: Some(vec!["tag".into()]),
            images: Some(vec!["picture.png".into()]),
            videos: Some(vec!["clip.mp4".into()]),
            is_pinned: Some(true),
            is_favorite: Some(true),
            last_ai_response: Some("response".into()),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let mut window = Window::new(state.state.clone(), by_title());
    window.key(&format!("prompt-row-{id}"), "Enter");
    window.until(|w| w.find("editor-message-0").is_some());
    window.press("editor-history");
    window.until(|w| w.find("history-diff").is_some());
    // NSH can cull the end of a long scroll pane. Collect accessible
    // readouts as a keyboard reader travels through its visible ranges.
    let mut readouts = HashMap::new();
    let (_, content, _, _) = window
        .core
        .scroll_listener(window.id("editor-scroll"))
        .unwrap();
    for offset in (0..content.height.0.ceil() as usize).step_by(320) {
        window.scroll_to("editor-scroll", offset as f32);
        for node in window.nodes.values() {
            if let Some(id) = node.test_id.as_deref()
                && (id.starts_with("history-added-") || id.starts_with("history-removed-"))
            {
                readouts.insert(
                    id.to_owned(),
                    node.accessibility.label.as_deref().unwrap().to_owned(),
                );
            }
        }
    }
    let includes = |side: &str, field: &str, value: &str| {
        assert!(
            readouts.iter().any(|(id, text)| id.starts_with(side)
                && text.contains(field)
                && text.contains(value)),
            "missing {side} {field} in {} readouts",
            readouts.len()
        );
    };
    includes("history-removed", "Message 1", "User: Question");
    includes("history-removed", "Message 2", "Assistant: Answer");
    includes("history-removed", "References", "Old");
    for (field, value) in [
        ("Title", "New"),
        ("Description", "description"),
        ("Message 1", "Assistant: Answer"),
        ("Message 2", "User: Question"),
        ("System prompt", "System content"),
        ("User prompt", "@@New@@"),
        ("References", "New"),
        ("Variables", "選択"),
        ("Variables", "A / B"),
        ("Variables", "Required: Yes"),
        ("Image", "picture.png"),
        ("Video", "clip.mp4"),
        ("Source", "example"),
        ("Notes", "notes"),
        ("Tags", "tag"),
        ("Pinned", "Yes"),
        ("Favorite", "Yes"),
        ("AI response", "response"),
    ] {
        includes("history-added", field, value);
    }
    assert!(!readouts.values().any(|s| s.contains("intro")));
}

fn stored_history(state: &AppState) -> Vec<Vec<rusqlite::types::Value>> {
    let conn = state.pool.lock().unwrap().as_ref().unwrap().get().unwrap();
    let mut stmt = conn
        .prepare("SELECT * FROM prompt_versions ORDER BY version")
        .unwrap();
    let columns = stmt.column_count();
    stmt.query_map([], |row| (0..columns).map(|i| row.get(i)).collect())
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
fn named_snapshot_and_confirmed_restore_append_without_rewriting_history() {
    let dir = tempfile::tempdir().unwrap();
    let state = startup::open(dir.path()).unwrap();
    let kind = prompt_type_create(
        PromptTypeCreate {
            name: "Storyboard".into(),
            base_kind: "image".into(),
        },
        &state,
    )
    .unwrap();
    let old = prompt_create(
        PromptCreate {
            title: "Scenes".into(),
            prompt_type: Some("image".into()),
            type_definition_id: Some(kind.id.clone()),
            user_prompt: "Before".into(),
            tags: Some(vec!["film".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let id = &old.id;
    let latest = prompt_update(
        id.clone(),
        PromptUpdate {
            title: Some("Draft".into()),
            prompt_type: Some("text".into()),
            type_definition_id: Some(None),
            user_prompt: Some("After".into()),
            tags: Some(vec!["book".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let desktop = commands::Workbench(nsh_core::element::Environment {
        os: nsh_core::platform::Os::Windows,
        idiom: nsh_core::platform::Idiom::Desktop,
        screen_reader: true,
        ..Default::default()
    });
    let mut window = Window::with_context(
        state.state.clone(),
        by_title(),
        EngineContext::default().with(desktop),
    );
    window.key(&format!("prompt-row-{id}"), "Enter");
    window.until(|w| w.find("editor-body").is_some());
    window.press("editor-history");
    window.until(|w| w.find("history-v2").is_some());
    let first = stored_history(&state);
    window.type_value("history-note", &"画".repeat(1001));
    window.press("history-create");
    assert!(window.find("history-invalid").is_some());
    assert!(stored_history(&state) == first);
    window.type_value("history-note", &"画".repeat(1000));
    window.press("history-create");
    window.until(|w| w.find("history-v3").is_some());
    let before = stored_history(&state);
    assert!(before[..2] == first);
    let list = prompt_version_list(id.clone(), &state).unwrap();
    assert_eq!(list[2].note, Some("画".repeat(1000)));
    assert_eq!(list[2].source_action, PromptRevisionSource::Manual);
    assert_eq!(list[2].parent_revision_id, Some(list[1].id.clone()));
    window.press("history-v1");
    window.type_value("editor-title", "Unsaved");
    assert!(window.find("history-restore").is_none());
    assert!(window.find("history-create").is_none());
    window.type_value("editor-title", &latest.title);
    window.press("history-restore");
    assert_eq!(window.focus, Some(window.id("editor-cancel")));
    window.editor_command("escape");
    assert!(window.find("history-confirm").is_none());
    assert_eq!(window.focus, Some(window.id("history-restore")));
    assert!(stored_history(&state) == before);
    let db = state.pool.lock().unwrap().as_ref().unwrap().get().unwrap();
    db.execute_batch("CREATE TRIGGER deny_rollback BEFORE INSERT ON prompt_versions BEGIN SELECT RAISE(ABORT,'denied'); END;").unwrap();
    window.press("history-restore");
    window.press("history-confirm");
    window.until(|w| w.find("history-write-failed").is_some());
    assert!(stored_history(&state) == before);
    let current = prompt_get(id.clone(), &state).unwrap();
    assert_eq!(
        (current.title, current.user_prompt, current.current_version),
        (latest.title, latest.user_prompt, 3)
    );
    assert_eq!(window.text[&window.id("editor-title")], "Draft");
    db.execute_batch("DROP TRIGGER deny_rollback").unwrap();
    drop(db);
    window.press("history-restore");
    window.press("history-confirm");
    window.until(|w| w.find("history-confirm").is_none() && w.find("history-v3").is_none());
    assert_eq!(window.text[&window.id("editor-body")], "Before");
    window.press("editor-close");
    let row = format!("prompt-row-{id}");
    window.until(|w| w.find(&row).is_some() && w.label(&row).contains("Scenes"));
    let restored = prompt_get(id.clone(), &state).unwrap();
    assert_eq!(restored.prompt_type, PromptType::Image);
    assert_eq!(restored.type_definition_id, Some(kind.id));
    assert_eq!(restored.tags, ["film"]);
    assert_eq!(restored.current_version, 4);
    assert!(stored_history(&state)[..3] == before);
    let versions = prompt_version_list(id.clone(), &state).unwrap();
    assert_eq!(versions[3].version, 4);
    assert_eq!(versions[3].source_action, PromptRevisionSource::Rollback);
    assert_eq!(versions[3].parent_revision_id, Some(versions[0].id.clone()));
    assert_eq!(versions[3].type_definition, versions[0].type_definition);
    window.key(&format!("prompt-row-{id}"), "Enter");
    window.until(|w| w.find("editor-body").is_some());
    assert_eq!(window.text[&window.id("editor-title")], "Scenes");
    assert_eq!(window.text[&window.id("editor-body")], "Before");
}

#[test]
fn locked_private_revision_of_public_prompt_cannot_be_restored() {
    let dir = tempfile::tempdir().unwrap();
    let state = startup::open(dir.path()).unwrap();
    security_set_master_password("isolated history test".into(), &state).unwrap();
    let id = prompt_create(
        PromptCreate {
            title: "Now public".into(),
            user_prompt: "Earlier protected body".into(),
            is_private: Some(true),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;
    {
        let mut window = Window::new(state.state.clone(), by_title());
        window.key(&format!("prompt-row-{id}"), "Enter");
        window.until(|w| w.find("editor-playground").is_some());
        window.press("editor-playground");
        window.until(|w| w.find("play-profiles").is_some());
        window.press("play-profiles");
        window.type_value("play-name", "Private echo");
        window.press("play-save");
        window.until(|w| w.find("play-profile-0").is_some());
        window.press("play-setup");
        window.press("play-run");
        window.until(|w| w.find("play-output").is_some() && w.find("play-result").is_some());
        assert_eq!(
            window.text[&window.id("play-output")],
            "Earlier protected body"
        );
    }
    let public = prompt_update(
        id.clone(),
        PromptUpdate {
            is_private: Some(false),
            user_prompt: Some("Public draft".into()),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    security_lock(&state).unwrap();
    let old = stored_history(&state);
    assert!(
        matches!(prompt_version_rollback(id.clone(), 1, &state), Err(e) if e.code_str() == "UNAUTHORIZED")
    );
    assert!(prompt_get(id.clone(), &state).unwrap() == public);
    assert!(stored_history(&state) == old);
    let mut window = Window::new(state.state.clone(), by_title());
    window.key(&format!("prompt-row-{id}"), "Enter");
    window.until(|w| w.find("editor-body").is_some());
    window.press("editor-history");
    window.until(|w| w.find("history-v1").is_some());
    window.press("history-v1");
    assert!(window.find("history-locked").is_some());
    assert!(window.find("history-restore").is_none());
    window.press("editor-playground");
    window.until(|w| w.find("play-history").is_some());
    window.press("play-history");
    window.until(|w| w.find("play-record-0").is_some());
    window.press("play-record-0");
    window.until(|w| w.find("play-result").is_some() || w.find("play-locked").is_some());
    assert!(window.find("play-again").is_none());
    assert!(window.find("play-output").is_none());
    assert!(window.find("play-locked").is_some());
    assert!(
        !window
            .text
            .values()
            .any(|s| s.contains("protected body") || s.contains("ENC::"))
    );
}
