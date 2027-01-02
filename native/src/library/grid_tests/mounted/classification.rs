use super::*;
use nsh_core::{
    Checked, ContextMenuEvent, PointerType,
    desktop::{WindowMode, WindowPlacement, WindowState},
    keymap::Modifiers,
};
use prompthub_core::{
    commands::{
        prompt::{prompt_counts, prompt_create, prompt_get, prompt_update},
        security::{security_lock, security_set_master_password, security_unlock},
    },
    services::prompt::{PromptCreate, PromptUpdate},
};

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
    Window::with_context(
        state,
        query,
        extra
            .with(commands::Workbench(desktop_env(true)))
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

fn type_into(w: &mut Window, name: &str, value: &str, count: u32) {
    let id = w.id(name);
    w.core.input_changed(id, value, count);
    w.core.component_event(
        id,
        EventKind::ChangeText,
        &EventPayload::Text {
            text: value.into(),
            count,
        },
    );
    w.render();
}

#[test]
fn single_target_set_classification_prepopulates_dedups_and_preserves_multiselect() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let key = "Classification-Single-101";
    security_set_master_password(key.into(), &state).unwrap();
    security_unlock(key.into(), &state).unwrap();

    let p0 = prompt_create(
        PromptCreate {
            title: "Alpha One".into(),
            user_prompt: "body 0".into(),
            agents: Some(vec!["Cursor".into()]),
            models: Some(vec!["GPT-5.4".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let p1 = prompt_create(
        PromptCreate {
            title: "Beta Two".into(),
            user_prompt: "body 1".into(),
            agents: Some(vec!["CustomBot".into()]),
            models: Some(vec!["Local-Qwen3".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let p2 = prompt_create(
        PromptCreate {
            title: "Gamma Three".into(),
            user_prompt: "body 2".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let p3 = prompt_create(
        PromptCreate {
            title: "Delta Four".into(),
            user_prompt: "body 3".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let secret = prompt_create(
        PromptCreate {
            title: "Zeta Secret".into(),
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

    // Outside Multi-select: single-target Set Agents / Models… pre-populates
    // current values, shows curated presets + library-used custom values, and
    // normalizes/deduplicates custom input case-insensitively.
    right_click(&mut w, &row(&p0.id), point(px(260.), px(200.)));
    assert_eq!(
        w.label("context-menu-classification"),
        "Set Agents / Models…"
    );
    w.press("context-menu-classification");
    assert!(w.find("organize-dialog").is_some());
    assert!(w.find("organize-target-title").is_some());
    assert!(w.find("organize-count").is_none());
    assert!(w.find("organize-agent-mode").is_none());
    assert!(w.find("organize-model-mode").is_none());

    // Pre-populated chips & suggestions.
    assert!(w.find("organize-agent-chip-Cursor").is_some());
    assert!(w.find("organize-model-chip-GPT-5.4").is_some());
    assert!(w.find("organize-agent-preset-Claude Code").is_some());
    assert!(w.find("organize-agent-used-CustomBot").is_some());
    assert!(w.find("organize-model-preset-Claude Opus 4.6").is_some());
    assert!(w.find("organize-model-used-Local-Qwen3").is_some());

    // Remove pre-populated Cursor chip, select preset + library-used + custom with dupes.
    w.press("organize-agent-chip-Cursor");
    assert!(w.find("organize-agent-chip-Cursor").is_none());
    w.press("organize-agent-preset-Claude Code");
    w.press("organize-agent-used-CustomBot");
    type_into(
        &mut w,
        "organize-agent-input",
        "  codex , MyAgent , myagent , CLAUDE CODE ",
        1,
    );
    w.press("organize-agent-add");
    assert!(w.find("organize-agent-chip-Claude Code").is_some());
    assert!(w.find("organize-agent-chip-CustomBot").is_some());
    assert!(w.find("organize-agent-chip-Codex").is_some());
    assert!(w.find("organize-agent-chip-MyAgent").is_some());

    // Add model preset and library-used model.
    w.press("organize-model-used-Local-Qwen3");
    type_into(&mut w, "organize-model-input", " deepseek r1 , gpt-5.4 ", 1);
    w.press("organize-model-add");
    w.press("organize-confirm");
    w.until(|w| w.find("organize-dialog").is_none() && w.settled());

    let updated = prompt_get(p0.id.clone(), &state).unwrap();
    assert_eq!(
        updated.agents,
        vec!["Claude Code", "CustomBot", "Codex", "MyAgent"]
    );
    assert_eq!(
        updated.models,
        vec!["GPT-5.4", "Local-Qwen3", "DeepSeek R1"]
    );
    assert!(w.find("batch-count").is_none());
    assert_eq!(w.focus, Some(w.id(&row(&p0.id))));

    let counts = prompt_counts(&state).unwrap();
    assert_eq!(counts.agents.get("CustomBot").copied(), Some(2));
    assert_eq!(counts.agents.get("MyAgent").copied(), Some(1));
    assert_eq!(counts.models.get("DeepSeek R1").copied(), Some(1));

    // Re-opening Set Agents / Models… on another prompt reflects live refreshed PromptCounts
    // (newly created custom value "MyAgent" now appears under library-used suggestions).
    right_click(&mut w, &row(&p1.id), point(px(260.), px(200.)));
    w.press("context-menu-classification");
    w.until(|w| w.find("organize-agent-used-MyAgent").is_some());
    assert_eq!(w.label("organize-agent-used-MyAgent"), "MyAgent · 1");
    w.press("organize-cancel");
    assert_eq!(w.focus, Some(w.id(&row(&p1.id))));

    // Grid view also supports Set Agents / Models… from Prompt Context Menu and preserves focus.
    w.press("layout-grid");
    w.until(|w| w.find(&format!("prompt-card-{}", p0.id)).is_some() && w.settled());
    let card0 = format!("prompt-card-{}", p0.id);
    right_click(&mut w, &card0, point(px(260.), px(200.)));
    assert_eq!(
        w.label("context-menu-classification"),
        "Set Agents / Models…"
    );
    w.press("context-menu-classification");
    assert!(w.find("organize-agent-chip-MyAgent").is_some());
    w.press("organize-cancel");
    assert_eq!(w.focus, Some(w.id(&card0)));
    w.press("layout-list");
    w.until(|w| w.find(&row(&p0.id)).is_some() && w.settled());

    // Enter Multi-select: check p0 (page 1) and p2 (page 2) -> Selected: 2 · Off page: 1.
    w.press("batch-toggle");
    w.invoke(&row(&p0.id));
    w.press("page-next");
    w.until(|w| w.find(&row(&p2.id)).is_some() && w.settled());
    w.invoke(&row(&p2.id));
    assert_eq!(w.label("batch-count"), "Selected: 2 · Off page: 1");

    // Unchecked prompt p3: cancel preserves checked selection and restores focus to p3.
    right_click(&mut w, &row(&p3.id), point(px(260.), px(200.)));
    assert_eq!(
        w.label("context-menu-classification"),
        "Set Agents / Models…"
    );
    w.press("context-menu-classification");
    assert!(w.find("organize-dialog").is_some());
    assert!(w.find("organize-count").is_none());
    w.press("organize-cancel");
    assert!(w.find("organize-dialog").is_none());
    assert_eq!(w.label("batch-count"), "Selected: 2 · Off page: 1");
    assert_eq!(w.focus, Some(w.id(&row(&p3.id))));

    // Unchecked prompt p3: confirm updates ONLY p3 and preserves checked selection (incl. off-page).
    right_click(&mut w, &row(&p3.id), point(px(260.), px(200.)));
    w.press("context-menu-classification");
    w.press("organize-agent-preset-Windsurf");
    w.press("organize-model-preset-Gemini 2.5 Pro");
    w.press("organize-confirm");
    w.until(|w| w.find("organize-dialog").is_none() && w.settled());

    assert_eq!(w.label("batch-count"), "Selected: 2 · Off page: 1");
    assert_eq!(
        prompt_get(p3.id.clone(), &state).unwrap().agents,
        vec!["Windsurf"]
    );
    assert_eq!(
        prompt_get(p3.id.clone(), &state).unwrap().models,
        vec!["Gemini 2.5 Pro"]
    );
    assert!(prompt_get(p2.id.clone(), &state).unwrap().agents.is_empty());
    assert_eq!(
        prompt_get(p0.id.clone(), &state).unwrap().agents,
        vec!["Claude Code", "CustomBot", "Codex", "MyAgent"]
    );

    // Unchecked locked private prompt on page 3 keeps Set Agents / Models… disabled.
    w.press("page-next");
    w.until(|w| w.find(&row(&secret.id)).is_some() && w.settled());
    right_click(&mut w, &row(&secret.id), point(px(260.), px(200.)));
    assert!(
        w.nodes[&w.id("context-menu-classification")]
            .accessibility
            .state
            .disabled
    );
    let _ = p1;
}

#[test]
fn batch_classification_via_context_menu_and_toolbar_supports_add_replace_validation_and_off_page_counts()
 {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();

    let p0 = prompt_create(
        PromptCreate {
            title: "Alpha One".into(),
            user_prompt: "a".into(),
            agents: Some(vec!["Cursor".into()]),
            models: Some(vec!["GPT-5.4".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let p1 = prompt_create(
        PromptCreate {
            title: "Beta Two".into(),
            user_prompt: "b".into(),
            agents: Some(vec!["CustomBot".into()]),
            models: Some(vec!["DeepSeek V3".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let p2 = prompt_create(
        PromptCreate {
            title: "Gamma Three".into(),
            user_prompt: "c".into(),
            agents: Some(vec!["OpenCode".into()]),
            models: Some(vec!["Claude Opus 4.6".into()]),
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
    let row = |id: &str| format!("prompt-row-{id}");

    // Enter Multi-select and check p0 (page 1) and p2 (page 2) -> Selected: 2 · Off page: 1.
    w.press("batch-toggle");
    assert_eq!(w.label("batch-classify"), "Set Agents / Models…");
    assert!(
        w.nodes[&w.id("batch-classify")]
            .accessibility
            .state
            .disabled
    );

    w.invoke(&row(&p0.id));
    w.press("page-next");
    w.until(|w| w.find(&row(&p2.id)).is_some() && w.settled());
    w.invoke(&row(&p2.id));
    assert_eq!(w.label("batch-count"), "Selected: 2 · Off page: 1");
    assert_eq!(
        w.label("batch-classify"),
        "Set Agents / Models for 2 prompts…"
    );
    assert!(
        w.text
            .values()
            .any(|caption| caption == "Set Agents / Models for 2 prompts…"),
        "batch toolbar button should show count visibly at default scale"
    );
    assert!(
        !w.nodes[&w.id("batch-classify")]
            .accessibility
            .state
            .disabled
    );

    // Checked context menu exposes count-labeled batch Set Agents / Models… item.
    right_click(&mut w, &row(&p2.id), point(px(260.), px(200.)));
    assert_eq!(
        w.label("context-menu-batch-classification"),
        "Set Agents / Models for 2 prompts…"
    );
    w.press("context-menu-batch-classification");
    assert!(w.find("organize-dialog").is_some());
    assert_eq!(w.text[&w.id("organize-count")], "Selected: 2 · Off page: 1");
    assert_eq!(
        w.nodes[&w.id("organize-agent-mode-add")]
            .accessibility
            .state
            .pressed,
        Some(Checked::True)
    );
    assert_eq!(
        w.nodes[&w.id("organize-model-mode-add")]
            .accessibility
            .state
            .pressed,
        Some(Checked::True)
    );

    // Empty submit in Add mode rejects inline with validation guidance.
    w.press("organize-confirm");
    assert!(w.find("organize-dialog").is_some());
    assert_eq!(
        w.text[&w.id("organize-status")],
        "Choose at least one Agent or Model change."
    );

    // Add mode on Agents only ("Codex") leaves existing Models untouched.
    w.press("organize-agent-preset-Codex");
    assert!(w.find("organize-status").is_none());
    w.press("organize-confirm");
    w.until(|w| w.find("organize-dialog").is_none() && w.settled());

    assert_eq!(
        prompt_get(p0.id.clone(), &state).unwrap().agents,
        vec!["Cursor", "Codex"]
    );
    assert_eq!(
        prompt_get(p0.id.clone(), &state).unwrap().models,
        vec!["GPT-5.4"]
    );
    assert_eq!(
        prompt_get(p2.id.clone(), &state).unwrap().agents,
        vec!["OpenCode", "Codex"]
    );
    assert_eq!(
        prompt_get(p2.id.clone(), &state).unwrap().models,
        vec!["Claude Opus 4.6"]
    );
    // Unchecked p1 is completely untouched.
    assert_eq!(
        prompt_get(p1.id.clone(), &state).unwrap().agents,
        vec!["CustomBot"]
    );
    assert_eq!(w.label("batch-count"), "Selected: 0 · Off page: 0");

    // Now invoke from the Multi-select batch toolbar: Replace Agents with ["Claude Code"]
    // and clear Models (Replace with empty list) on p0 (off-page) and p2 (on-page).
    w.invoke(&row(&p2.id));
    w.press("page-previous");
    w.until(|w| w.find(&row(&p0.id)).is_some() && w.settled());
    w.invoke(&row(&p0.id));
    assert_eq!(w.label("batch-count"), "Selected: 2 · Off page: 1");

    w.press("batch-classify");
    assert!(w.find("organize-dialog").is_some());
    assert_eq!(w.text[&w.id("organize-count")], "Selected: 2 · Off page: 1");
    w.press("organize-agent-mode-replace");
    w.press("organize-agent-preset-Claude Code");
    w.press("organize-model-mode-replace");
    w.press("organize-confirm");
    w.until(|w| w.find("organize-dialog").is_none() && w.settled());

    assert_eq!(
        prompt_get(p0.id.clone(), &state).unwrap().agents,
        vec!["Claude Code"]
    );
    assert!(prompt_get(p0.id.clone(), &state).unwrap().models.is_empty());
    assert_eq!(
        prompt_get(p2.id.clone(), &state).unwrap().agents,
        vec!["Claude Code"]
    );
    assert!(prompt_get(p2.id.clone(), &state).unwrap().models.is_empty());
    assert_eq!(
        prompt_get(p1.id.clone(), &state).unwrap().models,
        vec!["DeepSeek V3"]
    );
    let counts = prompt_counts(&state).unwrap();
    assert_eq!(counts.agents.get("Claude Code").copied(), Some(2));
    assert_eq!(counts.unassigned_models, 2);
}

#[test]
fn batch_classification_rejects_locked_private_atomically_handles_conflict_and_revocation() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let key = "Classification-BatchLock-101";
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

    let writes = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut w = workbench_window_with(
        state.state.clone(),
        SearchQuery {
            limit: Some(2),
            ..by_title()
        },
        EngineContext::default().with(commands::TrackWrites(writes.clone())),
    );
    let row = |id: &str| format!("prompt-row-{id}");

    // Check pub_a (page 1) and secret (page 2, locked private).
    w.press("batch-toggle");
    w.invoke(&row(&pub_a.id));
    w.press("page-next");
    w.until(|w| w.find(&row(&secret.id)).is_some() && w.settled());
    w.invoke(&row(&secret.id));
    assert_eq!(w.label("batch-count"), "Selected: 2 · Off page: 1");

    // Checked locked private prompt still enables batch Set Agents / Models… menu item.
    right_click(&mut w, &row(&secret.id), point(px(260.), px(200.)));
    assert!(
        !w.nodes[&w.id("context-menu-batch-classification")]
            .accessibility
            .state
            .disabled
    );
    w.press("context-menu-batch-classification");
    w.press("organize-agent-preset-Codex");
    w.press("organize-confirm");
    w.until(|w| {
        w.find("organize-status").is_some()
            && w.text[&w.id("organize-status")]
                .to_lowercase()
                .contains("unlock")
    });
    // Atomic rollback: pub_a was NOT modified and ALL checked IDs remain intact.
    assert!(
        prompt_get(pub_a.id.clone(), &state)
            .unwrap()
            .agents
            .is_empty()
    );
    assert_eq!(w.label("batch-count"), "Selected: 2 · Off page: 1");
    w.press("organize-cancel");
    assert_eq!(w.focus, Some(w.id(&row(&secret.id))));

    // Also test off-page locked private rejection when triggered from toolbar on page 1.
    w.press("page-previous");
    w.until(|w| w.find(&row(&pub_a.id)).is_some() && w.settled());
    w.press("batch-classify");
    w.press("organize-model-preset-GPT-5.4");
    w.press("organize-confirm");
    w.until(|w| {
        w.find("organize-status").is_some()
            && w.text[&w.id("organize-status")]
                .to_lowercase()
                .contains("unlock")
    });
    assert!(
        prompt_get(pub_a.id.clone(), &state)
            .unwrap()
            .models
            .is_empty()
    );
    assert_eq!(w.label("batch-count"), "Selected: 2 · Off page: 1");
    w.press("organize-cancel");
    assert_eq!(w.focus, Some(w.id("batch-classify")));

    // Uncheck secret, check pub_b, then trigger optimistic version CONFLICT on pub_b.
    w.press("page-next");
    w.until(|w| w.find(&row(&secret.id)).is_some() && w.settled());
    w.invoke(&row(&secret.id));
    w.press("page-previous");
    w.until(|w| w.find(&row(&pub_b.id)).is_some() && w.settled());
    w.invoke(&row(&pub_b.id));
    assert_eq!(w.label("batch-count"), "Selected: 2 · Off page: 0");

    w.press("batch-classify");
    w.press("organize-agent-preset-Cursor");
    prompt_update(
        pub_b.id.clone(),
        PromptUpdate {
            tags: Some(vec!["concurrent".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    w.press("organize-confirm");
    w.until(|w| {
        w.find("organize-status").is_some()
            && w.text[&w.id("organize-status")].starts_with("Library changed.")
    });
    assert!(
        prompt_get(pub_a.id.clone(), &state)
            .unwrap()
            .agents
            .is_empty()
    );
    assert!(
        prompt_get(pub_b.id.clone(), &state)
            .unwrap()
            .agents
            .is_empty()
    );
    assert_eq!(w.label("batch-count"), "Selected: 2 · Off page: 0");
    w.press("organize-cancel");

    // Authorization-generation revocation during open dialog blocks stale writes cleanly.
    w.press("search-refresh");
    w.until(|w| w.settled() && w.find(&row(&pub_a.id)).is_some());
    w.press("batch-clear");
    w.invoke(&row(&pub_a.id));
    w.press("batch-classify");
    w.press("organize-agent-preset-Antigravity");
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let blocker = pool.get().unwrap();
    blocker.execute_batch("BEGIN IMMEDIATE;").unwrap();
    w.press("organize-confirm");
    security_unlock(key.into(), &state).unwrap();
    security_lock(&state).unwrap();
    blocker.execute_batch("ROLLBACK;").unwrap();
    drop(blocker);
    w.until(|w| {
        !writes.load(std::sync::atomic::Ordering::Relaxed)
            && w.find("organize-dialog").is_none()
            && w.settled()
    });
    assert!(
        prompt_get(pub_a.id.clone(), &state)
            .unwrap()
            .agents
            .is_empty()
    );
}

fn focus_node(w: &mut Window, name: &str) {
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

fn set_composing(w: &mut Window, name: &str, composing: bool) {
    let id = w.id(name);
    let payload = EventPayload::Map(vec![("composing", nsh_core::PayloadValue::Bool(composing))]);
    assert!(
        w.core
            .component_event(id, EventKind::CompositionChange, &payload)
    );
    w.render();
}

fn trigger_escape(w: &mut Window) -> bool {
    let Some(cmd) = w
        .bindings
        .find(
            nsh_core::keymap::Keystroke::parse_with("escape", false).unwrap(),
            true,
            false,
        )
        .fired()
    else {
        return false;
    };
    w.core.component_event(
        nsh_core::ROOT_ID,
        EventKind::KeyCommand,
        &EventPayload::Value(nsh_core::PayloadValue::Number(cmd as f64)),
    );
    w.render();
    true
}

#[test]
fn classification_dialog_enforces_keyboard_and_ime_composition_safety() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let p0 = prompt_create(
        PromptCreate {
            title: "Alpha IME".into(),
            user_prompt: "body".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();

    let mut w = workbench_window(state.state.clone(), by_title());
    let row0 = format!("prompt-row-{}", p0.id);

    // Open via Shift+F10 keyboard trigger and navigate to Set Agents / Models….
    focus_node(&mut w, &row0);
    send_key(
        &mut w,
        &row0,
        "F10",
        Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    w.until(|w| w.find("context-menu-classification").is_some());
    w.press("context-menu-classification");
    assert!(w.find("organize-dialog").is_some());
    assert_eq!(w.focus, Some(w.id("organize-agent-input")));

    // While IME composition is active: Escape does not dismiss, Add & presets &
    // Confirm do not mutate or submit.
    set_composing(&mut w, "organize-agent-input", true);
    type_into(&mut w, "organize-agent-input", "zhong", 1);
    assert!(!trigger_escape(&mut w));
    assert!(w.find("organize-dialog").is_some());
    assert!(
        w.nodes[&w.id("organize-agent-add")]
            .accessibility
            .state
            .disabled
    );
    w.press("organize-agent-preset-Codex");
    assert!(w.find("organize-agent-chip-Codex").is_none());
    w.press("organize-confirm");
    assert!(w.find("organize-dialog").is_some());
    assert!(prompt_get(p0.id.clone(), &state).unwrap().agents.is_empty());

    // After composition ends: Escape dismisses and restores focus directly to opener row.
    set_composing(&mut w, "organize-agent-input", false);
    assert!(trigger_escape(&mut w));
    assert!(w.find("organize-dialog").is_none());
    assert_eq!(w.focus, Some(w.id(&row0)));

    // Typing a custom value directly and pressing Confirm commits the uncommitted input.
    right_click(&mut w, &row0, point(px(260.), px(200.)));
    w.press("context-menu-classification");
    type_into(&mut w, "organize-agent-input", "中文代理", 2);
    type_into(&mut w, "organize-model-input", "gpt-5.4", 2);
    w.press("organize-confirm");
    w.until(|w| w.find("organize-dialog").is_none() && w.settled());
    let saved = prompt_get(p0.id.clone(), &state).unwrap();
    assert_eq!(saved.agents, vec!["中文代理"]);
    assert_eq!(saved.models, vec!["GPT-5.4"]);
    assert_eq!(w.focus, Some(w.id(&row0)));
}

#[test]
fn post_confirmation_focus_recovers_original_neighbor_empty_search_and_never_recycled_row() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let a = prompt_create(
        PromptCreate {
            title: "Alpha A".into(),
            user_prompt: "a".into(),
            agents: Some(vec!["Codex".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let b = prompt_create(
        PromptCreate {
            title: "Beta B".into(),
            user_prompt: "b".into(),
            agents: Some(vec!["Codex".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let c = prompt_create(
        PromptCreate {
            title: "Gamma C".into(),
            user_prompt: "c".into(),
            agents: Some(vec!["Codex".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();

    // Case 1: Invoking prompt leaves filtered view while unaffected neighbors survive ->
    // focuses nearest surviving neighbor (next preferred over previous at equal distance).
    let mut w = workbench_window(
        state.state.clone(),
        SearchQuery {
            agents: Some(vec!["Codex".into()]),
            ..by_title()
        },
    );
    let row = |id: &str| format!("prompt-row-{id}");
    assert_eq!(w.titles("prompt-row-"), [&a.id, &b.id, &c.id]);

    // Single-target: remove Codex from middle prompt B -> B leaves; C (next neighbor) gets focus.
    right_click(&mut w, &row(&b.id), point(px(260.), px(200.)));
    w.press("context-menu-classification");
    w.press("organize-agent-chip-Codex");
    w.press("organize-agent-preset-Cursor");
    w.press("organize-confirm");
    w.until(|w| {
        w.find("organize-dialog").is_none() && w.find(&row(&b.id)).is_none() && w.settled()
    });
    assert_eq!(w.titles("prompt-row-"), [&a.id, &c.id]);
    assert_eq!(w.focus, Some(w.id(&row(&c.id))));

    // Checked Multi-select context menu on C (replacing Codex with Windsurf) ->
    // C leaves while A survives -> focus lands on surviving neighbor A.
    w.press("batch-toggle");
    w.invoke(&row(&c.id));
    right_click(&mut w, &row(&c.id), point(px(260.), px(200.)));
    w.press("context-menu-batch-classification");
    w.press("organize-agent-mode-replace");
    w.press("organize-agent-preset-Windsurf");
    w.press("organize-confirm");
    w.until(|w| {
        w.find("organize-dialog").is_none() && w.find(&row(&c.id)).is_none() && w.settled()
    });
    assert_eq!(w.titles("prompt-row-"), [&a.id]);
    assert_eq!(w.focus, Some(w.id(&row(&a.id))));
    w.press("batch-toggle");

    // Case 2: The LAST matching prompt disappears from the filtered view after classification ->
    // refreshed page is empty -> focus falls back to search-input.
    right_click(&mut w, &row(&a.id), point(px(260.), px(200.)));
    w.press("context-menu-classification");
    w.press("organize-agent-chip-Codex");
    w.press("organize-agent-preset-OpenCode");
    w.press("organize-confirm");
    w.until(|w| {
        w.find("organize-dialog").is_none()
            && w.find(&row(&a.id)).is_none()
            && w.find("prompt-list").is_none()
            && w.settled()
    });
    assert_eq!(w.focus, Some(w.id("search-input")));
}

#[test]
fn post_confirmation_batch_never_focuses_recycled_row_and_handles_toolbar_focus() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let a = prompt_create(
        PromptCreate {
            title: "Alpha A".into(),
            user_prompt: "a".into(),
            agents: Some(vec!["Codex".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let b = prompt_create(
        PromptCreate {
            title: "Beta B".into(),
            user_prompt: "b".into(),
            agents: Some(vec!["Codex".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let c = prompt_create(
        PromptCreate {
            title: "Gamma C".into(),
            user_prompt: "c".into(),
            agents: Some(vec!["Codex".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();

    // Filtered page with limit=2: page 1 shows [A, B], page 2 has [C].
    // Replacing both A and B removes them; C shifts onto page 1.
    // Neither captured identity [A, B] survived, so focus MUST NOT land on recycled row C!
    let mut w = workbench_window(
        state.state.clone(),
        SearchQuery {
            agents: Some(vec!["Codex".into()]),
            limit: Some(2),
            ..by_title()
        },
    );
    let row = |id: &str| format!("prompt-row-{id}");
    assert_eq!(w.titles("prompt-row-"), [&a.id, &b.id]);

    w.press("batch-toggle");
    w.invoke(&row(&a.id));
    w.invoke(&row(&b.id));
    right_click(&mut w, &row(&a.id), point(px(260.), px(200.)));
    w.press("context-menu-batch-classification");
    w.press("organize-agent-mode-replace");
    w.press("organize-agent-preset-Cursor");
    w.press("organize-confirm");
    w.until(|w| {
        w.find("organize-dialog").is_none()
            && w.find(&row(&a.id)).is_none()
            && w.find(&row(&c.id)).is_some()
            && w.settled()
    });
    assert_eq!(w.titles("prompt-row-"), [&c.id]);
    assert_ne!(w.focus, Some(w.id(&row(&c.id))));
    assert_eq!(w.focus, Some(w.id("search-input")));

    // Toolbar invocation when page stays non-empty (Add model to C, keeping Codex):
    // restores focus to surviving toolbar control batch-toggle.
    w.invoke(&row(&c.id));
    w.press("batch-classify");
    w.press("organize-model-preset-GPT-5.4");
    w.press("organize-confirm");
    w.until(|w| w.find("organize-dialog").is_none() && w.settled());
    assert_eq!(w.titles("prompt-row-"), [&c.id]);
    assert_eq!(w.focus, Some(w.id("batch-toggle")));

    // Toolbar invocation when last matching prompt leaves filtered view:
    // refreshed page is empty -> focus lands on search-input!
    w.invoke(&row(&c.id));
    w.press("batch-classify");
    w.press("organize-agent-mode-replace");
    w.press("organize-agent-preset-Cursor");
    w.press("organize-confirm");
    w.until(|w| {
        w.find("organize-dialog").is_none() && w.find("prompt-list").is_none() && w.settled()
    });
    assert_eq!(w.focus, Some(w.id("search-input")));
}
