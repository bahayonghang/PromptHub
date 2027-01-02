use super::*;
use nsh_core::{keymap::Modifiers, time::Clock};
use prompthub_core::{
    commands::{folder::folder_create, prompt::prompt_create},
    services::{folder::CreateFolderInput, prompt::PromptCreate},
};

fn workbench_env(focused: bool) -> nsh_core::element::Environment {
    use nsh_core::desktop::{WindowMode, WindowPlacement, WindowState};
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
            .with(commands::Workbench(workbench_env(true)))
            .with(commands::WatchAccess),
    )
}

fn frame(w: &Window, name: &str) -> Bounds<Points> {
    let measured = w.core.measure(w.id(name)).unwrap();
    Bounds::new(measured.page, measured.frame.size)
}

fn selected(w: &Window, name: &str) -> bool {
    w.nodes[&w.id(name)].accessibility.state.selected
}

#[test]
fn filter_bar_triggers_visibility_scope_chips_and_prompt_library_coexistence() {
    // 1. First-use empty library hides filter triggers alongside library-scope.
    {
        let root = tempfile::tempdir().unwrap();
        let state = startup::open(root.path()).unwrap();
        let w = workbench_window(state.state.clone(), SearchQuery::default());
        assert!(w.find("library-scope").is_none());
        assert!(w.find("library-filter-bar").is_none());
        assert!(w.find("filter-agent-trigger").is_none());
        assert!(w.find("filter-model-trigger").is_none());
    }

    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let studio = folder_create(
        CreateFolderInput {
            name: "Studio".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let add_prompt = |title: &str,
                      fav: bool,
                      folder: Option<&str>,
                      tags: &[&str],
                      agents: &[&str],
                      models: &[&str]| {
        prompt_create(
            PromptCreate {
                title: title.into(),
                user_prompt: "synthetic prompt body".into(),
                is_favorite: Some(fav),
                folder_id: folder.map(str::to_owned),
                tags: (!tags.is_empty()).then(|| tags.iter().map(|t| (*t).to_owned()).collect()),
                agents: (!agents.is_empty())
                    .then(|| agents.iter().map(|a| (*a).to_owned()).collect()),
                models: (!models.is_empty())
                    .then(|| models.iter().map(|m| (*m).to_owned()).collect()),
                ..Default::default()
            },
            &state,
        )
        .unwrap()
        .id
    };

    let p1 = add_prompt(
        "Atlas One",
        true,
        Some(&studio.id),
        &["alpha"],
        &["Claude Code", "Codex"],
        &[],
    );
    let _p2 = add_prompt(
        "Atlas Two",
        false,
        Some(&studio.id),
        &["alpha"],
        &["Codex"],
        &["GPT-5.4"],
    );
    let _p3 = add_prompt("Atlas Three", false, None, &[], &[], &["Claude Opus 4.6"]);

    // 2. Populated Active Library mounts triggers in List & Grid and hides them in Trash.
    let mut w = workbench_window(state.state.clone(), by_title());
    assert!(w.find("library-filter-bar").is_some());
    for trigger in ["filter-agent-trigger", "filter-model-trigger"] {
        let state = &w.nodes[&w.id(trigger)].accessibility.state;
        assert!(state.has_popup, "{trigger}");
        assert_eq!(state.expanded, Some(false), "{trigger}");
        assert!(!state.selected, "{trigger}");
        assert!(
            frame(&w, trigger).is_contained_within(&frame(&w, "library-scope")),
            "{trigger}"
        );
    }
    w.press("layout-grid");
    assert!(w.find("filter-agent-trigger").is_some());
    assert!(w.find("filter-model-trigger").is_some());
    w.press("layout-list");

    // Trash hides Active Library classification triggers; returning restores them.
    w.press("filter-trash");
    w.until(|w| w.settled());
    assert!(w.find("filter-agent-trigger").is_none());
    assert!(w.find("filter-model-trigger").is_none());
    w.press("nav-library");
    w.until(|w| w.settled());
    assert!(w.find("filter-agent-trigger").is_some());
    assert!(w.find("filter-model-trigger").is_some());

    // 3. Active classification filters render removable scope chips, trigger state, and sequential focus recovery.
    let mut w = workbench_window(
        state.state.clone(),
        SearchQuery {
            is_favorite: Some(true),
            folder_id: Some(studio.id.clone()),
            tags: Some(vec!["alpha".into()]),
            agents: Some(vec!["Claude Code".into(), "Codex".into()]),
            unassigned_models: Some(true),
            keyword: Some("Atlas".into()),
            ..by_title()
        },
    );
    assert_eq!(w.titles("prompt-row-"), [p1.as_str()]);
    assert!(selected(&w, "filter-agent-trigger"));
    assert!(selected(&w, "filter-model-trigger"));
    assert!(w.label("filter-agent-trigger").contains("Claude Code"));
    assert!(w.label("filter-agent-trigger").contains("Codex"));
    assert!(w.label("filter-model-trigger").contains("Unassigned"));
    assert!(!selected(&w, "nav-library"));

    let index = |w: &Window, name: &str| w.order.iter().position(|id| *id == w.id(name)).unwrap();
    let ordered = [
        "remove-favorites",
        "remove-folder",
        "remove-tag-alpha",
        "remove-agent-Claude Code",
        "remove-agent-Codex",
        "remove-unassigned-model",
        "scope-keyword",
        "filter-agent-trigger",
        "filter-model-trigger",
        "scope-total",
        "search-reset",
    ];
    for pair in ordered.windows(2) {
        assert!(index(&w, pair[0]) < index(&w, pair[1]), "{pair:?}");
    }
    assert_eq!(
        w.label("remove-agent-Claude Code"),
        "Remove Agent: Claude Code"
    );
    assert_eq!(w.label("remove-agent-Codex"), "Remove Agent: Codex");
    assert_eq!(
        w.label("remove-unassigned-model"),
        "Remove Model: Unassigned"
    );

    // Sequential focus recovery on removing chips.
    w.press("remove-favorites");
    assert_eq!(w.focus, Some(w.id("remove-folder")));
    w.press("remove-folder");
    assert_eq!(w.focus, Some(w.id("remove-tag-alpha")));
    w.press("remove-tag-alpha");
    assert_eq!(w.focus, Some(w.id("remove-agent-Claude Code")));
    w.press("remove-agent-Claude Code");
    assert_eq!(w.focus, Some(w.id("remove-agent-Codex")));
    w.press("remove-unassigned-model");
    assert_eq!(w.focus, Some(w.id("remove-agent-Codex")));
    w.until(|w| w.settled());

    // 4. Orthogonal coexistence with rail filters and Prompt library no-op vs reset.
    // Only Agent: Codex + keyword "Atlas" remain.
    assert!(!selected(&w, "nav-library"));
    // Plain rail select preserves classification + keyword.
    w.press("filter-favorites");
    w.until(|w| w.settled());
    assert!(selected(&w, "filter-favorites"));
    assert!(w.find("remove-agent-Codex").is_some());
    assert_eq!(w.label("scope-keyword"), "\"Atlas\"");
    // Plain-clicking the sole rail filter clears rail while preserving classification.
    w.press("filter-favorites");
    w.until(|w| w.settled());
    assert!(!selected(&w, "filter-favorites"));
    assert!(w.find("remove-agent-Codex").is_some());
    assert!(!selected(&w, "nav-library"));

    // Classification-only scope: clicking Prompt library clears classification, preserves keyword & sort,
    // and emits Multi-select clearing notice when items are checked.
    let clock = Clock::manual(std::time::SystemTime::now());
    let _clock = clock.enter();
    w.press("sort-updated");
    w.until(|w| w.settled());
    w.press("batch-toggle");
    w.invoke(&format!("prompt-row-{p1}"));
    assert_eq!(w.label("batch-count"), "Selected: 1 · Off page: 0");
    w.press("nav-library");
    assert_eq!(
        w.label("batch-notice"),
        "Search changed. Selection cleared."
    );
    w.until(|w| w.settled());
    assert!(selected(&w, "nav-library"));
    assert!(w.find("remove-agent-Codex").is_none());
    assert!(!selected(&w, "filter-agent-trigger"));
    assert_eq!(w.label("scope-keyword"), "\"Atlas\"");
    assert!(selected(&w, "sort-updated"));

    // With BOTH rail and Library Filter Bar filters empty, clicking Prompt library is a no-op
    // (no read, no remount, no Multi-select clearing notice).
    w.invoke(&format!("prompt-row-{p1}"));
    assert_eq!(w.label("batch-count"), "Selected: 1 · Off page: 0");
    let list_id = w.id("prompt-list");
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    w.press("nav-library");
    assert!(!w.nodes[&w.id("search-refresh")].accessibility.state.busy);
    assert_eq!(w.id("prompt-list"), list_id);
    assert_eq!(w.label("batch-count"), "Selected: 1 · Off page: 0");
    assert!(w.find("batch-notice").is_none());
    drop(held);
}

fn send_popover_key(w: &mut Window, name: &str, key: &'static str, modifiers: Modifiers) {
    use nsh_core::keymap::{Key, Keystroke};
    let id = w.id(name);
    let parsed = match key {
        "ArrowUp" => Some(Key::Up),
        "ArrowDown" => Some(Key::Down),
        "Home" => Some(Key::Home),
        "End" => Some(Key::End),
        "Tab" => Some(Key::Tab),
        "Enter" => Some(Key::Enter),
        " " => Some(Key::Char(' ')),
        "Escape" => Some(Key::Escape),
        _ => None,
    };
    let captured = parsed
        .map(|k| Keystroke { key: k, modifiers })
        .is_some_and(|s| w.nodes[&id].key_capture.captures_key(Some(&s)));
    let mut event = KeyEvent::default();
    event.key = key.into();
    event.modifiers = modifiers;
    event.default_prevented = captured;
    w.core
        .component_event(id, EventKind::KeyDown, &EventPayload::Key(event));
    w.render();
}

fn set_composition(w: &mut Window, name: &str, preedit: &str) {
    use nsh_core::PayloadValue;
    let id = w.id(name);
    let event = EventPayload::Map(vec![
        ("composing", PayloadValue::Bool(!preedit.is_empty())),
        ("text", PayloadValue::Str(preedit.into())),
    ]);
    assert!(
        w.core
            .component_event(id, EventKind::CompositionChange, &event)
    );
    w.render();
}

fn open_popover(w: &mut Window, trigger: &str) {
    w.press(trigger);
    w.until(|w| w.find("filter-popover").is_some());
}

fn option_ids(w: &Window) -> Vec<&str> {
    w.order
        .iter()
        .filter_map(|id| {
            let props = w.nodes.get(id)?;
            if props.accessibility.role == AccessibilityRole::Option {
                props
                    .test_id
                    .as_deref()
                    .filter(|name| name.starts_with("filter-option-"))
            } else {
                None
            }
        })
        .collect()
}

#[test]
fn popover_lists_live_counts_excludes_zero_presets_filters_with_ime_and_combines_or_and() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let studio = folder_create(
        CreateFolderInput {
            name: "Studio".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let add_prompt = |title: &str,
                      fav: bool,
                      folder: Option<&str>,
                      tags: &[&str],
                      agents: &[&str],
                      models: &[&str]| {
        prompt_create(
            PromptCreate {
                title: title.into(),
                user_prompt: "synthetic prompt body".into(),
                is_favorite: Some(fav),
                folder_id: folder.map(str::to_owned),
                tags: (!tags.is_empty()).then(|| tags.iter().map(|t| (*t).to_owned()).collect()),
                agents: (!agents.is_empty())
                    .then(|| agents.iter().map(|a| (*a).to_owned()).collect()),
                models: (!models.is_empty())
                    .then(|| models.iter().map(|m| (*m).to_owned()).collect()),
                ..Default::default()
            },
            &state,
        )
        .unwrap()
        .id
    };

    // Counts:
    // Agents: Claude Code=3, alpha-custom=2, Codex=2, Cursor=2, unassigned=1.
    // Models: GPT-5.4=3, Claude Opus 4.6=1, unassigned=2.
    let p1 = add_prompt(
        "Item 1",
        true,
        Some(&studio.id),
        &["alpha"],
        &["Claude Code", "Codex"],
        &["GPT-5.4"],
    );
    let p2 = add_prompt(
        "Item 2",
        false,
        Some(&studio.id),
        &["alpha"],
        &["Claude Code", "alpha-custom"],
        &["GPT-5.4"],
    );
    let p3 = add_prompt(
        "Item 3",
        true,
        None,
        &["beta"],
        &["Claude Code", "Cursor"],
        &[],
    );
    let p4 = add_prompt(
        "Item 4",
        false,
        None,
        &[],
        &["Codex", "Cursor"],
        &["GPT-5.4"],
    );
    let p5 = add_prompt(
        "Item 5",
        false,
        None,
        &[],
        &["alpha-custom"],
        &["Claude Opus 4.6"],
    );
    let p6 = add_prompt("Item 6", false, None, &[], &[], &[]);

    let mut w = workbench_window(
        state.state.clone(),
        SearchQuery {
            limit: Some(2),
            ..by_title()
        },
    );

    // Move to page 2 so we verify classification toggling resets pagination to page 1.
    w.press("page-next");
    w.until(|w| w.settled() && w.find("page-previous").is_some());

    open_popover(&mut w, "filter-agent-trigger");
    assert_eq!(
        w.nodes[&w.id("filter-agent-trigger")]
            .accessibility
            .state
            .expanded,
        Some(true)
    );
    assert_eq!(w.focus, Some(w.id("filter-popover-search")));

    // Opaque popover surface + opaque search well + clamped inside viewport + zero FontWeight::MEDIUM.
    let viewport = Bounds::new(point(px(0.), px(0.)), size(px(1200.), px(800.)));
    let popover_frame = frame(&w, "filter-popover");
    assert!(
        popover_frame.is_contained_within(&viewport),
        "{popover_frame:?}"
    );
    let popover_fill = w.fills[&w.id("filter-popover")];
    assert_eq!(popover_fill & 0xFF, 0xFF, "popover must stay opaque");
    let search_fill = w.fills[&w.id("filter-popover-search")];
    assert_eq!(
        search_fill & 0xFF,
        0xFF,
        "popover search well must stay opaque"
    );
    for (id, style) in &w.text_styles {
        if let Some(m) = w.core.measure(*id)
            && Bounds::new(m.page, m.frame.size).is_contained_within(&popover_frame)
        {
            assert!(
                matches!(style.font_weight, 400 | 600),
                "Windows GPUI two-weight rule requires 400/600 only, got {}",
                style.font_weight
            );
        }
    }

    // Live counts sorted by count desc, then name asc; zero-count built-in presets never appear.
    assert_eq!(
        option_ids(&w),
        vec![
            "filter-option-unassigned",
            "filter-option-value-Claude Code",
            "filter-option-value-alpha-custom",
            "filter-option-value-Codex",
            "filter-option-value-Cursor",
        ]
    );
    assert_eq!(w.label("filter-option-unassigned"), "Unassigned · 1");
    assert_eq!(
        w.label("filter-option-value-Claude Code"),
        "Claude Code · 3"
    );
    assert_eq!(
        w.label("filter-option-value-alpha-custom"),
        "alpha-custom · 2"
    );
    assert_eq!(w.label("filter-option-value-Codex"), "Codex · 2");
    assert_eq!(w.label("filter-option-value-Cursor"), "Cursor · 2");
    for unused_preset in [
        "Windsurf",
        "Antigravity",
        "GitHub Copilot",
        "OpenCode",
        "General",
    ] {
        assert!(
            w.find(&format!("filter-option-value-{unused_preset}"))
                .is_none(),
            "zero-count preset leaked: {unused_preset}"
        );
    }

    // Instant search filters options case-insensitively and reports empty matches.
    w.type_text("filter-popover-search", "co", 1);
    assert_eq!(
        option_ids(&w),
        vec![
            "filter-option-value-Claude Code",
            "filter-option-value-Codex",
        ]
    );
    w.type_text("filter-popover-search", "no-such-agent", 2);
    assert!(option_ids(&w).is_empty());
    assert_eq!(w.text[&w.id("filter-popover-empty")], "No matching values");

    // IME composition guards: preedit holds filtering and blocks Escape dismissal.
    w.type_text("filter-popover-search", "", 3);
    assert_eq!(option_ids(&w).len(), 5);
    set_composition(&mut w, "filter-popover-search", "中");
    w.type_text("filter-popover-search", "中", 4);
    assert_eq!(option_ids(&w).len(), 5, "preedit must not filter options");
    assert!(
        w.binding("escape", false).is_none(),
        "Escape binding must unbind during IME composition"
    );
    send_popover_key(
        &mut w,
        "filter-popover-search",
        "Escape",
        Modifiers::default(),
    );
    assert!(w.find("filter-popover").is_some());
    w.type_text("filter-popover-search", "codex", 5);
    set_composition(&mut w, "filter-popover-search", "");
    assert_eq!(option_ids(&w), vec!["filter-option-value-Codex"]);
    w.type_text("filter-popover-search", "", 6);

    // Within-dimension OR: selecting Codex and alpha-custom matches p1, p2, p4, p5 and resets to page 1.
    w.press("filter-option-value-Codex");
    w.press("filter-option-value-alpha-custom");
    assert!(
        w.find("filter-popover").is_some(),
        "multi-select toggle keeps popover open"
    );
    w.until(|w| w.settled() && w.find("scope-total").is_some());
    assert_eq!(w.text[&w.id("scope-total")], "· 4");
    assert_eq!(w.titles("prompt-row-"), [p1.as_str(), p2.as_str()]);
    assert!(
        w.nodes[&w.id("page-previous")].accessibility.state.disabled,
        "filtering resets pagination to page 1"
    );

    // Mutual exclusion: selecting Unassigned clears specific values on the same dimension.
    w.press("filter-option-unassigned");
    w.until(|w| w.settled() && w.find("scope-total").is_some());
    assert_eq!(w.text[&w.id("scope-total")], "· 1");
    assert_eq!(w.titles("prompt-row-"), [p6.as_str()]);
    assert!(w.find("remove-unassigned-agent").is_some());
    assert!(w.find("remove-agent-Codex").is_none());
    assert!(w.find("remove-agent-alpha-custom").is_none());
    assert_eq!(
        w.nodes[&w.id("filter-option-value-Codex")]
            .accessibility
            .state
            .checked,
        Some(Checked::False)
    );
    assert_eq!(
        w.nodes[&w.id("filter-option-unassigned")]
            .accessibility
            .state
            .checked,
        Some(Checked::True)
    );

    // Selecting a specific value clears Unassigned on the same dimension.
    w.press("filter-option-value-Claude Code");
    w.until(|w| w.settled() && w.find("scope-total").is_some());
    assert_eq!(w.text[&w.id("scope-total")], "· 3");
    assert!(w.find("remove-unassigned-agent").is_none());
    assert!(w.find("remove-agent-Claude Code").is_some());
    assert_eq!(
        w.nodes[&w.id("filter-option-unassigned")]
            .accessibility
            .state
            .checked,
        Some(Checked::False)
    );

    // Dismiss Agent popover, open Model popover, and verify cross-dimension AND + independent Unassigned.
    w.command("escape");
    assert!(w.find("filter-popover").is_none());
    open_popover(&mut w, "filter-model-trigger");
    assert_eq!(
        option_ids(&w),
        vec![
            "filter-option-unassigned",
            "filter-option-value-GPT-5.4",
            "filter-option-value-Claude Opus 4.6",
        ]
    );
    assert!(w.find("filter-option-value-DeepSeek R1").is_none());
    assert_eq!(w.label("filter-option-unassigned"), "Unassigned · 2");
    // Agent=Claude Code AND Model=Unassigned -> only p3.
    w.press("filter-option-unassigned");
    w.until(|w| w.settled() && w.find("scope-total").is_some());
    assert_eq!(w.text[&w.id("scope-total")], "· 1");
    assert_eq!(w.titles("prompt-row-"), [p3.as_str()]);
    // Switch Model to GPT-5.4 -> Agent=Claude Code AND Model=GPT-5.4 -> p1, p2.
    w.press("filter-option-value-GPT-5.4");
    w.until(|w| w.settled() && w.find("scope-total").is_some());
    assert_eq!(w.text[&w.id("scope-total")], "· 2");
    assert_eq!(w.titles("prompt-row-"), [p1.as_str(), p2.as_str()]);
    w.command("escape");

    // Combine with rail Favorites + folder + tag -> AND intersection narrows to p1 only.
    w.press("filter-favorites");
    w.ctrl_press(&format!("filter-folder-{}", studio.id));
    w.ctrl_press("filter-tag-alpha");
    w.until(|w| w.settled() && w.find("scope-total").is_some());
    assert_eq!(w.text[&w.id("scope-total")], "· 1");
    assert_eq!(w.titles("prompt-row-"), [p1.as_str()]);
    let _ = (p4, p5);
}

#[test]
fn popover_keyboard_navigation_dismissals_and_deterministic_focus_restoration() {
    use nsh_core::{ContextMenuEvent, PointerType, PressEvent};

    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    for (title, agents, models) in [
        ("One", vec!["Claude Code"], vec!["GPT-5.4"]),
        ("Two", vec!["Codex"], vec!["Claude Opus 4.6"]),
    ] {
        prompt_create(
            PromptCreate {
                title: title.into(),
                user_prompt: "fixture".into(),
                agents: Some(agents.into_iter().map(str::to_owned).collect()),
                models: Some(models.into_iter().map(str::to_owned).collect()),
                ..Default::default()
            },
            &state,
        )
        .unwrap();
    }
    let mut w = workbench_window(state.state.clone(), by_title());

    // Enter opens Agent popover and focuses search input.
    send_popover_key(
        &mut w,
        "filter-agent-trigger",
        "Enter",
        Modifiers::default(),
    );
    w.until(|w| w.find("filter-popover").is_some());
    assert_eq!(w.focus, Some(w.id("filter-popover-search")));

    // ArrowDown / ArrowUp / Home / End / Tab / Shift+Tab navigation across search and options.
    send_popover_key(
        &mut w,
        "filter-popover-search",
        "ArrowDown",
        Modifiers::default(),
    );
    assert_eq!(w.focus, Some(w.id("filter-option-unassigned")));
    send_popover_key(
        &mut w,
        "filter-option-unassigned",
        "ArrowDown",
        Modifiers::default(),
    );
    assert_eq!(w.focus, Some(w.id("filter-option-value-Claude Code")));
    send_popover_key(
        &mut w,
        "filter-option-value-Claude Code",
        "End",
        Modifiers::default(),
    );
    assert_eq!(w.focus, Some(w.id("filter-option-value-Codex")));
    send_popover_key(
        &mut w,
        "filter-option-value-Codex",
        "Home",
        Modifiers::default(),
    );
    assert_eq!(w.focus, Some(w.id("filter-option-unassigned")));
    send_popover_key(
        &mut w,
        "filter-option-unassigned",
        "ArrowUp",
        Modifiers::default(),
    );
    assert_eq!(w.focus, Some(w.id("filter-option-value-Codex")));

    // Space toggles focused option without remounting or losing focus.
    let codex_node = w.id("filter-option-value-Codex");
    send_popover_key(
        &mut w,
        "filter-option-value-Codex",
        " ",
        Modifiers::default(),
    );
    w.until(|w| w.settled());
    assert_eq!(w.id("filter-option-value-Codex"), codex_node);
    assert_eq!(w.focus, Some(codex_node));
    assert_eq!(
        w.nodes[&codex_node].accessibility.state.checked,
        Some(Checked::True)
    );

    // Tab wraps from last option back to search, Shift+Tab goes back to last option.
    send_popover_key(
        &mut w,
        "filter-option-value-Codex",
        "Tab",
        Modifiers::default(),
    );
    assert_eq!(w.focus, Some(w.id("filter-popover-search")));
    send_popover_key(
        &mut w,
        "filter-popover-search",
        "Tab",
        Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    assert_eq!(w.focus, Some(w.id("filter-option-value-Codex")));
    send_popover_key(
        &mut w,
        "filter-option-value-Codex",
        "Tab",
        Modifiers {
            shift: true,
            ..Default::default()
        },
    );
    assert_eq!(w.focus, Some(w.id("filter-option-value-Claude Code")));

    // Escape from option row dismisses and restores focus to filter-agent-trigger.
    send_popover_key(
        &mut w,
        "filter-option-value-Claude Code",
        "Escape",
        Modifiers::default(),
    );
    assert!(w.find("filter-popover").is_none());
    assert_eq!(w.focus, Some(w.id("filter-agent-trigger")));

    // Space opens Model popover; Escape from search restores focus to filter-model-trigger.
    send_popover_key(&mut w, "filter-model-trigger", " ", Modifiers::default());
    w.until(|w| w.find("filter-popover").is_some());
    assert_eq!(w.focus, Some(w.id("filter-popover-search")));
    send_popover_key(
        &mut w,
        "filter-popover-search",
        "Escape",
        Modifiers::default(),
    );
    assert!(w.find("filter-popover").is_none());
    assert_eq!(w.focus, Some(w.id("filter-model-trigger")));

    // Outside press dismissal restores focus to invoking trigger.
    open_popover(&mut w, "filter-agent-trigger");
    let backdrop = w.id("filter-popover-backdrop");
    w.core.component_event(
        backdrop,
        EventKind::PressDown,
        &EventPayload::Press(PressEvent::default()),
    );
    w.render();
    assert!(w.find("filter-popover").is_none());
    assert_eq!(w.focus, Some(w.id("filter-agent-trigger")));

    // Competing right-click on backdrop dismisses and restores focus.
    open_popover(&mut w, "filter-model-trigger");
    let backdrop = w.id("filter-popover-backdrop");
    w.core.component_event(
        backdrop,
        EventKind::ContextMenu,
        &EventPayload::ContextMenu(ContextMenuEvent::new(
            point(px(20.), px(20.)),
            point(px(20.), px(20.)),
            Modifiers::default(),
            Some(PointerType::Mouse),
        )),
    );
    w.render();
    assert!(w.find("filter-popover").is_none());
    assert_eq!(w.focus, Some(w.id("filter-model-trigger")));

    // Viewport resize dismissal restores focus to invoking trigger.
    open_popover(&mut w, "filter-agent-trigger");
    w.core.set_viewport(size(px(1024.), px(720.)));
    w.render();
    assert!(w.find("filter-popover").is_none());
    assert_eq!(w.focus, Some(w.id("filter-agent-trigger")));
    w.core.set_viewport(size(px(1200.), px(800.)));
    w.render();

    // Window deactivation dismissal closes popover cleanly.
    open_popover(&mut w, "filter-model-trigger");
    w.core.set_environment(workbench_env(false));
    w.render();
    assert!(w.find("filter-popover").is_none());
    w.core.set_environment(workbench_env(true));
    w.render();
}

#[test]
fn orthogonal_rail_return_point_pending_retention_and_revocation_safety() {
    use prompthub_core::commands::security::{
        security_lock, security_set_master_password, security_unlock,
    };

    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let key = "FilterBar-Auth-99";
    security_set_master_password(key.into(), &state).unwrap();
    security_unlock(key.into(), &state).unwrap();

    let studio = folder_create(
        CreateFolderInput {
            name: "Studio".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let p1 = prompt_create(
        PromptCreate {
            title: "Alpha Codex".into(),
            user_prompt: "fixture".into(),
            is_favorite: Some(true),
            folder_id: Some(studio.id.clone()),
            tags: Some(vec!["rust".into()]),
            agents: Some(vec!["Codex".into()]),
            models: Some(vec!["GPT-5.4".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;
    let p2 = prompt_create(
        PromptCreate {
            title: "Beta Private".into(),
            user_prompt: "secret".into(),
            is_private: Some(true),
            agents: Some(vec!["Claude Code".into()]),
            models: Some(vec!["GPT-5.4".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;

    let mut w = workbench_window(state.state.clone(), by_title());

    // Select Agent=Codex & Model=GPT-5.4 via popovers.
    open_popover(&mut w, "filter-agent-trigger");
    w.press("filter-option-value-Codex");
    w.until(|w| w.settled());
    w.command("escape");
    open_popover(&mut w, "filter-model-trigger");
    w.press("filter-option-value-GPT-5.4");
    w.until(|w| w.settled());
    w.command("escape");
    assert_eq!(w.titles("prompt-row-"), [p1.as_str()]);

    // Return-point restoration from Dashboard, Settings, and Commands preserves classification filters.
    for (nav, back_action) in [
        ("nav-dashboard", "nav-back"),
        ("nav-settings", "nav-back"),
        ("nav-commands", "escape"),
    ] {
        w.press(nav);
        assert!(w.find("library-filter-bar").is_none(), "{nav}");
        if back_action == "escape" {
            w.command("escape");
        } else {
            w.press(back_action);
        }
        w.until(|w| w.settled() && w.find("remove-agent-Codex").is_some());
        assert!(w.find("remove-model-GPT-5.4").is_some(), "{nav}");
        assert_eq!(w.titles("prompt-row-"), [p1.as_str()], "{nav}");
        assert!(!selected(&w, "nav-library"), "{nav}");
    }

    // Orthogonal rail coexistence: plain folder select & Ctrl+tag combine preserve both classification chips.
    w.press(&format!("filter-folder-{}", studio.id));
    w.until(|w| w.settled());
    assert!(w.find("remove-folder").is_some());
    assert!(w.find("remove-agent-Codex").is_some());
    assert!(w.find("remove-model-GPT-5.4").is_some());
    w.ctrl_press("filter-tag-rust");
    w.until(|w| w.settled());
    assert!(w.find("remove-tag-rust").is_some());
    assert!(w.find("remove-agent-Codex").is_some());
    assert!(w.find("remove-model-GPT-5.4").is_some());

    // Mixed scope: clicking Prompt library clears BOTH rail & classification and notifies Multi-select.
    w.press("batch-toggle");
    w.invoke(&format!("prompt-row-{p1}"));
    w.press("nav-library");
    assert_eq!(
        w.label("batch-notice"),
        "Search changed. Selection cleared."
    );
    w.until(|w| w.settled());
    assert!(selected(&w, "nav-library"));
    assert!(w.find("remove-folder").is_none());
    assert!(w.find("remove-tag-rust").is_none());
    assert!(w.find("remove-agent-Codex").is_none());
    assert!(w.find("remove-model-GPT-5.4").is_none());
    w.press("batch-toggle");

    // Still-refresh pending retention & superseded read safety on classification toggle.
    let pool = state.pool.lock().unwrap().clone().unwrap();
    open_popover(&mut w, "filter-agent-trigger");
    let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    w.press("filter-option-value-Codex");
    assert!(w.find("scope-total").is_none());
    assert!(w.find("prompt-list").is_some());
    assert_eq!(
        w.titles("prompt-row-"),
        [p1.as_str(), p2.as_str()],
        "retained rows stay mounted during pending classification read"
    );
    // Supersede Codex with Claude Code before releasing SQLite.
    w.press("filter-option-value-Codex");
    w.press("filter-option-value-Claude Code");
    drop(held);
    w.until(|w| w.settled() && w.find("scope-total").is_some());
    assert_eq!(w.titles("prompt-row-"), [p2.as_str()]);
    assert!(w.find("remove-agent-Claude Code").is_some());
    assert!(w.find("remove-agent-Codex").is_none());

    // Authorization revocation (lock + immediate unlock) while a classification read is paused
    // inside SQLite dismisses the open popover and prevents the stale pre-lock read from publishing.
    assert!(w.find("filter-popover").is_some());
    {
        use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
        let mut held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
        let db = held.pop().unwrap();
        let (entered, started) = mpsc::channel();
        let (release, gate) = mpsc::channel();
        let mut gate = Some(std::sync::Mutex::new(gate));
        db.authorizer(Some(move |ctx: AuthContext<'_>| {
            if matches!(
                ctx.action,
                AuthAction::Read {
                    table_name: "prompts",
                    column_name: "description"
                }
            ) && let Some(g) = gate.take()
            {
                let _ = entered.send(());
                let _ = g.into_inner().unwrap().recv_timeout(Duration::from_secs(5));
            }
            Authorization::Allow
        }));
        drop(db);
        w.press("filter-option-value-Codex");
        started.recv_timeout(Duration::from_secs(5)).unwrap();
        // Release other connections so lock + immediate unlock run while the pre-lock read is paused.
        drop(held);
        assert!(w.find("scope-total").is_none());
        security_lock(&state).unwrap();
        security_unlock(key.into(), &state).unwrap();
        release.send(()).unwrap();
        w.until(|w| {
            w.find("filter-popover").is_none() && w.settled() && w.find("scope-total").is_some()
        });
        let db = pool.get().unwrap();
        db.authorizer(None::<fn(AuthContext<'_>) -> Authorization>);
    }
    assert!(w.find("filter-popover").is_none());
    assert_eq!(w.titles("prompt-row-"), [p1.as_str(), p2.as_str()]);
}

#[test]
fn filter_bar_and_scope_chips_localize_and_fit_across_all_seven_locales() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let long_agent = "Enterprise Multi-Region Autonomous Agent Platform";
    prompt_create(
        PromptCreate {
            title: "Localized Classification Prompt".into(),
            user_prompt: "fixture".into(),
            agents: Some(vec![long_agent.into()]),
            models: None,
            ..Default::default()
        },
        &state,
    )
    .unwrap();

    for tag in prompthub_native::locale::LANGUAGES {
        let words = Words::for_tag(tag);
        let (send, reading) = tokio::sync::watch::channel(Reading::default());
        let mut w = workbench_window_with(
            state.state.clone(),
            SearchQuery {
                agents: Some(vec![long_agent.into()]),
                unassigned_models: Some(true),
                ..by_title()
            },
            EngineContext::default().with(tag).with(reading),
        );

        let expected_agent_chip = words
            .remove
            .replace("{{label}}", &format!("{}: {long_agent}", words.agent));
        let expected_model_chip = words.remove.replace(
            "{{label}}",
            &format!("{}: {}", words.model, words.unassigned),
        );
        assert_eq!(
            w.label(&format!("remove-agent-{long_agent}")),
            expected_agent_chip,
            "{tag}"
        );
        assert_eq!(
            w.label("remove-unassigned-model"),
            expected_model_chip,
            "{tag}"
        );
        assert_eq!(
            frame(&w, "library-scope").size.height,
            px(36.),
            "{tag} @ 100%"
        );

        // Verify narrow 720x600 @ 200% keeps fixed 40px scope height, pinned controls, and clamped popover.
        w.core.set_viewport(size(px(720.), px(600.)));
        send.send(Reading {
            percent: 200,
            contrast: false,
        })
        .unwrap();
        w.core.set_font_scale(2.);
        w.render();
        let scope = frame(&w, "library-scope");
        assert_eq!(scope.size.height, px(40.), "{tag} @ 200%");
        let scroller = frame(&w, "library-scope-scroll");
        let total = frame(&w, "scope-total");
        let reset = frame(&w, "search-reset");
        assert!(scroller.size.width > px(0.), "{tag}: {scroller:?}");
        assert!(total.is_contained_within(&scope), "{tag}");
        assert!(reset.is_contained_within(&scope), "{tag}");
        assert!(!total.intersects(&scroller), "{tag}");
        assert!(!reset.intersects(&scroller), "{tag}");

        open_popover(&mut w, "filter-agent-trigger");
        assert_eq!(w.label("filter-popover"), words.filter_by_agent, "{tag}");
        assert_eq!(
            w.label("filter-popover-search"),
            words.search_agents,
            "{tag}"
        );
        assert!(
            w.label("filter-option-unassigned")
                .starts_with(words.unassigned),
            "{tag}"
        );
        let popover = frame(&w, "filter-popover");
        let viewport = Bounds::new(point(px(0.), px(0.)), size(px(720.), px(600.)));
        assert!(popover.is_contained_within(&viewport), "{tag}: {popover:?}");
        w.command("escape");
    }
}
