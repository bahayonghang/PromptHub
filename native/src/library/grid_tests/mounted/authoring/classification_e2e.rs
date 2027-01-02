use super::*;
use nsh_core::{
    ContextMenuEvent, PointerType,
    desktop::{WindowMode, WindowPlacement, WindowState},
    keymap::Modifiers,
};
use prompthub_core::{
    commands::{
        prompt::{prompt_counts, prompt_create, prompt_get, prompt_update},
        security::{security_lock, security_set_master_password, security_unlock},
        version::prompt_version_list,
    },
    models::PromptRevisionSource,
    services::prompt::{PromptCreate, PromptUpdate},
};

fn desktop_env() -> nsh_core::element::Environment {
    let bounds = Bounds::new(point(px(0.), px(0.)), size(px(1200.), px(800.)));
    let mut state = WindowState::new(bounds, WindowPlacement::new(WindowMode::Normal, bounds));
    state.focused = true;
    nsh_core::element::Environment {
        os: nsh_core::platform::Os::Windows,
        idiom: nsh_core::platform::Idiom::Desktop,
        reduce_motion: true,
        screen_reader: true,
        window_state: Some(state),
        ..Default::default()
    }
}

fn desktop_window(state: Arc<AppState>, query: SearchQuery) -> Window {
    Window::with_context(
        state,
        query,
        EngineContext::default()
            .with(commands::Workbench(desktop_env()))
            .with(commands::WatchAccess),
    )
}

fn right_click(w: &mut Window, id: &str) {
    let cell = w.id(&format!("prompt-cell-{id}"));
    let event = ContextMenuEvent::new(
        point(px(8.), px(8.)),
        point(px(260.), px(200.)),
        Modifiers::default(),
        Some(PointerType::Mouse),
    );
    assert!(w.core.component_event(
        cell,
        EventKind::ContextMenu,
        &EventPayload::ContextMenu(event),
    ));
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

fn collect_history_diff_readouts(window: &mut Window) -> HashMap<String, String> {
    let mut readouts = HashMap::new();
    let (_, content, _, _) = window
        .core
        .scroll_listener(window.id("editor-scroll"))
        .unwrap();
    for offset in (0..=content.height.0.ceil() as usize).step_by(240) {
        window.scroll_to("editor-scroll", offset as f32);
        for node in window.nodes.values() {
            if let Some(id) = node.test_id.as_deref()
                && (id.starts_with("history-added-") || id.starts_with("history-removed-"))
                && let Some(label) = node.accessibility.label.as_deref()
            {
                readouts.insert(id.to_owned(), label.to_owned());
            }
        }
    }
    readouts
}

#[test]
fn editor_inline_strip_and_metadata_sync_keep_tags_case_sensitive_guard_conflicts_and_isolate_discard()
 {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();

    // Seed library with custom agent/model and case-distinct tags so live counts feed suggestions.
    prompt_create(
        PromptCreate {
            title: "Library Seed".into(),
            user_prompt: "seed body".into(),
            agents: Some(vec!["AcmeBot".into()]),
            models: Some(vec!["Local-Llama".into()]),
            tags: Some(vec!["Review".into(), "review".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();

    let target = prompt_create(
        PromptCreate {
            title: "Sync Target".into(),
            user_prompt: "original body".into(),
            agents: Some(vec!["Codex".into()]),
            models: Some(vec!["GPT-5.4".into()]),
            tags: Some(vec!["Review".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();

    let mut w = desktop_window(state.state.clone(), by_title());
    let row = format!("prompt-row-{}", target.id);
    w.until(|w| w.find(&row).is_some() && w.settled());

    w.key(&row, "Enter");
    w.until(|w| w.find("editor-body").is_some());

    // 1. Content inline strip displays existing Agent, Model, and Tag chips plus `+` pickers.
    assert!(w.find("editor-classification-strip").is_some());
    assert!(w.find("editor-strip-agent-0").is_some());
    assert!(w.label("editor-strip-remove-agent-0").contains("Codex"));
    assert!(w.find("editor-strip-model-0").is_some());
    assert!(w.label("editor-strip-remove-model-0").contains("GPT-5.4"));
    assert!(w.find("editor-strip-tag-0").is_some());
    assert!(w.label("editor-strip-remove-tag-0").contains("Review"));

    // 2. Open inline `+ Agent` picker: verify presets + library-used + IME safety + Escape-closes-picker-first.
    w.press("editor-strip-add-agent");
    w.until(|w| {
        w.find("editor-strip-agent-input").is_some()
            && w.find("editor-strip-agent-preset-Claude Code").is_some()
            && w.find("editor-strip-agent-used-AcmeBot").is_some()
    });
    assert_eq!(w.focus, Some(w.id("editor-strip-agent-input")));

    // IME composition blocks preset toggles and submit.
    set_composing(&mut w, "editor-strip-agent-input", true);
    w.type_value("editor-strip-agent-input", "zhong");
    w.press("editor-strip-agent-preset-Claude Code");
    assert!(w.find("editor-strip-agent-1").is_none());
    set_composing(&mut w, "editor-strip-agent-input", false);

    // Escape dismisses ONLY the inline strip picker and restores focus to `+ Agent`.
    w.editor_command("escape");
    assert!(w.find("editor-strip-picker").is_none());
    assert!(w.find("prompt-editor").is_some());
    assert_eq!(w.focus, Some(w.id("editor-strip-add-agent")));

    // Reopen `+ Agent`: toggle preset, toggle library-used, enter trimmed/case-insensitive duplicates.
    w.press("editor-strip-add-agent");
    w.until(|w| w.find("editor-strip-agent-input").is_some());
    w.press("editor-strip-agent-preset-Claude Code");
    w.press("editor-strip-agent-used-AcmeBot");
    w.type_value(
        "editor-strip-agent-input",
        "  codex , CustomOne , customone , CLAUDE CODE ",
    );
    w.press("editor-strip-agent-submit");
    assert!(w.find("editor-strip-agent-3").is_some());
    assert!(w.find("editor-strip-agent-4").is_none());
    assert!(w.text.values().any(|s| s == "Unsaved changes"));

    // 3. Inline `+ Model` picker: toggle preset & custom with case-insensitive dedup.
    w.press("editor-strip-add-model");
    w.until(|w| {
        w.find("editor-strip-model-input").is_some()
            && w.find("editor-strip-model-used-Local-Llama").is_some()
    });
    w.press("editor-strip-model-preset-Claude Opus 4.6");
    w.press("editor-strip-model-used-Local-Llama");
    w.type_value("editor-strip-model-input", " gpt-5.4 , deepseek r1 ");
    w.press("editor-strip-model-submit");
    assert!(w.find("editor-strip-model-3").is_some());
    assert!(w.find("editor-strip-model-4").is_none());

    // 4. Inline `+ Tag` picker: NO curated presets, exact case-sensitive identity preserved!
    w.press("editor-strip-add-tag");
    w.until(|w| {
        w.find("editor-strip-tag-input").is_some()
            && w.find("editor-strip-tag-used-Review").is_some()
            && w.find("editor-strip-tag-used-review").is_some()
    });
    assert!(w.find("editor-strip-tag-presets").is_none());
    w.type_value("editor-strip-tag-input", "  Review  ");
    w.press("editor-strip-tag-submit");
    assert!(
        w.find("editor-strip-tag-1").is_none(),
        "exact duplicate 'Review' must not be added twice"
    );
    w.type_value("editor-strip-tag-input", "review");
    w.press("editor-strip-tag-submit");
    w.type_value("editor-strip-tag-input", "REVIEW");
    w.press("editor-strip-tag-submit");
    assert!(w.find("editor-strip-tag-2").is_some());
    assert!(w.label("editor-strip-remove-tag-0").contains("Review"));
    assert!(w.label("editor-strip-remove-tag-1").contains("review"));
    assert!(w.label("editor-strip-remove-tag-2").contains("REVIEW"));

    // 5. Switch to Metadata: every Content edit is live-synchronized immediately!
    w.press("editor-metadata");
    w.until(|w| w.find("editor-metadata-classification").is_some());
    for chip in [
        "editor-meta-agent-chip-Codex",
        "editor-meta-agent-chip-Claude Code",
        "editor-meta-agent-chip-AcmeBot",
        "editor-meta-agent-chip-CustomOne",
        "editor-meta-model-chip-GPT-5.4",
        "editor-meta-model-chip-Claude Opus 4.6",
        "editor-meta-model-chip-Local-Llama",
        "editor-meta-model-chip-DeepSeek R1",
    ] {
        assert!(
            w.find(chip).is_some(),
            "missing synced Metadata chip {chip}"
        );
    }
    assert!(w.label("editor-remove-tag-0").contains("Review"));
    assert!(w.label("editor-remove-tag-1").contains("review"));
    assert!(w.label("editor-remove-tag-2").contains("REVIEW"));

    // Edit in Metadata: remove AcmeBot, add Cursor + MetaAgent (dedup cursor), remove Local-Llama,
    // verify exact case-sensitive tags ("Review" deduped, "rEvIeW" added).
    w.press("editor-meta-agent-chip-AcmeBot");
    assert!(w.find("editor-meta-agent-chip-AcmeBot").is_none());
    w.press("editor-meta-agent-preset-Cursor");
    w.type_value("editor-meta-agent-input", " cursor , MetaAgent ");
    w.press("editor-meta-agent-add");
    assert!(w.find("editor-meta-agent-chip-Cursor").is_some());
    assert!(w.find("editor-meta-agent-chip-MetaAgent").is_some());
    w.press("editor-meta-model-chip-Local-Llama");
    assert!(w.find("editor-meta-model-chip-Local-Llama").is_none());
    w.type_value("editor-tag", "  Review ");
    w.press("editor-add-tag");
    assert!(w.find("editor-remove-tag-3").is_none());
    w.type_value("editor-tag", "rEvIeW");
    w.press("editor-add-tag");
    assert!(w.find("editor-remove-tag-3").is_some());

    // 6. Switch back to Content: every Metadata edit is live-synchronized back into the inline strip!
    w.press("editor-definition");
    w.until(|w| w.find("editor-body").is_some());
    assert!(w.find("editor-strip-picker").is_none());
    let strip_agents: Vec<&str> = (0..5)
        .map(|i| w.label(&format!("editor-strip-remove-agent-{i}")))
        .collect();
    assert!(strip_agents[0].contains("Codex"));
    assert!(strip_agents[1].contains("Claude Code"));
    assert!(strip_agents[2].contains("CustomOne"));
    assert!(strip_agents[3].contains("Cursor"));
    assert!(strip_agents[4].contains("MetaAgent"));
    assert!(w.find("editor-strip-remove-agent-5").is_none());
    assert!(w.label("editor-strip-remove-tag-3").contains("rEvIeW"));

    // 7. Discard draft: committed Library badges, Filter Bar counts, and DB stay untouched!
    w.press("editor-close");
    w.until(|w| w.find("editor-discard").is_some());
    w.press("editor-discard");
    w.until(|w| w.find("prompt-editor").is_none() && w.settled());

    let committed = prompt_get(target.id.clone(), &state).unwrap();
    assert_eq!(committed.agents, vec!["Codex"]);
    assert_eq!(committed.models, vec!["GPT-5.4"]);
    assert_eq!(committed.tags, vec!["Review"]);
    assert_eq!(committed.current_version, 1);
    assert!(
        w.find(&format!("prompt-badge-overflow-{}", target.id))
            .is_none()
    );
    w.press("filter-agent-trigger");
    w.until(|w| w.find("filter-popover").is_some());
    assert!(w.find("filter-option-value-MetaAgent").is_none());
    assert!(w.find("filter-option-value-CustomOne").is_none());
    w.press("filter-agent-trigger");

    // 8. No-op canonical round-trip leaves draft clean and appends ZERO spurious Revisions.
    w.key(&row, "Enter");
    w.until(|w| w.find("editor-body").is_some());
    w.press("editor-strip-remove-agent-0");
    assert!(w.text.values().any(|s| s == "Unsaved changes"));
    w.press("editor-strip-add-agent");
    w.until(|w| w.find("editor-strip-agent-input").is_some());
    w.type_value("editor-strip-agent-input", "  codex  ");
    w.press("editor-strip-agent-submit");
    assert!(!w.text.values().any(|s| s == "Unsaved changes"));
    w.press("editor-save");
    w.until(|w| w.text.values().any(|s| s == "Saved"));
    assert_eq!(
        prompt_version_list(target.id.clone(), &state)
            .unwrap()
            .len(),
        1
    );

    // 9. Concurrent external update: untouched classification is preserved & merged;
    // conflicting classification edit is rejected with classification_conflict without clobbering DB.
    prompt_update(
        target.id.clone(),
        PromptUpdate {
            agents: Some(vec!["Codex".into(), "Windsurf".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    w.type_value("editor-body", "body updated while external agent added");
    w.press("editor-save");
    w.until(|w| w.text.values().any(|s| s == "Saved"));
    let after_merge = prompt_get(target.id.clone(), &state).unwrap();
    assert_eq!(after_merge.agents, vec!["Codex", "Windsurf"]);
    assert!(w.label("editor-strip-remove-agent-1").contains("Windsurf"));

    // External writer updates agents again while user edits agents in editor -> conflict guard!
    prompt_update(
        target.id.clone(),
        PromptUpdate {
            agents: Some(vec!["Codex".into(), "Windsurf".into(), "OpenCode".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    w.press("editor-strip-agent-preset-Antigravity");
    w.press("editor-save");
    let conflict_copy = crate::editor::words::Labels::for_tag("en").classification_conflict;
    w.until(|w| w.text.values().any(|s| s == conflict_copy));
    assert_eq!(
        prompt_get(target.id.clone(), &state).unwrap().agents,
        vec!["Codex", "Windsurf", "OpenCode"]
    );
}

#[test]
fn editor_history_diff_and_rollback_display_and_preserve_agents_and_models() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();

    let p = prompt_create(
        PromptCreate {
            title: "Classified History".into(),
            user_prompt: "v1 body".into(),
            agents: Some(vec!["Claude Code".into(), "Codex".into()]),
            models: Some(vec!["GPT-5.4".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();

    let mut w = desktop_window(state.state.clone(), by_title());
    let row = format!("prompt-row-{}", p.id);
    w.until(|w| w.find(&row).is_some() && w.settled());
    w.key(&row, "Enter");
    w.until(|w| w.find("editor-body").is_some());

    // Remove "Claude Code", keep "Codex", add "Cursor" & "MyRunner" in Content strip;
    // swap "GPT-5.4" for "Claude Opus 4.6" & "Gemini 2.5 Pro" in Metadata; save v2.
    w.press("editor-strip-remove-agent-0");
    w.press("editor-strip-add-agent");
    w.until(|w| w.find("editor-strip-agent-input").is_some());
    w.press("editor-strip-agent-preset-Cursor");
    w.type_value("editor-strip-agent-input", "MyRunner");
    w.press("editor-strip-agent-submit");

    w.press("editor-metadata");
    w.until(|w| w.find("editor-meta-model-chip-GPT-5.4").is_some());
    w.press("editor-meta-model-chip-GPT-5.4");
    w.press("editor-meta-model-preset-Claude Opus 4.6");
    w.press("editor-meta-model-preset-Gemini 2.5 Pro");

    w.press("editor-save");
    w.until(|w| w.text.values().any(|s| s == "Saved"));

    // Inspect History tab v1 -> v2 structured diff.
    w.press("editor-history");
    w.until(|w| w.find("history-v2").is_some() && w.find("history-diff").is_some());
    let readouts = collect_history_diff_readouts(&mut w);
    let has = |prefix: &str, field: &str, value: &str| {
        readouts.iter().any(|(id, text)| {
            id.starts_with(prefix) && text.contains(field) && text.contains(value)
        })
    };
    assert!(has("history-removed", "Target Agents", "Claude Code"));
    assert!(has("history-added", "Target Agents", "Cursor, MyRunner"));
    assert!(
        !readouts
            .values()
            .any(|t| t.contains("Target Agents") && t.contains("Codex")),
        "unchanged 'Codex' must not appear in set-aware classification diff: {readouts:?}"
    );
    assert!(has("history-removed", "Target Models", "GPT-5.4"));
    assert!(has(
        "history-added",
        "Target Models",
        "Claude Opus 4.6, Gemini 2.5 Pro"
    ));

    // Preview rollback to v1 (v2 -> v1 diff) and confirm rollback.
    w.press("history-v1");
    w.until(|w| w.find("history-restore").is_some());
    let preview = collect_history_diff_readouts(&mut w);
    assert!(preview.iter().any(|(id, t)| {
        id.starts_with("history-removed")
            && t.contains("Target Agents")
            && t.contains("Cursor, MyRunner")
    }));
    assert!(preview.iter().any(|(id, t)| {
        id.starts_with("history-added") && t.contains("Target Agents") && t.contains("Claude Code")
    }));
    assert!(preview.iter().any(|(id, t)| {
        id.starts_with("history-removed")
            && t.contains("Target Models")
            && t.contains("Claude Opus 4.6, Gemini 2.5 Pro")
    }));
    assert!(preview.iter().any(|(id, t)| {
        id.starts_with("history-added") && t.contains("Target Models") && t.contains("GPT-5.4")
    }));

    w.press("history-restore");
    w.until(|w| w.find("history-confirm").is_some());
    w.press("history-confirm");
    w.until(|w| {
        w.find("history-confirm").is_none()
            && w.find("editor-header-meta")
                .is_some_and(|id| w.text[&id].contains("v3"))
    });

    let restored = prompt_get(p.id.clone(), &state).unwrap();
    assert_eq!(restored.agents, vec!["Claude Code", "Codex"]);
    assert_eq!(restored.models, vec!["GPT-5.4"]);
    assert_eq!(restored.current_version, 3);
    let versions = prompt_version_list(p.id.clone(), &state).unwrap();
    assert_eq!(versions.len(), 3);
    assert_eq!(versions[2].source_action, PromptRevisionSource::Rollback);

    // Live editor draft immediately reflects the rolled-back Agents and Models in both tabs!
    assert!(
        w.label("editor-strip-remove-agent-0")
            .contains("Claude Code")
    );
    assert!(w.label("editor-strip-remove-agent-1").contains("Codex"));
    assert!(w.find("editor-strip-remove-agent-2").is_none());
    assert!(w.label("editor-strip-remove-model-0").contains("GPT-5.4"));
    assert!(w.find("editor-strip-remove-model-1").is_none());

    w.press("editor-history");
    w.until(|w| w.find("history-v3").is_some());

    w.press("editor-metadata");
    w.until(|w| w.find("editor-meta-agent-chip-Claude Code").is_some());
    assert!(w.find("editor-meta-agent-chip-Codex").is_some());
    assert!(w.find("editor-meta-agent-chip-Cursor").is_none());
    assert!(w.find("editor-meta-model-chip-GPT-5.4").is_some());
    assert!(w.find("editor-meta-model-chip-Claude Opus 4.6").is_none());
}

#[test]
fn committed_editor_save_refreshes_badges_filter_bar_and_explicit_filtering_without_mutating_query()
{
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();

    let p1 = prompt_create(
        PromptCreate {
            title: "Alpha Target".into(),
            user_prompt: "alpha body".into(),
            agents: Some(vec!["Codex".into()]),
            tags: Some(vec!["ops".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let p2 = prompt_create(
        PromptCreate {
            title: "Beta Anchor".into(),
            user_prompt: "beta body".into(),
            agents: Some(vec!["Codex".into()]),
            models: Some(vec!["GPT-5.4".into()]),
            tags: Some(vec!["ops".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();

    let mut w = desktop_window(state.state.clone(), by_title());
    w.until(|w| w.find(&format!("prompt-row-{}", p1.id)).is_some() && w.settled());

    // Activate sidebar tag "ops" + Filter Bar Agent "Codex" orthogonally.
    w.press("filter-tag-ops");
    w.until(|w| w.find("remove-tag-ops").is_some() && w.settled());
    w.press("filter-agent-trigger");
    w.until(|w| w.find("filter-option-value-Codex").is_some());
    w.press("filter-option-value-Codex");
    w.until(|w| w.find("remove-agent-Codex").is_some() && w.settled());
    w.press("filter-agent-trigger");
    assert_eq!(w.titles("prompt-row-"), [p1.id.as_str(), p2.id.as_str()]);

    // Open p1 in Prompt Editor, assign additional Agent + Models, save, and close.
    w.key(&format!("prompt-row-{}", p1.id), "Enter");
    w.until(|w| w.find("editor-body").is_some());
    w.press("editor-strip-add-agent");
    w.until(|w| w.find("editor-strip-agent-preset-Claude Code").is_some());
    w.press("editor-strip-agent-preset-Claude Code");
    w.press("editor-strip-add-model");
    w.until(|w| w.find("editor-strip-model-input").is_some());
    w.type_value("editor-strip-model-input", "deepseek r1, MyCustomLLM");
    w.press("editor-strip-model-submit");
    w.press("editor-save");
    w.until(|w| w.text.values().any(|s| s == "Saved"));
    w.press("editor-close");
    w.until(|w| {
        w.find("prompt-editor").is_none()
            && w.find(&format!("prompt-badge-overflow-{}", p1.id))
                .is_some()
            && w.settled()
    });

    // Active filter query MUST NOT have been mutated by saving!
    assert!(w.find("remove-tag-ops").is_some());
    assert!(w.find("remove-agent-Codex").is_some());
    assert_eq!(w.titles("prompt-row-"), [p1.id.as_str(), p2.id.as_str()]);

    // List view badges & Grid view badges both reflect the saved Classification immediately.
    assert!(
        w.label(&format!("prompt-badge-agent-0-{}", p1.id))
            .contains("Codex")
    );
    assert!(
        w.label(&format!("prompt-badge-model-0-{}", p1.id))
            .contains("DeepSeek R1")
    );
    assert!(
        w.label(&format!("prompt-badge-overflow-{}", p1.id))
            .contains("2")
    );
    w.press("layout-grid");
    w.until(|w| {
        w.find(&format!("prompt-card-{}", p1.id)).is_some()
            && w.find(&format!("prompt-badges-{}", p1.id)).is_some()
            && w.settled()
    });
    w.press("layout-list");
    w.until(|w| w.find(&format!("prompt-row-{}", p1.id)).is_some() && w.settled());

    // Live Library Filter Bar options & counts refreshed automatically; explicit filtering renders removable chips.
    w.press("filter-model-trigger");
    w.until(|w| {
        w.find("filter-option-value-MyCustomLLM").is_some()
            && w.find("filter-option-value-DeepSeek R1").is_some()
    });
    assert!(w.label("filter-option-value-MyCustomLLM").contains('1'));
    w.press("filter-option-value-MyCustomLLM");
    w.until(|w| {
        w.find("remove-model-MyCustomLLM").is_some()
            && w.titles("prompt-row-") == [p1.id.as_str()]
            && w.settled()
    });
    assert_eq!(
        w.label("remove-model-MyCustomLLM"),
        "Remove Model: MyCustomLLM"
    );

    // Close popover, then remove the model scope chip to restore both prompts while preserving Agent & tag filters.
    w.press("filter-model-trigger");
    w.until(|w| w.find("filter-popover").is_none());
    w.press("remove-model-MyCustomLLM");
    w.until(|w| {
        w.find("remove-model-MyCustomLLM").is_none()
            && w.titles("prompt-row-") == [p1.id.as_str(), p2.id.as_str()]
            && w.settled()
    });
}

#[test]
fn single_and_batch_context_menu_classification_visibly_updates_badges_and_filter_bar() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();

    let p0 = prompt_create(
        PromptCreate {
            title: "Alpha One".into(),
            user_prompt: "a".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let p1 = prompt_create(
        PromptCreate {
            title: "Beta Two".into(),
            user_prompt: "b".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let p2 = prompt_create(
        PromptCreate {
            title: "Gamma Three".into(),
            user_prompt: "c".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();

    let mut w = desktop_window(state.state.clone(), by_title());
    w.until(|w| w.find(&format!("prompt-row-{}", p0.id)).is_some() && w.settled());
    assert!(w.find(&format!("prompt-badges-{}", p0.id)).is_none());

    // 1. Single-item Prompt Context Menu -> Set Agents / Models… visibly updates List & Grid badges and Filter Bar counts.
    right_click(&mut w, &p0.id);
    w.press("context-menu-classification");
    w.until(|w| w.find("organize-dialog").is_some());
    w.press("organize-agent-preset-Cursor");
    w.press("organize-model-preset-Gemini 2.5 Pro");
    w.press("organize-confirm");
    w.until(|w| {
        w.find("organize-dialog").is_none()
            && w.find(&format!("prompt-badge-agent-0-{}", p0.id)).is_some()
            && w.find(&format!("prompt-badge-model-0-{}", p0.id)).is_some()
            && w.settled()
    });
    assert!(
        w.label(&format!("prompt-badge-agent-0-{}", p0.id))
            .contains("Cursor")
    );
    assert!(
        w.label(&format!("prompt-badge-model-0-{}", p0.id))
            .contains("Gemini 2.5 Pro")
    );

    // Grid view also visibly shows the updated badges.
    w.press("layout-grid");
    w.until(|w| {
        w.find(&format!("prompt-card-{}", p0.id)).is_some()
            && w.find(&format!("prompt-badge-agent-0-{}", p0.id)).is_some()
            && w.settled()
    });
    w.press("layout-list");
    w.until(|w| w.find(&format!("prompt-row-{}", p0.id)).is_some() && w.settled());

    // Filter Bar popovers immediately reflect Cursor (1), Unassigned Agents (2), Gemini 2.5 Pro (1).
    w.press("filter-agent-trigger");
    w.until(|w| w.find("filter-option-value-Cursor").is_some());
    assert!(w.label("filter-option-value-Cursor").contains('1'));
    assert!(w.label("filter-option-unassigned").contains('2'));
    w.press("filter-model-trigger");
    w.until(|w| w.find("filter-option-value-Gemini 2.5 Pro").is_some());
    assert!(w.label("filter-option-value-Gemini 2.5 Pro").contains('1'));
    w.press("filter-model-trigger");

    // 2. Multi-select batch toolbar Set Agents / Models… visibly updates badges on p1 & p2 AND live Filter Bar counts.
    w.press("batch-toggle");
    w.invoke(&format!("prompt-row-{}", p1.id));
    w.invoke(&format!("prompt-row-{}", p2.id));
    w.press("batch-classify");
    w.until(|w| w.find("organize-dialog").is_some());
    w.press("organize-agent-preset-Windsurf");
    w.type_value("organize-model-input", "BatchModel-X");
    w.press("organize-model-add");
    w.press("organize-confirm");
    w.until(|w| {
        w.find("organize-dialog").is_none()
            && w.find(&format!("prompt-badge-agent-0-{}", p1.id)).is_some()
            && w.find(&format!("prompt-badge-model-0-{}", p2.id)).is_some()
            && w.settled()
    });
    assert!(
        w.label(&format!("prompt-badge-agent-0-{}", p1.id))
            .contains("Windsurf")
    );
    assert!(
        w.label(&format!("prompt-badge-model-0-{}", p2.id))
            .contains("BatchModel-X")
    );

    // Checked context menu batch Replace visibly updates List/Grid badges & live Filter Bar!
    w.invoke(&format!("prompt-row-{}", p1.id));
    w.invoke(&format!("prompt-row-{}", p2.id));
    right_click(&mut w, &p1.id);
    w.press("context-menu-batch-classification");
    w.until(|w| w.find("organize-dialog").is_some());
    w.press("organize-agent-mode-replace");
    w.press("organize-agent-preset-OpenCode");
    w.press("organize-confirm");
    w.until(|w| {
        w.find("organize-dialog").is_none()
            && w.find(&format!("prompt-badge-agent-0-{}", p1.id))
                .is_some_and(|_| {
                    w.label(&format!("prompt-badge-agent-0-{}", p1.id))
                        .contains("OpenCode")
                })
            && w.settled()
    });
    w.press("batch-toggle");

    // Verify Filter Bar updated to OpenCode (2), Windsurf gone, BatchModel-X (2).
    w.press("filter-agent-trigger");
    w.until(|w| w.find("filter-option-value-OpenCode").is_some());
    assert!(w.label("filter-option-value-OpenCode").contains('2'));
    assert!(w.find("filter-option-value-Windsurf").is_none());
    w.press("filter-model-trigger");
    w.until(|w| w.find("filter-option-value-BatchModel-X").is_some());
    assert!(w.label("filter-option-value-BatchModel-X").contains('2'));
}

#[test]
fn trash_undo_duplicate_and_locked_private_preserve_public_classification_safely() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let key = "Classification-E2E-104";
    security_set_master_password(key.into(), &state).unwrap();
    security_unlock(key.into(), &state).unwrap();

    let pub_p = prompt_create(
        PromptCreate {
            title: "Alpha Public".into(),
            user_prompt: "public body".into(),
            agents: Some(vec!["Claude Code".into(), "Codex".into()]),
            models: Some(vec!["GPT-5.4".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let priv_p = prompt_create(
        PromptCreate {
            title: "Beta Private".into(),
            description: Some("TOP-SECRET-DESC".into()),
            user_prompt: "TOP-SECRET-BODY".into(),
            is_private: Some(true),
            agents: Some(vec!["Windsurf".into()]),
            models: Some(vec!["Claude Opus 4.6".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();

    let mut w = desktop_window(state.state.clone(), by_title());
    let pub_row = format!("prompt-row-{}", pub_p.id);
    let priv_row = format!("prompt-row-{}", priv_p.id);
    w.until(|w| w.find(&pub_row).is_some() && w.find(&priv_row).is_some() && w.settled());

    // 1. Duplicate from Prompt Editor preserves Target Agents & Target Models on the new copy.
    w.key(&pub_row, "Enter");
    w.until(|w| w.find("editor-duplicate").is_some());
    w.press("editor-duplicate");
    w.until(|w| w.find("editor-duplicate-input").is_some());
    w.type_value("editor-duplicate-input", "Alpha Copy");
    w.press("editor-confirm-duplicate");
    w.until(|w| w.text.values().any(|s| s == "Duplicate created"));
    assert!(
        w.label("editor-strip-remove-agent-0")
            .contains("Claude Code")
    );
    assert!(w.label("editor-strip-remove-agent-1").contains("Codex"));
    assert!(w.label("editor-strip-remove-model-0").contains("GPT-5.4"));
    w.press("editor-close");
    w.until(|w| w.find("prompt-editor").is_none() && w.settled());
    assert_eq!(
        prompt_counts(&state)
            .unwrap()
            .agents
            .get("Claude Code")
            .copied(),
        Some(2)
    );

    // 2. Move original prompt to Trash from Prompt Editor -> Trash read-only detail shows public badges ->
    // Undo toast restores prompt, visible List badges, and Filter Bar counts intact!
    w.key(&pub_row, "Enter");
    w.until(|w| w.find("editor-delete").is_some());
    w.press("editor-delete");
    w.until(|w| {
        w.find("prompt-editor").is_none()
            && w.find("undo-toast").is_some()
            && w.find(&pub_row).is_none()
            && w.settled()
    });

    // Filter Bar count decremented while in Trash.
    w.press("filter-agent-trigger");
    w.until(|w| w.find("filter-option-value-Claude Code").is_some());
    assert!(w.label("filter-option-value-Claude Code").contains('1'));
    w.press("filter-agent-trigger");

    // Inspect Trash read-only detail dialog -> full public Classification Badges displayed.
    w.press("filter-trash");
    w.until(|w| w.find(&pub_row).is_some() && w.settled());
    w.key(&pub_row, "Enter");
    w.until(|w| w.find("trash-detail-dialog").is_some());
    assert!(w.find("trash-detail-badges").is_some());
    assert!(
        w.label("trash-detail-badges-agent-0")
            .contains("Claude Code")
    );
    assert!(w.label("trash-detail-badges-agent-1").contains("Codex"));
    assert!(w.label("trash-detail-badges-model-0").contains("GPT-5.4"));
    w.press("trash-detail-close");
    w.until(|w| w.find("trash-detail-dialog").is_none());

    // Trigger Undo toast -> restores prompt back to Active Library with badges and counts intact!
    w.press("nav-library");
    w.until(|w| w.find("undo-toast-action").is_some() && w.settled());
    w.press("undo-toast-action");
    w.until(|w| {
        w.find("undo-toast").is_none()
            && w.find(&pub_row).is_some()
            && w.find(&format!("prompt-badge-agent-0-{}", pub_p.id))
                .is_some()
            && w.settled()
    });
    w.press("filter-agent-trigger");
    w.until(|w| {
        w.find("filter-option-value-Claude Code")
            .is_some_and(|_| w.label("filter-option-value-Claude Code").contains('2'))
    });
    w.press("filter-agent-trigger");

    // 3. Locked-private revocation clears unsaved private draft without leaking content,
    // and locked Info dialog exposes public Classification Badges safely.
    w.key(&priv_row, "Enter");
    w.until(|w| w.find("editor-body").is_some());
    assert!(w.label("editor-strip-remove-agent-0").contains("Windsurf"));
    assert!(
        w.label("editor-strip-remove-model-0")
            .contains("Claude Opus 4.6")
    );
    w.press("editor-strip-add-agent");
    w.until(|w| w.find("editor-strip-agent-preset-Antigravity").is_some());
    w.press("editor-strip-agent-preset-Antigravity");

    security_lock(&state).unwrap();
    security_unlock(key.into(), &state).unwrap();
    w.until(|w| w.find("editor-notice").is_some());
    assert!(w.find("editor-body").is_none());
    assert!(!w.text.values().any(|s| s.contains("TOP-SECRET-BODY")));
    assert_eq!(
        prompt_get(priv_p.id.clone(), &state).unwrap().agents,
        vec!["Windsurf"]
    );
    w.press("editor-notice-close");
    w.until(|w| w.find("editor-notice").is_none());

    security_lock(&state).unwrap();
    w.until(|w| {
        w.find(&priv_row).is_some() && w.label(&priv_row).contains("Locked") && w.settled()
    });
    w.key(&priv_row, "Enter");
    let info_id = format!("prompt-info-{}", priv_p.id);
    w.until(|w| w.find(&info_id).is_some());
    let badges_id = format!("prompt-info-badges-{}", priv_p.id);
    assert!(w.find(&badges_id).is_some());
    assert!(
        w.label(&format!("{badges_id}-agent-0"))
            .contains("Windsurf")
    );
    assert!(
        w.label(&format!("{badges_id}-model-0"))
            .contains("Claude Opus 4.6")
    );
    assert!(
        !w.text
            .values()
            .any(|s| s.contains("TOP-SECRET-BODY") || s.contains("TOP-SECRET-DESC"))
    );
}

#[test]
fn inline_classification_strip_and_conflict_labels_localize_across_all_seven_locales() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let id = prompt_create(
        PromptCreate {
            title: "Locale E2E".into(),
            user_prompt: "body".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;

    for language in prompthub_native::locale::LANGUAGES {
        let labels = crate::editor::words::Labels::for_tag(language);
        let cw = crate::classification_picker::ClassificationWords::for_tag(language);
        assert!(!labels.classification_conflict.is_empty(), "{language}");
        assert!(!cw.add_agent.is_empty(), "{language}");
        assert!(!cw.add_model.is_empty(), "{language}");
        assert!(!cw.add_tag.is_empty(), "{language}");
        assert!(!cw.done.is_empty(), "{language}");

        let mut w = Window::with_context(
            state.state.clone(),
            by_title(),
            EngineContext::default().with(language),
        );
        w.key(&format!("prompt-row-{id}"), "Enter");
        w.until(|w| w.find("editor-strip-add-agent").is_some());
        assert_eq!(
            w.label("editor-strip-add-agent"),
            cw.add_agent,
            "{language}"
        );
        assert_eq!(
            w.label("editor-strip-add-model"),
            cw.add_model,
            "{language}"
        );
        assert_eq!(w.label("editor-strip-add-tag"), cw.add_tag, "{language}");
    }
}
