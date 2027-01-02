use super::*;
use nsh_core::tailwind::state::{FOCUSED, HOVERED};
use prompthub_core::commands::settings::settings_update;

fn frame(w: &Window, name: &str) -> Bounds<Points> {
    let measured = w.core.measure(w.id(name)).unwrap();
    Bounds::new(measured.page, measured.frame.size)
}

fn packed(color: u32) -> u32 {
    (color << 8) | 0xff
}

fn child_text_style(w: &Window, parent: NodeId, needle: &str) -> nsh_core::ResolvedTextStyle {
    let bounds = w.core.measure(parent).unwrap();
    let area = Bounds::new(bounds.page, bounds.frame.size);
    let (&id, _) = w
        .text
        .iter()
        .find(|(id, text)| {
            text.contains(needle)
                && w.core
                    .measure(**id)
                    .is_some_and(|m| Bounds::new(m.page, m.frame.size).is_contained_within(&area))
        })
        .unwrap_or_else(|| panic!("missing text '{needle}' in {parent:?}"));
    w.text_styles[&id]
}

fn has_static_icon(w: &Window, parent: NodeId) -> NodeId {
    let bounds = w.core.measure(parent).unwrap();
    let area = Bounds::new(bounds.page, bounds.frame.size);
    let mut icons = w.nodes.iter().filter(|(id, props)| {
        props.accessibility.role == AccessibilityRole::Image
            && props.accessibility.hidden
            && !props.focus_stop(false)
            && w.core.measure(**id).is_some_and(|m| {
                let b = Bounds::new(m.page, m.frame.size);
                !b.is_empty() && b.is_contained_within(&area)
            })
    });
    let (&id, _) = icons
        .next()
        .unwrap_or_else(|| panic!("missing static Kubai icon in {parent:?}"));
    assert!(
        icons.next().is_none(),
        "unexpected duplicate icon in {parent:?}"
    );
    id
}

#[test]
fn list_badges_render_inline_reflow_narrow_fold_overflow_keep_density_and_respect_modes() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    security_set_master_password("synthetic badge pass".into(), &state).unwrap();

    let rich = prompt_create(
        PromptCreate {
            title:
                "A01 Release Checklist with Automated Verification Pipeline and Multi-Stage Gates"
                    .into(),
            description: Some("End-to-end release validation summary line".into()),
            user_prompt: "Run checks".into(),
            agents: Some(vec!["Claude Code".into(), "Codex".into(), "Cursor".into()]),
            models: Some(vec!["GPT-5.4".into(), "Claude Opus 4.6".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();

    let locked = prompt_create(
        PromptCreate {
            title: "A02 Locked Classified Prompt".into(),
            description: Some("TOP-SECRET-DESCRIPTION".into()),
            user_prompt: "TOP-SECRET-BODY".into(),
            is_private: Some(true),
            agents: Some(vec!["Windsurf".into(), "OpenCode".into()]),
            models: Some(vec!["Gemini 2.5 Pro".into(), "DeepSeek R1".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();

    for i in 3..=15 {
        prompt_create(
            PromptCreate {
                title: format!("A{i:02} Density Probe Prompt"),
                description: Some(format!("Summary for prompt {i}")),
                user_prompt: "Body".into(),
                agents: (i % 2 == 0).then(|| vec!["Codex".into()]),
                models: (i % 3 == 0).then(|| vec!["GPT-5.4".into()]),
                ..Default::default()
            },
            &state,
        )
        .unwrap();
    }
    security_lock(&state).unwrap();

    // Test all four theme families (Native Glass plus PromptHub, Claude, Catppuccin where output() aliases accent).
    for (family, mode) in [
        ("airy-glass", "light"),
        ("airy-glass", "dark"),
        ("prompthub", "light"),
        ("claude", "light"),
        ("catppuccin", "dark"),
    ] {
        settings_update(
            &serde_json::json!({"theme": mode, "themeFamily": family, "accentColor": "Blue"}),
            &state,
        )
        .unwrap();
        let (send_reading, reading_rx) = tokio::sync::watch::channel(Reading::default());
        let mut w =
            Window::with_context(state.state.clone(), by_title(), desktop().with(reading_rx));
        w.core.set_viewport(size(px(1200.), px(800.)));
        w.render();

        // Preserve >= 10 complete visible rows at 1200x800 at default density.
        list::check_complete_rows(&w, 10);

        // Cap at 1 Agent + 1 Model + (+N) overflow in List view.
        let rich_id = &rich.id;
        let agent_tid = format!("prompt-badge-agent-0-{rich_id}");
        let model_tid = format!("prompt-badge-model-0-{rich_id}");
        let overflow_tid = format!("prompt-badge-overflow-{rich_id}");
        let strip_tid = format!("prompt-badges-{rich_id}");
        assert!(
            w.find(&agent_tid).is_some(),
            "{family}: missing agent badge"
        );
        assert!(
            w.find(&model_tid).is_some(),
            "{family}: missing model badge"
        );
        assert!(
            w.find(&overflow_tid).is_some(),
            "{family}: missing overflow badge"
        );
        assert!(w.find(&format!("prompt-badge-agent-1-{rich_id}")).is_none());
        assert!(w.find(&format!("prompt-badge-model-1-{rich_id}")).is_none());

        assert_eq!(w.label(&agent_tid), "Target Agent: Claude Code");
        assert_eq!(w.label(&model_tid), "Target Model: GPT-5.4");
        assert!(
            w.label(&overflow_tid)
                .contains("3 more classification badges")
        );
        for expected in [
            "Claude Code",
            "Codex",
            "Cursor",
            "GPT-5.4",
            "Claude Opus 4.6",
        ] {
            assert!(
                w.label(&overflow_tid).contains(expected),
                "overflow label missing {expected}"
            );
            assert!(
                w.label(&format!("prompt-reading-{rich_id}"))
                    .contains(expected),
                "reading label missing {expected}"
            );
        }

        // Inline placement to the right of truncated title at 1200x800 with readable title width.
        let reading = frame(&w, &format!("prompt-reading-{rich_id}"));
        let heading = frame(&w, &format!("prompt-heading-{rich_id}"));
        let summary = frame(&w, &format!("prompt-summary-{rich_id}"));
        let strip = frame(&w, &strip_tid);
        assert!(complete(reading, reading, &[heading, strip, summary]));
        assert!(
            strip.left() >= heading.right(),
            "strip {strip:?} vs heading {heading:?}"
        );
        assert!(
            strip.top() < summary.top(),
            "strip {strip:?} should stay on heading line"
        );
        assert!(
            heading.size.width >= px(120.),
            "title truncated below readable minimum: {heading:?}"
        );

        // Distinct non-identical Agent vs Model fills, NORMAL weight (400), static Kubai icons.
        let agent_node = w.id(&agent_tid);
        let model_node = w.id(&model_tid);
        let agent_style = &w.styles[&agent_node];
        let model_style = &w.styles[&model_node];
        assert_ne!(
            agent_style.background_color.0, model_style.background_color.0,
            "{family}: Agent and Model badge fills must not be identical"
        );
        assert_eq!(agent_style.background_color.0 & 0xff, 0xff);
        assert_eq!(model_style.background_color.0 & 0xff, 0xff);
        assert_eq!(
            child_text_style(&w, agent_node, "Claude Code").font_weight,
            400
        );
        assert_eq!(child_text_style(&w, model_node, "GPT-5.4").font_weight, 400);
        let agent_icon = has_static_icon(&w, agent_node);
        let model_icon = has_static_icon(&w, model_node);
        assert_ne!(agent_icon, model_icon);
        assert!(!w.nodes[&agent_node].focus_stop(true));
        assert!(!w.nodes[&model_node].focus_stop(true));
        assert!(!w.core.wants_frame());

        // Hover tooltip on overflow & focus tooltip on row cover all assigned Agents & Models.
        w.core
            .set_input_modality(nsh_core::platform::InputModality::Keyboard);
        w.core
            .set_states(w.id(&format!("prompt-row-{rich_id}")), FOCUSED);
        w.render();
        for expected in [
            "Claude Code",
            "Codex",
            "Cursor",
            "GPT-5.4",
            "Claude Opus 4.6",
        ] {
            assert!(
                w.text.values().any(|t| t.contains(expected)),
                "focus tooltip missing {expected}"
            );
        }
        w.core.set_states(w.id(&format!("prompt-row-{rich_id}")), 0);
        w.core
            .set_input_modality(nsh_core::platform::InputModality::Pointer);
        w.core.set_states(w.id(&overflow_tid), HOVERED);
        w.render();
        for expected in [
            "Claude Code",
            "Codex",
            "Cursor",
            "GPT-5.4",
            "Claude Opus 4.6",
        ] {
            assert!(
                w.text.values().any(|t| t.contains(expected)),
                "overflow hover tooltip missing {expected}"
            );
        }
        w.core.set_states(w.id(&overflow_tid), 0);
        w.render();

        // Locked private prompt exposes public badges without leaking private description/body.
        let locked_id = &locked.id;
        assert_eq!(
            w.label(&format!("prompt-badge-agent-0-{locked_id}")),
            "Target Agent: Windsurf"
        );
        assert_eq!(
            w.label(&format!("prompt-badge-model-0-{locked_id}")),
            "Target Model: Gemini 2.5 Pro"
        );
        assert!(
            w.find(&format!("prompt-badge-overflow-{locked_id}"))
                .is_some()
        );
        let locked_reading = w.label(&format!("prompt-reading-{locked_id}"));
        for expected in ["Windsurf", "OpenCode", "Gemini 2.5 Pro", "DeepSeek R1"] {
            assert!(
                locked_reading.contains(expected),
                "locked reading missing {expected}"
            );
        }
        assert!(!locked_reading.contains("TOP-SECRET"));
        assert!(!w.text.values().any(|t| t.contains("TOP-SECRET")));

        // Narrow viewport (800x600): reflow badges to the start of the second summary line
        // while preserving >= 6 complete visible rows.
        w.core.set_viewport(size(px(800.), px(600.)));
        w.render();
        list::check_complete_rows(&w, 6);
        let reading_n = frame(&w, &format!("prompt-reading-{rich_id}"));
        let heading_n = frame(&w, &format!("prompt-heading-{rich_id}"));
        let summary_n = frame(&w, &format!("prompt-summary-{rich_id}"));
        let strip_n = frame(&w, &strip_tid);
        assert!(complete(
            reading_n,
            reading_n,
            &[heading_n, strip_n, summary_n]
        ));
        assert!(
            strip_n.top() >= heading_n.bottom(),
            "narrow strip {strip_n:?} must reflow below heading {heading_n:?}"
        );
        assert!(
            (strip_n.left().0 - reading_n.left().0).abs() <= 1.,
            "narrow strip {strip_n:?} must start at left edge of summary line {reading_n:?}"
        );
        assert!(
            summary_n.left() >= strip_n.right(),
            "summary {summary_n:?} must follow reflowed strip {strip_n:?}"
        );

        // High-contrast / monochrome reading mode: drop badge fills & render crisp 1px edge() borders.
        send_reading
            .send(Reading {
                percent: 100,
                contrast: true,
            })
            .unwrap();
        w.render();
        let hc_agent = &w.styles[&w.id(&agent_tid)];
        let hc_model = &w.styles[&w.id(&model_tid)];
        let hc_overflow = &w.styles[&w.id(&overflow_tid)];
        let expected_hc_edge = if mode == "dark" { 0xffffff } else { 0x000000 };
        for (name, style) in [
            ("agent", hc_agent),
            ("model", hc_model),
            ("overflow", hc_overflow),
        ] {
            assert_eq!(
                style.background_color.0, 0,
                "{family} HC {name} must drop fill (transparent)"
            );
            assert!(
                style.borders.is_visible(),
                "{family} HC {name} must show 1px border"
            );
            assert_eq!(
                style.borders.colors[0].0,
                packed(expected_hc_edge),
                "{family} HC {name} border must use edge()"
            );
        }
        has_static_icon(&w, w.id(&agent_tid));
        has_static_icon(&w, w.id(&model_tid));
    }
}

#[test]
fn grid_badges_render_dedicated_row_fold_overflow_and_keep_band_geometry_unclipped() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    security_set_master_password("synthetic grid badge pass".into(), &state).unwrap();

    let rich = prompt_create(
        PromptCreate {
            title: "B01 Multi-Line Grid Card Title Spanning Two Full Lines for Geometry Check"
                .into(),
            description: Some(
                "Line one overview. Line two details about prompt behavior and constraints. \
                 Line three verification coverage across narrow viewports and large scales."
                    .into(),
            ),
            user_prompt: "Grid secret body not in projection".into(),
            agents: Some(vec!["Claude Code".into(), "Codex".into(), "Cursor".into()]),
            models: Some(vec!["GPT-5.4".into(), "Claude Opus 4.6".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();

    let agents_only = prompt_create(
        PromptCreate {
            title: "B02 Agents Only Grid Card".into(),
            description: Some("Multiple target agents without models".into()),
            user_prompt: "Agents body".into(),
            agents: Some(vec![
                "Claude Code".into(),
                "Codex".into(),
                "Antigravity".into(),
            ]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();

    let locked = prompt_create(
        PromptCreate {
            title: "B03 Locked Grid Card".into(),
            description: Some("GRID-TOP-SECRET-DESC".into()),
            user_prompt: "GRID-TOP-SECRET-BODY".into(),
            is_private: Some(true),
            agents: Some(vec!["Windsurf".into(), "OpenCode".into()]),
            models: Some(vec!["Gemini 2.5 Pro".into(), "DeepSeek R1".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();

    let plain = prompt_create(
        PromptCreate {
            title: "B04 Unclassified Neighbor Card".into(),
            description: Some("Aligns footer with classified cards in the same band".into()),
            user_prompt: "Plain body".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();

    security_lock(&state).unwrap();

    let (send_reading, reading_rx) = tokio::sync::watch::channel(Reading::default());
    let mut w = Window::with_context(state.state.clone(), by_title(), desktop().with(reading_rx));
    w.press("layout-grid");

    // Verify dedicated badge row, overflow folding, tooltips, and locked visibility at default 1200x800.
    w.core.set_viewport(size(px(1200.), px(800.)));
    w.render();

    // Rich card: 1 Agent + 1 Model + (+3) overflow.
    assert_eq!(
        w.label(&format!("prompt-badge-agent-0-{}", rich.id)),
        "Target Agent: Claude Code"
    );
    assert_eq!(
        w.label(&format!("prompt-badge-model-0-{}", rich.id)),
        "Target Model: GPT-5.4"
    );
    let rich_overflow = format!("prompt-badge-overflow-{}", rich.id);
    assert!(
        w.label(&rich_overflow)
            .contains("3 more classification badges")
    );
    for expected in [
        "Claude Code",
        "Codex",
        "Cursor",
        "GPT-5.4",
        "Claude Opus 4.6",
    ] {
        assert!(w.label(&rich_overflow).contains(expected));
        assert!(
            w.label(&format!("prompt-reading-{}", rich.id))
                .contains(expected)
        );
    }

    // Agents-only card: 2 Agents + (+1) overflow.
    assert_eq!(
        w.label(&format!("prompt-badge-agent-0-{}", agents_only.id)),
        "Target Agent: Claude Code"
    );
    assert_eq!(
        w.label(&format!("prompt-badge-agent-1-{}", agents_only.id)),
        "Target Agent: Codex"
    );
    assert!(
        w.label(&format!("prompt-badge-overflow-{}", agents_only.id))
            .contains("1 more classification badges")
    );

    // Locked card: public badges visible, redacted description/body never leaked.
    assert_eq!(
        w.label(&format!("prompt-badge-agent-0-{}", locked.id)),
        "Target Agent: Windsurf"
    );
    assert_eq!(
        w.label(&format!("prompt-badge-model-0-{}", locked.id)),
        "Target Model: Gemini 2.5 Pro"
    );
    assert!(
        w.find(&format!("prompt-badge-overflow-{}", locked.id))
            .is_some()
    );
    assert!(
        !w.label(&format!("prompt-reading-{}", locked.id))
            .contains("GRID-TOP-SECRET")
    );
    assert!(!w.text.values().any(|t| t.contains("GRID-TOP-SECRET")));

    // Focus tooltip on card covers all assigned Agents and Models.
    w.core
        .set_input_modality(nsh_core::platform::InputModality::Keyboard);
    w.core
        .set_states(w.id(&format!("prompt-card-{}", rich.id)), FOCUSED);
    w.render();
    for expected in [
        "Claude Code",
        "Codex",
        "Cursor",
        "GPT-5.4",
        "Claude Opus 4.6",
    ] {
        assert!(
            w.text.values().any(|t| t.contains(expected)),
            "grid card focus tooltip missing {expected}"
        );
    }
    w.core
        .set_states(w.id(&format!("prompt-card-{}", rich.id)), 0);
    w.render();

    // Check unclipped band geometry & footer alignment across columns, narrow viewports, and text scales.
    for (width, height, percent, contrast, expected_cols) in [
        (1500., 800., 100, false, 4),
        (1200., 800., 100, false, 3),
        (800., 600., 100, false, 2),
        (761., 600., 100, false, 1),
        (720., 600., 100, false, 2),
        (800., 600., 150, false, 1),
        (800., 600., 200, true, 1),
    ] {
        let scale = percent as f32 / 100.;
        w.core.set_viewport(size(px(width), px(height)));
        send_reading.send(Reading { percent, contrast }).unwrap();
        w.core.set_font_scale(scale);
        w.render();

        let grid = frame(&w, "prompt-grid");
        let first_footer_y = frame(&w, &format!("prompt-copy-{}", rich.id)).top();
        let all_ids = [
            rich.id.as_str(),
            agents_only.id.as_str(),
            locked.id.as_str(),
            plain.id.as_str(),
        ];

        // Check first-band cards stay fully unclipped with aligned footers.
        for &id in &all_ids[..expected_cols] {
            let cell = frame(&w, &format!("prompt-cell-{id}"));
            let reading = frame(&w, &format!("prompt-reading-{id}"));
            let title = frame(&w, &format!("prompt-title-{id}"));
            let preview = frame(&w, &format!("prompt-preview-{id}"));
            let count = frame(&w, &format!("prompt-count-{id}"));
            let fav = frame(&w, &format!("prompt-favorite-{id}"));
            let copy = frame(&w, &format!("prompt-copy-{id}"));

            assert!(
                complete(grid, cell, &[reading, count, fav, copy]),
                "{width}x{height} {percent}% cell {id}: {cell:?}"
            );
            assert_eq!(
                copy.top(),
                first_footer_y,
                "{width}x{height} {percent}% footer alignment mismatch on {id}"
            );
            if id != plain.id.as_str() {
                let badges = frame(&w, &format!("prompt-badges-{id}"));
                assert!(
                    complete(cell, reading, &[title, badges, preview]),
                    "{width}x{height} {percent}% reading parts {id}: title={title:?} badges={badges:?} preview={preview:?}"
                );
                assert!(
                    badges.top() >= title.bottom(),
                    "{width}x{height} {percent}% badges {badges:?} must sit beneath title {title:?}"
                );
                assert!(
                    preview.top() >= badges.bottom(),
                    "{width}x{height} {percent}% preview {preview:?} must sit beneath badges {badges:?}"
                );
            } else {
                assert!(complete(cell, reading, &[title, preview]));
                assert!(w.find(&format!("prompt-badges-{id}")).is_none());
            }
        }
    }
}

#[test]
fn locked_info_and_trash_detail_dialogs_display_full_public_classification_badges_without_leaking_private_content()
 {
    use prompthub_core::commands::prompt::prompt_trash_at;

    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let password = "synthetic dialog badge pass";
    security_set_master_password(password.into(), &state).unwrap();

    let agents = vec![
        "Claude Code".to_owned(),
        "Codex".to_owned(),
        "Cursor".to_owned(),
    ];
    let models = vec!["GPT-5.4".to_owned(), "Claude Opus 4.6".to_owned()];

    let locked_active = prompt_create(
        PromptCreate {
            title: "C01 Locked Active Prompt".into(),
            description: Some("SECRET-ACTIVE-DESC".into()),
            system_prompt: Some("SECRET-ACTIVE-SYS".into()),
            user_prompt: "SECRET-ACTIVE-BODY".into(),
            is_private: Some(true),
            tags: Some(vec!["public-tag".into()]),
            agents: Some(agents.clone()),
            models: Some(models.clone()),
            ..Default::default()
        },
        &state,
    )
    .unwrap();

    let unlocked_trashed = prompt_create(
        PromptCreate {
            title: "C02 Unlocked Trashed Prompt".into(),
            description: Some("Public trashed description".into()),
            user_prompt: "Public trashed body".into(),
            agents: Some(agents.clone()),
            models: Some(models.clone()),
            ..Default::default()
        },
        &state,
    )
    .unwrap();

    let locked_trashed = prompt_create(
        PromptCreate {
            title: "C03 Locked Trashed Prompt".into(),
            description: Some("SECRET-TRASH-DESC".into()),
            system_prompt: Some("SECRET-TRASH-SYS".into()),
            user_prompt: "SECRET-TRASH-BODY".into(),
            is_private: Some(true),
            agents: Some(agents.clone()),
            models: Some(models.clone()),
            ..Default::default()
        },
        &state,
    )
    .unwrap();

    let auth = state.authorization_snapshot().unwrap();
    prompt_trash_at(unlocked_trashed.id.clone(), auth, &state).unwrap();
    prompt_trash_at(locked_trashed.id.clone(), auth, &state).unwrap();
    security_lock(&state).unwrap();

    let mut w = Window::with_context(state.state.clone(), by_title(), desktop());
    w.core.set_viewport(size(px(1200.), px(800.)));
    w.render();

    // 1. Locked private Info dialog from Active Library List row (full badges, no overflow folding).
    w.invoke(&format!("prompt-row-{}", locked_active.id));
    let info_badges = format!("prompt-info-badges-{}", locked_active.id);
    w.until(|w| w.find(&info_badges).is_some());
    assert!(w.find("prompt-editor").is_none());
    for (i, name) in agents.iter().enumerate() {
        let tid = format!("{info_badges}-agent-{i}");
        assert_eq!(w.label(&tid), format!("Target Agent: {name}"));
        assert!(in_view(
            &w,
            &format!("prompt-info-{}", locked_active.id),
            &tid
        ));
    }
    for (i, name) in models.iter().enumerate() {
        let tid = format!("{info_badges}-model-{i}");
        assert_eq!(w.label(&tid), format!("Target Model: {name}"));
        assert!(in_view(
            &w,
            &format!("prompt-info-{}", locked_active.id),
            &tid
        ));
    }
    assert!(!w.text.values().any(|t| t.contains("SECRET-ACTIVE")));
    assert!(
        !w.nodes
            .values()
            .any(|n| format!("{:?}", n.accessibility).contains("SECRET-ACTIVE"))
    );
    w.press("prompt-info-close");
    w.until(|w| w.find(&info_badges).is_none());

    // 2. Locked private Info dialog via Editor Screen::Locked (Commands lookup path).
    w.command("mod+k");
    let cmd_hit = format!("commands-prompt-{}", locked_active.id);
    w.until(|w| w.find(&cmd_hit).is_some());
    w.press(&cmd_hit);
    w.until(|w| w.find(&info_badges).is_some());
    for (i, name) in agents.iter().enumerate() {
        assert_eq!(
            w.label(&format!("{info_badges}-agent-{i}")),
            format!("Target Agent: {name}")
        );
    }
    for (i, name) in models.iter().enumerate() {
        assert_eq!(
            w.label(&format!("{info_badges}-model-{i}")),
            format!("Target Model: {name}")
        );
    }
    assert!(!w.text.values().any(|t| t.contains("SECRET-ACTIVE")));
    w.press("prompt-info-close");
    w.until(|w| w.find(&info_badges).is_none());
    w.press("nav-back");
    w.until(|w| w.find("filter-trash").is_some());

    // 3. Trash read-only detail dialogs (unlocked & locked private).
    w.press("filter-trash");
    w.until(|w| {
        w.settled()
            && w.find(&format!("prompt-row-{}", unlocked_trashed.id))
                .is_some()
    });

    // Unlocked trashed prompt shows full Classification Badges plus content.
    w.invoke(&format!("prompt-row-{}", unlocked_trashed.id));
    w.until(|w| w.find("trash-detail-badges").is_some());
    for (i, name) in agents.iter().enumerate() {
        assert_eq!(
            w.label(&format!("trash-detail-badges-agent-{i}")),
            format!("Target Agent: {name}")
        );
    }
    for (i, name) in models.iter().enumerate() {
        assert_eq!(
            w.label(&format!("trash-detail-badges-model-{i}")),
            format!("Target Model: {name}")
        );
    }
    assert!(w.text.values().any(|t| t.contains("Public trashed body")));
    w.press("trash-detail-close");
    w.until(|w| w.find("trash-detail-dialog").is_none());

    // Locked private trashed prompt shows full public Classification Badges without leaking secrets.
    w.invoke(&format!("prompt-row-{}", locked_trashed.id));
    w.until(|w| w.find("trash-detail-locked").is_some() && w.find("trash-detail-badges").is_some());
    for (i, name) in agents.iter().enumerate() {
        assert_eq!(
            w.label(&format!("trash-detail-badges-agent-{i}")),
            format!("Target Agent: {name}")
        );
    }
    for (i, name) in models.iter().enumerate() {
        assert_eq!(
            w.label(&format!("trash-detail-badges-model-{i}")),
            format!("Target Model: {name}")
        );
    }
    assert!(!w.text.values().any(|t| t.contains("SECRET-TRASH")));
    assert!(
        !w.nodes
            .values()
            .any(|n| format!("{:?}", n.accessibility).contains("SECRET-TRASH"))
    );
    w.press("trash-detail-close");
    w.until(|w| w.find("trash-detail-dialog").is_none());
}

#[test]
fn classification_badges_localize_labels_and_overflow_in_all_seven_locales() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let prompt = prompt_create(
        PromptCreate {
            title: "Locale Badge Probe".into(),
            description: Some("Localized summary".into()),
            user_prompt: "Body".into(),
            agents: Some(vec!["Claude Code".into(), "Codex".into()]),
            models: Some(vec!["GPT-5.4".into(), "Claude Opus 4.6".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();

    for language in prompthub_native::locale::LANGUAGES {
        let words = crate::classification_badges::BadgeWords::for_tag(language);
        let mut w = Window::with_context(state.state.clone(), by_title(), desktop().with(language));
        w.core.set_viewport(size(px(1200.), px(800.)));
        w.render();

        let agent_tid = format!("prompt-badge-agent-0-{}", prompt.id);
        let model_tid = format!("prompt-badge-model-0-{}", prompt.id);
        let overflow_tid = format!("prompt-badge-overflow-{}", prompt.id);
        let reading_tid = format!("prompt-reading-{}", prompt.id);
        assert_eq!(
            w.label(&agent_tid),
            format!("{}: Claude Code", words.agent_label),
            "{language}"
        );
        assert_eq!(
            w.label(&model_tid),
            format!("{}: GPT-5.4", words.model_label),
            "{language}"
        );
        assert!(
            w.label(&overflow_tid).contains(&words.overflow(2)),
            "{language}: {}",
            w.label(&overflow_tid)
        );
        assert!(
            w.label(&reading_tid).contains(words.agents_label)
                && w.label(&reading_tid).contains(words.models_label),
            "{language}: {}",
            w.label(&reading_tid)
        );
    }
}
