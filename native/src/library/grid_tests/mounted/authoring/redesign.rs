use super::*;

fn rect(window: &Window, name: &str) -> Bounds<Points> {
    let m = window.core.measure(window.id(name)).unwrap();
    Bounds::new(m.page, m.frame.size)
}

fn in_editor_layer(window: &Window, node: NodeId) -> bool {
    let root = window.id("prompt-editor");
    let Some(start) = window.order.iter().position(|&id| id == root) else {
        return false;
    };
    window.order[start..].contains(&node)
}

fn focus_node(window: &mut Window, name: &str) {
    let id = window.id(name);
    window
        .core
        .component_event(id, EventKind::Focus, &EventPayload::None);
    window.render();
}

#[test]
fn editor_body_flex_fills_remaining_content_height_and_traverses_tabs_at_both_viewports() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let id = prompt_create(
        PromptCreate {
            title: "Adaptive body".into(),
            user_prompt: "Short initial body".into(),
            tags: Some(vec!["alpha".into(), "Beta".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;

    let mut window = Window::new(state.state.clone(), by_title());
    window.key(&format!("prompt-row-{id}"), "Enter");
    window.until(|w| w.find("editor-body").is_some());

    // Inline Classification strip shows existing tags immediately in Content and removes cleanly.
    assert!(window.find("editor-classification-strip").is_some());
    assert!(window.find("editor-strip-remove-tag-0").is_some());
    assert!(window.find("editor-strip-remove-tag-1").is_some());
    window.press("editor-strip-remove-tag-0");
    assert!(window.find("editor-strip-remove-tag-1").is_none());
    assert!(window.label("editor-strip-remove-tag-0").contains("Beta"));

    // Adaptive container up to 1120x860 on large viewports.
    window.core.set_viewport(size(px(1440.), px(1000.)));
    window.render();
    let large_modal = rect(&window, "prompt-editor");
    assert!(
        (large_modal.size.width.0 - 1120.).abs() <= 1.,
        "expected modal max width 1120, got {:?}",
        large_modal.size
    );
    assert!(
        (large_modal.size.height.0 - 860.).abs() <= 1.,
        "expected modal max height 860, got {:?}",
        large_modal.size
    );

    // Empty System Prompt starts collapsed on open.
    assert!(window.find("editor-system").is_none());
    let toggle = window.id("editor-system-toggle");
    assert_eq!(
        window.nodes[&toggle].accessibility.state.expanded,
        Some(false)
    );

    let long_body = (1..=200)
        .map(|i| format!("Line {i:03} of a long prompt body"))
        .collect::<Vec<_>>()
        .join("\n");

    for (width, height, min_body_height) in [(1200., 800., 420.), (720., 600., 240.)] {
        window.core.set_viewport(size(px(width), px(height)));
        window.render();

        let modal = rect(&window, "prompt-editor");
        let pane = rect(&window, "editor-draft-scroll");
        let body = rect(&window, "editor-body");
        let body_id = window.id("editor-body");

        assert!(modal.size.width.0 <= width && modal.size.height.0 <= height);
        assert!(
            body.size.height.0 >= min_body_height,
            "{width}x{height}: editor-body height {} was too small (pane height {})",
            body.size.height.0,
            pane.size.height.0
        );
        let dead_band = (pane.bottom().0 - body.bottom().0).abs();
        assert!(
            dead_band <= 12.,
            "{width}x{height}: dead blank band of {dead_band}px beneath editor-body (pane bottom {}, body bottom {})",
            pane.bottom().0,
            body.bottom().0
        );

        // Multiline mode and internal scrolling are active even without a fixed height.
        let cfg = &window.inputs[&body_id];
        assert!(
            cfg.multiline,
            "{width}x{height}: editor-body must be multiline"
        );
        assert!(
            cfg.scrollbar_visible,
            "{width}x{height}: editor-body must support internal scrolling"
        );
        let height_before = body.size.height.0;
        window.type_value("editor-body", &long_body);
        let body_after = rect(&window, "editor-body");
        assert!(
            (body_after.size.height.0 - height_before).abs() <= 2.,
            "{width}x{height}: 200-line body blew out flex height ({height_before} -> {})",
            body_after.size.height.0
        );
        let footer_save = rect(&window, "editor-save");
        assert!(
            footer_save.is_contained_within(&modal),
            "{width}x{height}: footer save clipped outside modal"
        );

        // Both Tab and Shift+Tab traverse out of the flex multiline editor-body cleanly.
        focus_node(&mut window, "editor-body");
        window.editor_command("tab");
        assert_eq!(
            window.focus,
            Some(window.id("editor-copy")),
            "{width}x{height}: Tab from editor-body must reach editor-copy"
        );
        focus_node(&mut window, "editor-body");
        window.editor_command("shift+tab");
        assert_eq!(
            window.focus,
            Some(window.id("editor-system-toggle")),
            "{width}x{height}: Shift+Tab from editor-body must reach editor-system-toggle"
        );
    }

    // Expanding System Prompt shows editor-system, shifts Shift+Tab target, and remains collapsible.
    window.core.set_viewport(size(px(1200.), px(800.)));
    window.render();
    window.press("editor-system-toggle");
    assert!(window.find("editor-system").is_some());
    assert_eq!(
        window.nodes[&window.id("editor-system-toggle")]
            .accessibility
            .state
            .expanded,
        Some(true)
    );
    window.type_value("editor-system", "Act as a careful reviewer.");
    focus_node(&mut window, "editor-body");
    window.editor_command("shift+tab");
    assert_eq!(window.focus, Some(window.id("editor-system")));

    let pane = rect(&window, "editor-draft-scroll");
    let body = rect(&window, "editor-body");
    assert!((pane.bottom().0 - body.bottom().0).abs() <= 12.);

    // Collapsing a non-empty System Prompt hides the box while preserving the draft value.
    window.press("editor-system-toggle");
    assert!(window.find("editor-system").is_none());
    window.press("editor-save");
    window.until(|w| w.text.values().any(|s| s == "Saved"));
    let saved = prompt_get(id.clone(), &state).unwrap();
    assert_eq!(
        saved.system_prompt.as_deref(),
        Some("Act as a careful reviewer.")
    );
    assert_eq!(saved.tags, ["Beta"]);

    // Reopening a prompt with a non-empty System Prompt auto-expands it and allows collapsing.
    window.press("editor-close");
    window.key(&format!("prompt-row-{id}"), "Enter");
    window.until(|w| w.find("editor-body").is_some());
    assert!(window.find("editor-system").is_some());
    assert_eq!(
        window.nodes[&window.id("editor-system-toggle")]
            .accessibility
            .state
            .expanded,
        Some(true)
    );
    window.press("editor-system-toggle");
    assert!(window.find("editor-system").is_none());
}

#[test]
fn editor_header_and_native_glass_rail_remove_clutter_and_support_keyboard_nav() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let id = prompt_create(
        PromptCreate {
            title: "Header and rail".into(),
            user_prompt: "Body text".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;

    let context = EngineContext::default()
        .with(commands::ObserveIcons)
        .with(commands::Workbench(nsh_core::element::Environment {
            os: nsh_core::platform::Os::Windows,
            idiom: nsh_core::platform::Idiom::Desktop,
            ..Default::default()
        }));
    let mut window = Window::with_context(state.state.clone(), by_title(), context);
    window.key(&format!("prompt-row-{id}"), "Enter");
    window.until(|w| w.find("editor-body").is_some());

    // Header has uncluttered title anchor (no "Edit prompt" / "Title" prefix text),
    // localized placeholder, accessible label, initial focus, and tabular saved metadata.
    let title_id = window.id("editor-title");
    assert_eq!(window.focus, Some(title_id));
    assert_eq!(window.label("editor-title"), "Title");
    assert_eq!(window.inputs[&title_id].placeholder, "Prompt title");
    assert_eq!(window.label("prompt-editor"), "Edit prompt");
    let header_bounds = rect(&window, "editor-header");
    let header_texts: Vec<&str> = window
        .text
        .iter()
        .filter_map(|(&node, value)| {
            if !in_editor_layer(&window, node) {
                return None;
            }
            let m = window.core.measure(node)?;
            let b = Bounds::new(m.page, m.frame.size);
            b.is_contained_within(&header_bounds)
                .then_some(value.as_str())
        })
        .collect();
    assert!(
        !header_texts
            .iter()
            .any(|t| *t == "Edit prompt" || *t == "Title"),
        "header must not show 'Edit prompt' or 'Title' prefix text, saw: {header_texts:?}"
    );

    let meta_id = window.id("editor-header-meta");
    assert!(
        window.text[&meta_id].contains("v1") && window.text[&meta_id].contains("0"),
        "expected v1 and usage count in header metadata, got {:?}",
        window.text[&meta_id]
    );
    assert!(
        window.text_styles[&meta_id]
            .font_variant
            .has(nsh_core::FontVariant::TABULAR_NUMS)
    );

    // Unlock guidance is on the disabled Public/Private switch (hint), NOT in the left rail.
    let private_id = window.id("editor-private");
    assert!(window.nodes[&private_id].accessibility.state.disabled);
    assert_eq!(
        window.nodes[&private_id].accessibility.hint.as_deref(),
        Some("To make this prompt private, unlock it under Settings > Security.")
    );
    let nav_bounds = rect(&window, "editor-navigation");
    assert!(
        !window.text.iter().any(|(&node, value)| {
            in_editor_layer(&window, node)
                && value.contains("Settings > Security")
                && window.core.measure(node).is_some_and(|m| {
                    Bounds::new(m.page, m.frame.size).is_contained_within(&nav_bounds)
                })
        }),
        "unlock guidance must be moved out of the left navigation rail"
    );

    // Grouped Native Glass rail headers are calm sentence-case body-face.
    let auth_hdr = window.id("editor-group-authoring");
    let org_hdr = window.id("editor-group-organization");
    assert_eq!(window.text[&auth_hdr], "Authoring");
    assert_eq!(window.text[&org_hdr], "Organization");
    assert_ne!(window.text_styles[&auth_hdr].font_weight, 500);
    assert_ne!(window.text_styles[&org_hdr].font_weight, 500);

    // All 8 tabs are left-aligned >= 36px rows in grouped visual order with static Kubai icons
    // and zero active underlines.
    let expected_order = [
        "editor-definition",
        "editor-preview",
        "editor-variables",
        "editor-playground",
        "editor-metadata",
        "editor-references",
        "editor-media",
        "editor-history",
    ];
    let mut prev_y = -1.0_f32;
    for tab_name in expected_order {
        let tab_id = window.id(tab_name);
        assert_eq!(
            window.nodes[&tab_id].accessibility.role,
            AccessibilityRole::Tab
        );
        assert!(window.nodes[&tab_id].focus_stop(true));
        let tab_rect = rect(&window, tab_name);
        assert!(
            tab_rect.size.height.0 >= 36.,
            "{tab_name} height {} < 36",
            tab_rect.size.height.0
        );
        assert!(
            tab_rect.origin.y.0 > prev_y,
            "{tab_name} out of vertical order ({} <= {prev_y})",
            tab_rect.origin.y.0
        );
        prev_y = tab_rect.origin.y.0;
        // Static Kubai Line icon inside each rail row.
        assert!(
            window.nodes.iter().any(|(nid, props)| {
                in_editor_layer(&window, *nid)
                    && props.accessibility.role == AccessibilityRole::Image
                    && window.core.measure(*nid).is_some_and(|m| {
                        Bounds::new(m.page, m.frame.size).is_contained_within(&tab_rect)
                    })
            }),
            "{tab_name} missing Kubai Line icon"
        );
    }
    // Leading 3px focus-color selection marker on active tab, zero underline on active tab caption.
    let active_marker = rect(&window, "editor-definition-marker");
    assert_eq!(active_marker.size.width, px(3.));
    let active_tab_rect = rect(&window, "editor-definition");
    for (&tid, style) in &window.text_styles {
        if in_editor_layer(&window, tid)
            && window.core.measure(tid).is_some_and(|m| {
                Bounds::new(m.page, m.frame.size).is_contained_within(&active_tab_rect)
            })
        {
            assert!(
                !style.decoration.underline,
                "active rail tab must not render a legacy underline"
            );
            assert_ne!(style.font_weight, 500);
        }
    }

    // Keyboard navigation traverses grouped rail in order via ArrowDown, ArrowUp, End, Home.
    window.key("editor-definition", "ArrowDown");
    assert_eq!(window.focus, Some(window.id("editor-preview")));
    window.key("editor-preview", "ArrowDown");
    assert_eq!(window.focus, Some(window.id("editor-variables")));
    window.key("editor-variables", "ArrowDown");
    assert_eq!(window.focus, Some(window.id("editor-playground")));
    window.key("editor-playground", "ArrowDown");
    assert_eq!(window.focus, Some(window.id("editor-metadata")));
    window.key("editor-metadata", "End");
    assert_eq!(window.focus, Some(window.id("editor-history")));
    window.key("editor-history", "ArrowUp");
    assert_eq!(window.focus, Some(window.id("editor-media")));
    window.key("editor-media", "Home");
    assert_eq!(window.focus, Some(window.id("editor-definition")));

    // Pinned bottom utility footer has Duplicate and visually distinct Move to Trash.
    let dup_rect = rect(&window, "editor-duplicate");
    let del_rect = rect(&window, "editor-delete");
    let history_rect = rect(&window, "editor-history");
    assert!(dup_rect.origin.y >= history_rect.bottom());
    assert!(del_rect.origin.y > dup_rect.origin.y);
    assert!(dup_rect.size.height.0 >= 36. && del_rect.size.height.0 >= 36.);
    let dup_ink = window
        .text_styles
        .iter()
        .find_map(|(&tid, s)| {
            (in_editor_layer(&window, tid)
                && window.core.measure(tid).is_some_and(|m| {
                    Bounds::new(m.page, m.frame.size).is_contained_within(&dup_rect)
                }))
            .then_some(s.color)
        })
        .unwrap();
    let del_ink = window
        .text_styles
        .iter()
        .find_map(|(&tid, s)| {
            (in_editor_layer(&window, tid)
                && window.core.measure(tid).is_some_and(|m| {
                    Bounds::new(m.page, m.frame.size).is_contained_within(&del_rect)
                }))
            .then_some(s.color)
        })
        .unwrap();
    assert_ne!(
        dup_ink, del_ink,
        "Move to Trash must be visually distinct from Duplicate"
    );

    // Narrow 720x600 viewport keeps pinned utilities and header unclipped inside prompt-editor.
    window.core.set_viewport(size(px(720.), px(600.)));
    window.render();
    let modal = rect(&window, "prompt-editor");
    for name in [
        "editor-title",
        "editor-private",
        "editor-duplicate",
        "editor-delete",
        "editor-save",
    ] {
        let item = rect(&window, name);
        assert!(
            item.is_contained_within(&modal),
            "720x600: {name} clipped outside modal ({item:?} vs {modal:?})"
        );
    }

    // New unsaved prompt omits header revision/usage metadata and rail utilities.
    window.press("editor-close");
    window.press("prompt-new");
    window.until(|w| w.find("editor-title").is_some());
    assert!(window.find("editor-header-meta").is_none());
    assert!(window.find("editor-duplicate").is_none());
    assert!(window.find("editor-delete").is_none());
}

#[test]
fn chat_mode_uses_gestalt_spacing_segmented_roles_and_adaptive_heights() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let id = prompt_create(
        PromptCreate {
            title: "Chat design".into(),
            messages: Some(vec![PromptMessage {
                role: "user".into(),
                content: "First turn".into(),
            }]),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;

    let mut window = Window::new(state.state.clone(), by_title());
    window.key(&format!("prompt-row-{id}"), "Enter");
    window.until(|w| w.find("editor-message-0").is_some());

    // Text/Chat mode switcher uses segmented control with zero active underlines.
    let mode_seg = rect(&window, "editor-mode-segmented");
    for (&tid, style) in &window.text_styles {
        if in_editor_layer(&window, tid)
            && window
                .core
                .measure(tid)
                .is_some_and(|m| Bounds::new(m.page, m.frame.size).is_contained_within(&mode_seg))
        {
            assert!(
                !style.decoration.underline,
                "mode segmented control must not use active underlines"
            );
            assert_ne!(style.font_weight, 500);
        }
    }

    // Single-message chat flex-fills remaining pane height generously at 1200x800 and 720x600.
    let msg0_1200 = rect(&window, "editor-message-0");
    assert!(
        msg0_1200.size.height.0 >= 320.,
        "single-message chat height {} should flex-fill available height",
        msg0_1200.size.height.0
    );
    window.core.set_viewport(size(px(720.), px(600.)));
    window.render();
    let msg0_720 = rect(&window, "editor-message-0");
    let modal_720 = rect(&window, "prompt-editor");
    assert!(msg0_720.size.height.0 >= 140.);
    assert!(rect(&window, "editor-add-assistant").is_contained_within(&modal_720));

    // Add a second message to verify multi-row Gestalt spacing (intra-group < sibling-group),
    // segmented role toggles without underlines, aligned reorder/remove, and generous input height.
    window.core.set_viewport(size(px(1200.), px(800.)));
    window.render();
    window.press("editor-add-assistant");
    window.until(|w| w.find("editor-message-1").is_some());
    assert!(window.find("editor-chat-scroll").is_some());

    let role0_bar = rect(&window, "editor-role-group-0");
    let msg0 = rect(&window, "editor-message-0");
    let role1_bar = rect(&window, "editor-role-group-1");
    let msg1 = rect(&window, "editor-message-1");

    let intra_gap = msg0.origin.y.0 - role0_bar.bottom().0;
    let sibling_gap = role1_bar.origin.y.0 - msg0.bottom().0;
    assert!(
        intra_gap > 0. && sibling_gap > intra_gap,
        "expected Gestalt hierarchy intra_gap ({intra_gap}) < sibling_gap ({sibling_gap})"
    );
    assert!(
        msg0.size.height.0 >= 136. && msg1.size.height.0 >= 136.,
        "multi-message inputs must have generous height >= 136px, got {} and {}",
        msg0.size.height.0,
        msg1.size.height.0
    );

    // Role segmented buttons have no active underlines.
    for (&tid, style) in &window.text_styles {
        if in_editor_layer(&window, tid)
            && window
                .core
                .measure(tid)
                .is_some_and(|m| Bounds::new(m.page, m.frame.size).is_contained_within(&role0_bar))
        {
            assert!(
                !style.decoration.underline,
                "chat role segmented toggle must not render an active underline"
            );
            assert_ne!(style.font_weight, 500);
        }
    }

    // Reorder and remove buttons stay vertically aligned with the role toggle bar.
    let down0 = rect(&window, "editor-down-0");
    let remove0 = rect(&window, "editor-remove-message-0");
    assert!((down0.center().y.0 - role0_bar.center().y.0).abs() <= 4.);
    assert!((remove0.center().y.0 - role0_bar.center().y.0).abs() <= 4.);

    // Tab and Shift+Tab traverse cleanly out of multiline chat inputs.
    focus_node(&mut window, "editor-message-0");
    window.editor_command("tab");
    assert_eq!(window.focus, Some(window.id("editor-role-1-system")));
    focus_node(&mut window, "editor-message-0");
    window.editor_command("shift+tab");
    assert_eq!(window.focus, Some(window.id("editor-remove-message-0")));
}

#[test]
fn redesigned_editor_preserves_locked_info_trash_details_multiselect_and_auth_guards() {
    use prompthub_core::commands::prompt::prompt_trash_at;
    use prompthub_core::commands::security::security_unlock;

    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let password = "isolated redesign passphrase";
    security_set_master_password(password.into(), &state).unwrap();
    let private_id = prompt_create(
        PromptCreate {
            title: "Secret Prompt".into(),
            user_prompt: "Classified text".into(),
            is_private: Some(true),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;
    let public_id = prompt_create(
        PromptCreate {
            title: "Public Prompt".into(),
            user_prompt: "Open body".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;
    let trashed_id = prompt_create(
        PromptCreate {
            title: "Trashed Prompt".into(),
            user_prompt: "Soft deleted".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;
    let auth = state.authorization_snapshot().unwrap();
    prompt_trash_at(trashed_id.clone(), auth, &state).unwrap();

    // While unlocked, editor shows Lock button in header and enabled Private switch with metadata hint;
    // lock + immediate unlock revokes the private editor cleanly.
    let mut window = Window::with_context(
        state.state.clone(),
        by_title(),
        EngineContext::default()
            .with(commands::WatchAccess)
            .with(commands::Workbench(nsh_core::element::Environment {
                os: nsh_core::platform::Os::Windows,
                idiom: nsh_core::platform::Idiom::Desktop,
                ..Default::default()
            })),
    );
    window.key(&format!("prompt-row-{private_id}"), "Enter");
    window.until(|w| w.find("editor-body").is_some());
    assert!(window.find("editor-lock").is_some());
    let priv_switch = window.id("editor-private");
    assert!(!window.nodes[&priv_switch].accessibility.state.disabled);
    assert_eq!(
        window.nodes[&priv_switch].accessibility.hint.as_deref(),
        Some("Locking hides private content. Titles and tags stay visible.")
    );
    security_lock(&state).unwrap();
    security_unlock(password.into(), &state).unwrap();
    window.until(|w| w.find("editor-notice").is_some());
    assert!(window.find("editor-body").is_none());
    window.press("editor-notice-close");
    window.until(|w| w.find("editor-notice").is_none());

    // While locked, clicking a private prompt opens locked Info (NOT prompt-editor).
    security_lock(&state).unwrap();
    let priv_row = format!("prompt-row-{private_id}");
    window.until(|w| {
        w.find(&priv_row).is_some() && w.label(&priv_row).contains("Locked") && w.settled()
    });
    window.key(&priv_row, "Enter");
    let info_id = format!("prompt-info-{private_id}");
    window.until(|w| w.find(&info_id).is_some());
    assert!(window.find("prompt-editor").is_none());
    window.press("prompt-info-close");
    window.until(|w| w.find(&info_id).is_none());

    // Multi-select body click toggles membership without opening prompt-editor.
    window.press("batch-toggle");
    window.invoke(&format!("prompt-row-{public_id}"));
    assert_eq!(window.label("batch-count"), "Selected: 1 · Off page: 0");
    assert!(window.find("prompt-editor").is_none());
    window.press("batch-toggle");

    // Trash row opens read-only trash-detail-dialog (NOT prompt-editor).
    window.press("filter-trash");
    window.until(|w| w.find(&format!("prompt-row-{trashed_id}")).is_some());
    window.key(&format!("prompt-row-{trashed_id}"), "Enter");
    window.until(|w| w.find("trash-detail-dialog").is_some());
    assert!(window.find("prompt-editor").is_none());
    window.press("trash-detail-close");
    window.until(|w| w.find("trash-detail-dialog").is_none());
}

#[test]
fn redesigned_editor_localizes_group_headers_disclosure_and_placeholder_in_all_seven_locales() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let id = prompt_create(
        PromptCreate {
            title: "Locale probe".into(),
            user_prompt: "Body".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;

    for language in prompthub_native::locale::LANGUAGES {
        let words = crate::editor::Words::for_tag(language);
        let mut window = Window::with_context(
            state.state.clone(),
            by_title(),
            EngineContext::default().with(language),
        );
        window.key(&format!("prompt-row-{id}"), "Enter");
        window.until(|w| w.find("editor-body").is_some());
        assert_eq!(
            window.inputs[&window.id("editor-title")].placeholder,
            words.title_placeholder,
            "{language}"
        );
        assert_eq!(
            window.text[&window.id("editor-group-authoring")],
            words.group_authoring,
            "{language}"
        );
        assert_eq!(
            window.text[&window.id("editor-group-organization")],
            words.group_organization,
            "{language}"
        );
        assert_eq!(
            window.label("editor-system-toggle"),
            words.add_system,
            "{language}"
        );
    }
}

fn assert_clean_styles_within(window: &Window, region: Bounds<Points>, context: &str) {
    for (&tid, style) in &window.text_styles {
        if in_editor_layer(window, tid)
            && window
                .core
                .measure(tid)
                .is_some_and(|m| Bounds::new(m.page, m.frame.size).is_contained_within(&region))
        {
            assert!(
                !style.decoration.underline,
                "{context}: legacy underline detected on text node {:?}",
                window.text.get(&tid)
            );
            assert_ne!(
                style.font_weight,
                500,
                "{context}: forbidden FontWeight::MEDIUM (500) on text node {:?}",
                window.text.get(&tid)
            );
        }
    }
}

#[test]
fn variables_tab_uses_segmented_kinds_chips_gestalt_spacing_and_narrow_reflow() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let id = prompt_create(
        PromptCreate {
            title: "Variable parity".into(),
            user_prompt: "Greet {{who}} in {{city}}".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;

    let (sender, reading) = tokio::sync::watch::channel(Reading::default());
    let mut window = Window::with_context(
        state.state.clone(),
        by_title(),
        EngineContext::default().with(reading),
    );
    window.key(&format!("prompt-row-{id}"), "Enter");
    window.until(|w| w.find("editor-body").is_some());
    window.press("editor-variables");
    window.until(|w| w.find("editor-discover").is_some());
    window.press("editor-discover");
    window.until(|w| w.find("editor-variable-kind-group-1").is_some());

    // Segmented variable kind controls & Required chip toggles have zero underlines or MEDIUM weight.
    let var_pane = rect(&window, "editor-variables-pane");
    assert_clean_styles_within(&window, var_pane, "variables tab");

    // Selecting "Choice" via segmented control reveals options input and updates pressed state.
    window.press("editor-variable-select-0");
    assert_eq!(
        window.nodes[&window.id("editor-variable-select-0")]
            .accessibility
            .state
            .pressed,
        Some(Checked::True)
    );
    assert!(window.find("editor-options-0").is_some());

    // Toggle Required chip cleanly without underlines.
    assert_eq!(
        window.nodes[&window.id("editor-required-0")]
            .accessibility
            .state
            .pressed,
        Some(Checked::True)
    );
    window.press("editor-required-0");
    assert_eq!(
        window.nodes[&window.id("editor-required-0")]
            .accessibility
            .state
            .pressed,
        Some(Checked::False)
    );

    // Gestalt spacing: intra-group gap within variable 0 < sibling gap before variable 1.
    let name0 = rect(&window, "editor-name-0");
    let kind0 = rect(&window, "editor-variable-kind-group-0");
    let def0 = rect(&window, "editor-default-0");
    let kind1 = rect(&window, "editor-variable-kind-group-1");
    let intra = kind0.origin.y.0 - name0.bottom().0;
    let sibling = kind1.origin.y.0 - def0.bottom().0;
    assert!(
        intra > 0. && sibling > intra,
        "expected variables Gestalt hierarchy intra ({intra}) < sibling ({sibling})"
    );

    // Narrow 720x600 viewport and 150% text zoom reflow without horizontal clipping.
    window.core.set_viewport(size(px(720.), px(600.)));
    sender.send_replace(Reading {
        percent: 150,
        contrast: false,
    });
    window.render();
    let modal = rect(&window, "prompt-editor");
    for name in [
        "editor-discover",
        "editor-add-variable",
        "editor-variable-text-0",
        "editor-variable-select-0",
        "editor-required-0",
        "editor-remove-variable-0",
        "editor-name-0",
        "editor-label-0",
    ] {
        let item = rect(&window, name);
        assert!(
            item.origin.x >= modal.origin.x && item.right() <= modal.right(),
            "720x600 @150%: {name} clipped horizontally ({item:?} vs {modal:?})"
        );
    }
}

#[test]
fn preview_tab_uses_full_height_opaque_reading_well_and_respects_auth_revocation() {
    use prompthub_core::commands::security::security_unlock;

    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let password = "preview parity passphrase";
    security_set_master_password(password.into(), &state).unwrap();
    let id = prompt_create(
        PromptCreate {
            title: "Preview parity".into(),
            user_prompt: "Hello {{who}}".into(),
            is_private: Some(true),
            variables: Some(vec![Variable {
                name: "who".into(),
                label: Some("Recipient".into()),
                r#type: "select".into(),
                required: true,
                default_value: Some("Ada".into()),
                options: Some(vec!["Ada".into(), "Grace".into()]),
            }]),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;

    let mut window = Window::with_context(
        state.state.clone(),
        by_title(),
        EngineContext::default()
            .with(commands::WatchAccess)
            .with(commands::Workbench(nsh_core::element::Environment {
                os: nsh_core::platform::Os::Windows,
                idiom: nsh_core::platform::Idiom::Desktop,
                ..Default::default()
            })),
    );
    window.key(&format!("prompt-row-{id}"), "Enter");
    window.until(|w| w.find("editor-body").is_some());
    window.type_value("editor-body", "Draft hello {{who}}!");
    window.press("editor-preview");
    window.until(|w| w.find("editor-preview-text").is_some());

    // Draft substitution works without incrementing usage count.
    assert_eq!(
        window.text[&window.id("editor-preview-text")],
        "Draft hello Ada!"
    );
    assert_eq!(prompt_get(id.clone(), &state).unwrap().usage_count, 0);

    // Selecting choice chip updates rendered output and shows pressed state without underlines.
    window.press("editor-choice-0-1");
    window.until(|w| {
        w.find("editor-preview-text")
            .is_some_and(|n| w.text[&n] == "Draft hello Grace!")
    });
    assert_eq!(
        window.nodes[&window.id("editor-choice-0-1")]
            .accessibility
            .state
            .pressed,
        Some(Checked::True)
    );
    assert_eq!(prompt_get(id.clone(), &state).unwrap().usage_count, 0);

    // Generous full-height opaque reading well eliminates dead blank space at 1200x800 and 720x600.
    for (width, height, min_well_height) in [(1200., 800., 260.), (720., 600., 140.)] {
        window.core.set_viewport(size(px(width), px(height)));
        window.render();
        let pane = rect(&window, "editor-preview-pane");
        let well = rect(&window, "editor-preview-well");
        let modal = rect(&window, "prompt-editor");
        assert!(
            well.size.height.0 >= min_well_height,
            "{width}x{height}: editor-preview-well height {} < {min_well_height}",
            well.size.height.0
        );
        let dead_band = (pane.bottom().0 - well.bottom().0).abs();
        assert!(
            dead_band <= 12.,
            "{width}x{height}: dead band {dead_band}px beneath editor-preview-well"
        );
        assert!(well.origin.x >= modal.origin.x && well.right() <= modal.right());
        assert_clean_styles_within(&window, pane, "preview tab");
    }

    // Authorization revocation clears private preview immediately even after immediate unlock.
    security_lock(&state).unwrap();
    security_unlock(password.into(), &state).unwrap();
    window.until(|w| w.find("editor-notice").is_some());
    assert!(window.find("editor-preview-text").is_none());
    assert!(
        !window
            .text
            .values()
            .any(|s| s.contains("Draft hello Grace"))
    );
}

#[test]
fn metadata_tab_groups_sections_cleanly_replaces_underlined_choices_and_reflows() {
    use prompthub_core::commands::folder::folder_create;
    use prompthub_core::services::folder::CreateFolderInput;

    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let folder = folder_create(
        CreateFolderInput {
            name: "Engineering".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let id = prompt_create(
        PromptCreate {
            title: "Metadata parity".into(),
            user_prompt: "Body".into(),
            tags: Some(vec!["Rust".into(), "rust".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;

    let (sender, reading) = tokio::sync::watch::channel(Reading::default());
    let mut window = Window::with_context(
        state.state.clone(),
        by_title(),
        EngineContext::default().with(reading),
    );
    window.key(&format!("prompt-row-{id}"), "Enter");
    window.until(|w| w.find("editor-body").is_some());
    window.press("editor-metadata");
    window.until(|w| w.find("editor-metadata-folder").is_some());

    // All five logical Metadata groups exist with clean vertical separation and zero underlines.
    let flags = rect(&window, "editor-metadata-flags");
    let details = rect(&window, "editor-metadata-details");
    let tags = rect(&window, "editor-metadata-tags");
    let types = rect(&window, "editor-metadata-types");
    let folder_sec = rect(&window, "editor-metadata-folder");
    assert!(flags.bottom() < details.origin.y);
    assert!(details.bottom() < tags.origin.y);
    assert!(tags.bottom() < types.origin.y);
    assert!(types.bottom() < folder_sec.origin.y);

    // Toggle Pin/Favorite chips, built-in type segmented control, and folder chip cleanly.
    window.press("editor-pin");
    window.press("editor-favorite");
    window.press("editor-type-image");
    window.press(&format!("editor-folder-{}", folder.id));
    assert_eq!(
        window.nodes[&window.id("editor-pin")]
            .accessibility
            .state
            .pressed,
        Some(Checked::True)
    );
    assert_eq!(
        window.nodes[&window.id("editor-type-image")]
            .accessibility
            .state
            .pressed,
        Some(Checked::True)
    );
    assert_eq!(
        window.nodes[&window.id(&format!("editor-folder-{}", folder.id))]
            .accessibility
            .state
            .pressed,
        Some(Checked::True)
    );
    assert!(window.find("editor-type-segmented").is_some());
    assert!(window.find("editor-base-segmented").is_some());
    assert_clean_styles_within(
        &window,
        rect(&window, "editor-metadata-pane"),
        "metadata tab",
    );

    // Exact case-sensitive tags remain distinct and removable.
    assert!(window.find("editor-remove-tag-0").is_some());
    assert!(window.find("editor-remove-tag-1").is_some());
    window.type_value("editor-tag", "  Rust  ");
    window.press("editor-add-tag");
    assert!(window.find("editor-remove-tag-2").is_none());
    window.type_value("editor-tag", "RUST");
    window.press("editor-add-tag");
    assert!(window.find("editor-remove-tag-2").is_some());

    // Custom type creation preserves base-kind semantics.
    window.press("editor-base-video");
    window.type_value("editor-custom-name", "Storyboard");
    window.press("editor-create-type");
    window.until(|w| w.find("editor-custom-0").is_some());
    assert_eq!(
        window.nodes[&window.id("editor-custom-0")]
            .accessibility
            .state
            .pressed,
        Some(Checked::True)
    );

    // Narrow 720x600 @150% zoom reflows without horizontal clipping.
    window.core.set_viewport(size(px(720.), px(600.)));
    sender.send_replace(Reading {
        percent: 150,
        contrast: false,
    });
    window.render();
    let modal = rect(&window, "prompt-editor");
    for name in [
        "editor-pin",
        "editor-favorite",
        "editor-description",
        "editor-tag",
        "editor-add-tag",
        "editor-type-text",
        "editor-custom-name",
        "editor-create-type",
        "editor-root",
    ] {
        let item = rect(&window, name);
        assert!(
            item.origin.x >= modal.origin.x && item.right() <= modal.right(),
            "720x600 @150%: metadata {name} clipped horizontally ({item:?} vs {modal:?})"
        );
    }

    // Save and verify exact case-sensitive tags, flags, folder, and custom type persisted.
    window.press("editor-save");
    window.until(|w| w.text.values().any(|s| s == "Saved"));
    let saved = prompt_get(id.clone(), &state).unwrap();
    assert!(saved.is_pinned && saved.is_favorite);
    assert_eq!(saved.folder_id.as_deref(), Some(folder.id.as_str()));
    assert_eq!(saved.tags, ["Rust", "rust", "RUST"]);
    assert_eq!(saved.prompt_type, prompthub_core::models::PromptType::Video);
    assert!(saved.type_definition_id.is_some());

    // All 7 locales localize the new Metadata section headings cleanly.
    for language in prompthub_native::locale::LANGUAGES {
        let labels = crate::editor::words::Labels::for_tag(language);
        assert!(!labels.flags.is_empty(), "{language}: empty flags heading");
        assert!(
            !labels.details.is_empty(),
            "{language}: empty details heading"
        );
    }
}

#[test]
fn media_and_references_tabs_align_controls_preserve_semantics_and_reflow_narrow() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let target = prompt_create(
        PromptCreate {
            title: "Referenced Target".into(),
            user_prompt: "Target body".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;
    let id = prompt_create(
        PromptCreate {
            title: "Media and Refs".into(),
            user_prompt: "@@Referenced Target@@".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;

    let (sender, reading) = tokio::sync::watch::channel(Reading::default());
    let mut window = Window::with_context(
        state.state.clone(),
        by_title(),
        EngineContext::default().with(reading),
    );
    window.key(&format!("prompt-row-{id}"), "Enter");
    window.until(|w| w.find("editor-body").is_some());

    // Media tab layout, style hygiene, permission/SSRF check, and narrow reflow.
    window.press("editor-media");
    window.until(|w| w.find("editor-media-pane").is_some());
    assert_clean_styles_within(&window, rect(&window, "editor-media-pane"), "media tab");
    window.type_value("editor-image", "shot.png");
    window.press("editor-add-image");
    assert!(window.find("editor-remove-image-0").is_some());
    window.type_value("editor-image-url", "http://127.0.0.1/blocked.png");
    window.press("editor-download");
    window.until(|w| {
        w.text
            .values()
            .any(|s| s.starts_with("Could not add that file."))
    });

    window.core.set_viewport(size(px(720.), px(600.)));
    sender.send_replace(Reading {
        percent: 150,
        contrast: false,
    });
    window.render();
    let modal = rect(&window, "prompt-editor");
    for name in [
        "editor-image",
        "editor-add-image",
        "editor-choose-image",
        "editor-video",
        "editor-choose-video",
        "editor-image-url",
        "editor-download",
        "editor-check-files",
    ] {
        let item = rect(&window, name);
        assert!(
            item.origin.x >= modal.origin.x && item.right() <= modal.right(),
            "720x600 @150%: media {name} clipped horizontally ({item:?} vs {modal:?})"
        );
    }

    // References tab layout, style hygiene, narrow reflow, outgoing nav guard, and insertion.
    window.press("editor-references");
    let outgoing = format!("editor-outgoing-{target}");
    window.until(|w| {
        w.find("editor-references-pane").is_some()
            && w.find(&outgoing).is_some()
            && w.find(&format!("editor-insert-{target}")).is_some()
    });
    assert_clean_styles_within(
        &window,
        rect(&window, "editor-references-pane"),
        "references tab",
    );
    for name in [
        outgoing.as_str(),
        "editor-reference-search",
        "editor-find",
        &format!("editor-insert-{target}"),
    ] {
        let item = rect(&window, name);
        assert!(
            item.origin.x >= modal.origin.x && item.right() <= modal.right(),
            "720x600 @150%: references {name} clipped horizontally ({item:?} vs {modal:?})"
        );
    }
    // Dirty draft + outgoing nav -> Cancel restores focus to outgoing link.
    window.press(&outgoing);
    window.until(|w| w.find("editor-cancel").is_some());
    window.press("editor-cancel");
    assert_eq!(window.focus, Some(window.id(&outgoing)));
    // Inserting reference returns to Content with the token appended.
    window.press(&format!("editor-insert-{target}"));
    window.until(|w| w.find("editor-body").is_some());
    assert!(
        window.text[&window.id("editor-body")].contains("@@Referenced Target@@"),
        "expected inserted reference in editor-body"
    );
}

#[test]
fn history_tab_uses_segmented_revisions_full_height_diff_well_and_reflows() {
    use prompthub_core::commands::prompt::prompt_update;
    use prompthub_core::commands::security::security_unlock;
    use prompthub_core::services::prompt::PromptUpdate;

    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let password = "history parity passphrase";
    security_set_master_password(password.into(), &state).unwrap();
    let id = prompt_create(
        PromptCreate {
            title: "History parity".into(),
            user_prompt: "Initial draft body".into(),
            is_private: Some(true),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;
    prompt_update(
        id.clone(),
        PromptUpdate {
            user_prompt: Some("Updated private body".into()),
            ..Default::default()
        },
        &state,
    )
    .unwrap();

    let (sender, reading) = tokio::sync::watch::channel(Reading::default());
    let mut window = Window::with_context(
        state.state.clone(),
        by_title(),
        EngineContext::default()
            .with(reading)
            .with(commands::WatchAccess)
            .with(commands::Workbench(nsh_core::element::Environment {
                os: nsh_core::platform::Os::Windows,
                idiom: nsh_core::platform::Idiom::Desktop,
                ..Default::default()
            })),
    );
    window.key(&format!("prompt-row-{id}"), "Enter");
    window.until(|w| w.find("editor-body").is_some());
    window.press("editor-history");
    window.until(|w| w.find("history-diff-well").is_some() && w.find("history-added-0").is_some());

    // Segmented revision selector supports keyboard navigation and has zero underlines/MEDIUM weights.
    assert!(window.find("history-revisions").is_some());
    assert_clean_styles_within(&window, rect(&window, "editor-history-pane"), "history tab");
    window.key("history-v2", "ArrowLeft");
    window.until(|w| w.focus == w.find("history-v1"));
    assert_eq!(
        window.nodes[&window.id("history-v1")]
            .accessibility
            .state
            .pressed,
        Some(Checked::True)
    );
    assert!(window.find("history-restore").is_some());
    window.key("history-v1", "End");
    window.until(|w| w.focus == w.find("history-v2"));

    // Generous full-height opaque diff reading well eliminates dead blank space at 1200x800 and 720x600.
    for (width, height, min_well_height) in [(1200., 800., 280.), (720., 600., 140.)] {
        window.core.set_viewport(size(px(width), px(height)));
        window.render();
        let pane = rect(&window, "editor-history-pane");
        let well = rect(&window, "history-diff-well");
        let modal = rect(&window, "prompt-editor");
        assert!(
            well.size.height.0 >= min_well_height,
            "{width}x{height}: history-diff-well height {} < {min_well_height}",
            well.size.height.0
        );
        let dead_band = (pane.bottom().0 - well.bottom().0).abs();
        assert!(
            dead_band <= 12.,
            "{width}x{height}: dead band {dead_band}px beneath history-diff-well"
        );
        assert!(well.origin.x >= modal.origin.x && well.right() <= modal.right());
    }

    // Zoomed narrow layout stacks removed/added cleanly without horizontal clipping.
    sender.send_replace(Reading {
        percent: 150,
        contrast: false,
    });
    window.render();
    let modal = rect(&window, "prompt-editor");
    let removed = rect(&window, "history-removed-0");
    let added = rect(&window, "history-added-0");
    assert!(removed.bottom() <= added.origin.y);
    assert!(added.origin.x >= modal.origin.x && added.right() <= modal.right());

    // Authorization revocation immediately clears private revision diff content.
    security_lock(&state).unwrap();
    security_unlock(password.into(), &state).unwrap();
    window.until(|w| w.find("editor-notice").is_some());
    assert!(window.find("history-diff-well").is_none());
    assert!(
        !window
            .text
            .values()
            .any(|s| s.contains("Updated private body"))
    );
}

#[test]
fn playground_tabs_controls_and_rows_honor_design_atlas_and_reflow_narrow() {
    use prompthub_core::{
        commands::evaluation as api,
        models::{EvaluatorInput, ExecutionProfileInput, TestCaseInput, TestSetInput},
    };
    use serde_json::json;

    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let id = prompt_create(
        PromptCreate {
            title: "Playground parity".into(),
            user_prompt: "Hello {{who}}".into(),
            variables: Some(vec![Variable {
                name: "who".into(),
                label: Some("Person".into()),
                r#type: "select".into(),
                required: true,
                default_value: Some("Ada".into()),
                options: Some(vec!["Ada".into(), "Grace".into()]),
            }]),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;
    api::profile_save(
        ExecutionProfileInput {
            profile_id: None,
            name: "Local Echo".into(),
            provider: "mock".into(),
            endpoint: None,
            model: "local".into(),
            parameters: json!({}),
            credential: None,
        },
        &state,
    )
    .unwrap();
    api::test_set_save(
        TestSetInput {
            id: None,
            name: "Greetings".into(),
            cases: vec![TestCaseInput {
                id: None,
                name: "Ada".into(),
                inputs: [("who".into(), "Ada".into())].into(),
                expected_output: Some("Hello Ada".into()),
                annotations: json!({}),
            }],
        },
        &state,
    )
    .unwrap();
    api::evaluator_create(
        EvaluatorInput {
            name: "Tone".into(),
            kind: "manual".into(),
            config: json!({}),
        },
        &state,
    )
    .unwrap();

    let (sender, reading) = tokio::sync::watch::channel(Reading::default());
    let mut window = Window::with_context(
        state.state.clone(),
        by_title(),
        EngineContext::default().with(reading),
    );
    window.key(&format!("prompt-row-{id}"), "Enter");
    window.until(|w| w.find("editor-playground").is_some());
    window.press("editor-playground");
    window.until(|w| w.find("play-setup").is_some());

    // 1. Playground sub-tabs use Native Glass horizontal tab styling (no underlines, no MEDIUM)
    // and preserve ArrowRight/Home/End keyboard navigation.
    assert!(window.find("play-tabs").is_some());
    assert_eq!(
        rect(&window, "play-setup-marker").size.height,
        px(2.),
        "active horizontal tab must use a 2px bottom focus bar"
    );
    assert_clean_styles_within(
        &window,
        rect(&window, "editor-playground-pane"),
        "play setup",
    );
    window.press("play-run");
    window.until(|w| w.find("play-result").is_some());
    assert_clean_styles_within(
        &window,
        rect(&window, "editor-playground-pane"),
        "play setup result",
    );

    // 2. Profiles sub-tab: chip selector + segmented offline/remote switch, zero underlines.
    window.key("play-setup", "ArrowRight");
    assert_eq!(window.focus, Some(window.id("play-profiles")));
    window.until(|w| w.find("play-provider-segmented").is_some());
    assert_clean_styles_within(
        &window,
        rect(&window, "editor-playground-pane"),
        "play profiles",
    );

    // 3. Run history sub-tab: segmented status filter + full-width list_option with 3px leading bar.
    window.key("play-profiles", "ArrowRight");
    assert_eq!(window.focus, Some(window.id("play-history")));
    window.until(|w| w.find("play-record-0").is_some());
    assert!(window.find("play-status-segmented").is_some());
    window.press("play-record-0");
    window.until(|w| w.find("play-result").is_some());
    assert_eq!(
        rect(&window, "play-record-0-marker").size.width,
        px(3.),
        "selected history row must use a 3px leading bar"
    );
    assert_eq!(
        window.nodes[&window.id("play-record-0")]
            .accessibility
            .state
            .pressed,
        Some(Checked::True)
    );
    assert_clean_styles_within(
        &window,
        rect(&window, "editor-playground-pane"),
        "play history",
    );

    // 4. Test sets sub-tab: evaluator disclosure + segmented kind/operator controls, zero underlines.
    window.press("play-sets");
    window.until(|w| w.find("sets-evaluator").is_some());
    window.press("sets-evaluator");
    window.until(|w| w.find("sets-kind-segmented").is_some());
    window.press("sets-kind-numeric");
    window.until(|w| w.find("sets-operator-segmented").is_some());
    assert_clean_styles_within(
        &window,
        rect(&window, "editor-playground-pane"),
        "play sets",
    );

    // 5. Matrix sub-tab: chip setup + full-width matrix-cell-0 with 3px leading bar + segmented review & manual decision.
    window.press("play-matrix");
    window.until(|w| w.find("matrix-set-0").is_some());
    assert_clean_styles_within(
        &window,
        rect(&window, "editor-playground-pane"),
        "play matrix setup",
    );
    for control in [
        "matrix-set-0",
        "matrix-revision-0",
        "matrix-profile-0",
        "matrix-evaluator-0",
        "matrix-run",
    ] {
        window.press(control);
    }
    window.until(|w| w.find("matrix-cell-0").is_some());
    window.key("matrix-cell-0", "Enter");
    assert_eq!(
        rect(&window, "matrix-cell-0-marker").size.width,
        px(3.),
        "picked matrix cell row must use a 3px leading bar"
    );
    assert!(window.find("review-mode-segmented").is_some());
    assert!(window.find("review-decision-0").is_some());
    assert_clean_styles_within(
        &window,
        rect(&window, "editor-playground-pane"),
        "play matrix results",
    );

    // 6. Labels sub-tab: segmented evaluated version bar, keyboard nav, zero underlines.
    window.press("play-labels");
    window.until(|w| w.find("labels-revisions").is_some() && w.find("labels-v1").is_some());
    assert_clean_styles_within(
        &window,
        rect(&window, "editor-playground-pane"),
        "play labels",
    );

    // 7. Narrow 720x600 @150% zoom reflows Playground sub-tabs & controls without horizontal clipping.
    window.core.set_viewport(size(px(720.), px(600.)));
    sender.send_replace(Reading {
        percent: 150,
        contrast: false,
    });
    window.render();
    let modal = rect(&window, "prompt-editor");
    for name in [
        "play-setup",
        "play-profiles",
        "play-history",
        "play-sets",
        "play-matrix",
        "play-labels",
        "labels-v1",
        "labels-set-baseline",
    ] {
        let item = rect(&window, name);
        assert!(
            item.origin.x >= modal.origin.x && item.right() <= modal.right(),
            "720x600 @150%: playground {name} clipped horizontally ({item:?} vs {modal:?})"
        );
    }
}
