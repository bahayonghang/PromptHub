use super::*;

fn frame(w: &Window, name: &str) -> Bounds<Points> {
    let measured = w.core.measure(w.id(name)).unwrap();
    Bounds::new(measured.page, measured.frame.size)
}

pub(super) fn check_complete_rows(w: &Window, minimum: usize) {
    let viewport = frame(w, "prompt-list");
    let mut full = Vec::new();
    let mut previous = viewport.top();
    let mut alignment = None;
    for id in w.titles("prompt-row-") {
        let part = |role| frame(w, &format!("prompt-{role}-{id}"));
        let cell = part("cell");
        if !cell.is_contained_within(&viewport) {
            continue;
        }
        let mut parts = ["reading", "count", "favorite", "copy"].map(part);
        assert!(
            complete(viewport, cell, &parts),
            "{id}: {cell:?}, {parts:?}"
        );
        assert!(cell.top() >= previous);
        previous = cell.bottom();
        let columns = parts.map(|p| (p.left(), p.right()));
        assert_eq!(*alignment.get_or_insert(columns), columns);
        let body = part("row");
        assert!(parts[0].is_contained_within(&body));
        assert!(parts[2..].iter().all(|action| !action.intersects(&body)));
        assert!(complete(
            cell,
            parts[0],
            &[part("heading"), part("summary")]
        ));
        assert!(part("usage").is_contained_within(&parts[1]));
        assert_eq!(w.text[&w.id(&format!("prompt-usage-{id}"))], "");
        assert!(parts[1].size.height >= px(20.));
        assert!(w.label(&format!("prompt-count-{id}")).contains("Uses: 0"));
        full.push(id);

        // A title-only observer would still count the last item if Copy
        // extended one point past the bottom of the visible list.
        parts[3].origin.y = viewport.bottom() - parts[3].size.height + px(1.);
        assert!(!complete(viewport, cell, &parts));
    }
    assert!(full.len() >= minimum, "{viewport:?}: {full:?}");
    eprintln!("Complete List IDs in {viewport:?}: {full:?}");
}

#[test]
fn list_keeps_status_and_summary_visible_with_large_multilingual_titles() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    security_set_master_password("synthetic fixture".into(), &state).unwrap();
    let mut prompts = Vec::new();
    for locked in [false, true] {
        prompts.push(
            prompt_create(
                PromptCreate {
                    title: "Alpha 跨语言 日本語".repeat(14),
                    description: Some(
                        if locked {
                            "secret"
                        } else {
                            "First line\nSecond line"
                        }
                        .into(),
                    ),
                    is_private: Some(locked),
                    is_favorite: Some(true),
                    is_pinned: Some(true),
                    user_prompt: "synthetic contents".into(),
                    tags: Some(vec!["alpha".into()]),
                    ..Default::default()
                },
                &state,
            )
            .unwrap(),
        );
    }
    security_lock(&state).unwrap();
    for language in prompthub_native::locale::LANGUAGES {
        let (send, reading) = tokio::sync::watch::channel(Reading::default());
        let mut w = Window::with_context(
            state.state.clone(),
            by_title(),
            desktop().with(language).with(reading),
        );
        w.core.set_viewport(size(px(800.), px(600.)));
        send.send(Reading {
            percent: 200,
            contrast: true,
        })
        .unwrap();
        w.core.set_font_scale(2.);
        w.render();
        let viewport = frame(&w, "prompt-list");
        assert!(viewport.size.height >= px(172.), "{language}: {viewport:?}");
        let initial = toolbar(&w);
        for (i, prompt) in prompts.iter().enumerate() {
            let node = |role| format!("prompt-{role}-{}", prompt.id);
            let part = |role| frame(&w, &node(role));
            let parts = ["reading", "count", "favorite", "copy"].map(part);
            let cell = part("cell");
            assert!(
                part("reading").size.height >= px(72.),
                "{language}: {parts:?}"
            );
            assert!(
                complete(cell, cell, &parts),
                "{language}: {cell:?}, {parts:?}"
            );
            assert!(part("favorite").top() >= part("reading").bottom());
            let mut title = vec![part("heading"), part("summary"), part("pinned")];
            if i == 0 {
                assert_eq!(w.text[&w.id(&node("summary"))], "First line");
            } else {
                title.push(part("locked"));
                assert_eq!(w.text[&w.id(&node("summary"))], "alpha");
                assert!(w.label(&node("reading")).contains(" · alpha"));
                assert!(w.label(&node("reading")).len() > w.text[&w.id(&node("summary"))].len());
                assert!(!w.label(&node("reading")).contains("secret"));
            }
            assert!(
                complete(cell, part("reading"), &title),
                "{language}: {title:?}"
            );
            assert!(w.label(&node("row")).contains(&prompt.title));
            assert!(w.label(&node("count")).ends_with(": 0"));
        }
        w.press("batch-toggle");
        assert_eq!(toolbar(&w), initial);
        for prompt in &prompts {
            let part = |role| frame(&w, &format!("prompt-{role}-{}", prompt.id));
            assert!(part("check").right() <= part("reading").left());
            assert!(part("check").is_contained_within(&part("row")));
        }
        let viewport = frame(&w, "prompt-list");
        assert!(
            viewport.size.height >= px(140.),
            "{language}: batch {viewport:?}"
        );
        for id in [
            "batch-count",
            "batch-page",
            "batch-clear",
            "batch-move",
            "batch-add",
            "batch-delete",
        ] {
            assert!(in_view(&w, "workbench-content", id), "{language}: {id}");
        }
    }
}

const COMMANDS: [&str; 7] = [
    "sort-updated",
    "sort-created",
    "sort-title",
    "sort-usage",
    "batch-toggle",
    "layout-list",
    "layout-grid",
];

fn toolbar(w: &Window) -> [(NodeId, Bounds<Points>); 7] {
    let area = frame(w, "workbench-content");
    let controls = COMMANDS.map(|id| (w.id(id), frame(w, id)));
    let positions = controls.map(|(_, bounds)| bounds);
    let sorting = frame(w, "library-sort");
    let options = frame(w, "library-views");
    assert!(complete(area, area, &[sorting, options]));
    assert!(
        complete(area, sorting, &positions[..4]),
        "{sorting:?}, {positions:?}"
    );
    assert!(
        complete(area, options, &positions[4..]),
        "{options:?}, {positions:?}"
    );
    controls
}

#[test]
fn toolbar_preserves_live_targets_through_sort_reversal_batch_and_view_changes() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 25);
    for language in prompthub_native::locale::LANGUAGES {
        let mut w = Window::with_context(
            state.state.clone(),
            SearchQuery {
                tags: Some(vec!["alpha".into()]),
                ..Default::default()
            },
            desktop().with(language),
        );
        w.core.set_viewport(size(px(800.), px(600.)));
        w.render();
        let initial = toolbar(&w);
        let mut first = None;
        for (command, item, prefix) in [
            ("sort-title", 0, "row"),
            ("sort-title", 24, "row"),
            ("layout-grid", 24, "card"),
            ("batch-toggle", 24, "card"),
            ("layout-list", 24, "row"),
            ("batch-toggle", 24, "row"),
        ] {
            w.press(command);
            w.until(|w| w.settled() && w.find(&format!("prompt-{prefix}-{}", ids[item])).is_some());
            assert_eq!(toolbar(&w), initial, "{language}: {command}");
            assert_eq!(w.titles(&format!("prompt-{prefix}-"))[0], ids[item]);
            if command == "sort-title" {
                let label = w.label(command);
                if let Some(previous) = &first {
                    assert_ne!(label, previous);
                }
                first = Some(label.to_owned());
            }
        }
    }
}

#[test]
fn empty_library_and_no_matches_keep_their_own_recovery_commands_in_every_locale() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    for language in prompthub_native::locale::LANGUAGES {
        for filtered in [false, true] {
            let mut w = Window::with_context(
                state.state.clone(),
                SearchQuery {
                    keyword: filtered.then(|| "absent".into()),
                    ..Default::default()
                },
                desktop().with(language),
            );
            w.core.set_viewport(size(px(800.), px(600.)));
            w.render();
            let copy = prompthub_native::locale::LibraryText::for_tag(language);
            let words = Words::for_tag(language);
            assert_eq!(
                w.text[&w.id("search-results")],
                if filtered { words.empty } else { copy.empty }
            );
            for absent in [
                "library-sort",
                "library-views",
                "search-retry",
                "prompt-list",
            ] {
                assert!(w.find(absent).is_none(), "{language}: {absent}");
            }
            let action = if filtered {
                "search-reset"
            } else {
                "prompt-new"
            };
            assert!(in_view(&w, "workbench-content", action));
        }
    }
}

#[test]
fn reading_column_shares_left_and_right_edges_at_default_width() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 25);
    let mut w = library(
        state.state.clone(),
        SearchQuery {
            limit: Some(10),
            ..by_title()
        },
    );
    assert!(!w.nodes[&w.id("page-next")].accessibility.state.disabled);
    let heading = format!("prompt-heading-{}", ids[0]);
    let summary = format!("prompt-summary-{}", ids[0]);
    let copy = format!("prompt-copy-{}", ids[0]);
    assert_eq!(frame(&w, "search-input").left(), px(253.));
    assert_eq!(frame(&w, "sort-updated").left() + px(8.), px(253.));
    assert_eq!(frame(&w, "search-results").left(), px(253.));
    assert_eq!(frame(&w, &heading).left(), px(253.));
    assert_eq!(frame(&w, &summary).left(), px(253.));
    assert_eq!(frame(&w, "search-refresh").right(), px(1180.));
    assert_eq!(frame(&w, "layout-grid").right(), px(1180.));
    assert_eq!(frame(&w, &copy).right(), px(1180.));
    assert_eq!(frame(&w, "page-next").right(), px(1180.));
    w.press("batch-toggle");
    assert!(frame(&w, &format!("prompt-check-{}", ids[0])).right() <= frame(&w, &heading).left());
    assert_eq!(frame(&w, &copy).right(), px(1180.));
}

#[test]
fn zero_usage_stays_silent_and_first_copy_keeps_row_and_card_geometry() {
    for (layout, title_part) in [("list", "heading"), ("grid", "title")] {
        let root = tempfile::tempdir().unwrap();
        let state = startup::open(root.path()).unwrap();
        let id = seed(&state, 1).pop().unwrap();
        let (mut w, writes) = counting_window(state.state.clone(), desktop());
        if layout == "grid" {
            w.press("layout-grid");
        }
        let parts = |w: &Window| {
            [title_part, "reading", "count", "favorite", "copy"]
                .map(|role| frame(w, &format!("prompt-{role}-{id}")))
        };
        let usage = format!("prompt-usage-{id}");
        let count = format!("prompt-count-{id}");
        let copy = format!("prompt-copy-{id}");
        assert_eq!(w.text[&w.id(&usage)], "", "{layout}");
        assert_eq!(w.label(&count), "Uses: 0", "{layout}");
        let before = parts(&w);
        assert!(
            before[2].size.width.0 > 0. && before[2].size.height >= px(20.),
            "{layout}: {:?}",
            before[2]
        );
        w.press(&copy);
        w.until(|w| w.text[&w.id(&usage)] == "×1");
        assert_eq!(writes.load(Ordering::SeqCst), 1, "{layout}");
        assert_eq!(w.label(&count), "Uses: 1", "{layout}");
        assert_eq!(parts(&w), before, "{layout}");
    }
}

#[test]
fn list_and_grid_omit_default_text_and_resolve_custom_types_reactively() {
    use prompthub_core::{
        commands::prompt_type::prompt_type_create, services::prompt_type::PromptTypeCreate,
    };
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let analysis = prompt_type_create(
        PromptTypeCreate {
            name: "Analysis".into(),
            base_kind: "text".into(),
        },
        &state,
    )
    .unwrap();
    let storyboard = prompt_type_create(
        PromptTypeCreate {
            name: "Storyboard".into(),
            base_kind: "image".into(),
        },
        &state,
    )
    .unwrap();
    let create = |title: &str,
                  prompt_type: Option<&str>,
                  type_definition_id: Option<String>,
                  tags: Vec<&str>| {
        prompt_create(
            PromptCreate {
                title: title.into(),
                description: None,
                prompt_type: prompt_type.map(Into::into),
                type_definition_id,
                tags: (!tags.is_empty()).then(|| tags.into_iter().map(Into::into).collect()),
                user_prompt: "synthetic body".into(),
                ..Default::default()
            },
            &state,
        )
        .unwrap()
    };
    let plain_text_no_tags = create("A1 plain text", None, None, vec![]);
    let plain_text_tags = create("A2 tagged text", None, None, vec!["alpha", "beta", "gamma"]);
    let plain_image = create("A3 plain image", Some("image"), None, vec![]);
    let plain_video = create("A4 plain video", Some("video"), None, vec![]);
    let custom_text = create(
        "A5 custom text",
        Some("text"),
        Some(analysis.id),
        vec!["alpha"],
    );
    let custom_image = create(
        "A6 custom image",
        Some("image"),
        Some(storyboard.id),
        vec![],
    );

    let check = |w: &Window, grid: bool, ready: bool| {
        let visible = |id: &str| {
            let role = if grid { "preview" } else { "summary" };
            w.text[&w.id(&format!("prompt-{role}-{id}"))].as_str()
        };
        let reading = |id: &str| w.label(&format!("prompt-reading-{id}"));

        let date = &plain_text_no_tags.updated_at[..10];
        assert_eq!(visible(&plain_text_no_tags.id), date);
        assert!(reading(&plain_text_no_tags.id).ends_with(&format!(" · Text · {date}")));

        let date = &plain_text_tags.updated_at[..10];
        if grid {
            assert_eq!(
                visible(&plain_text_tags.id),
                format!("{date} · alpha, beta, gamma")
            );
            assert!(
                reading(&plain_text_tags.id)
                    .ends_with(&format!(" · Text · {date} · alpha, beta, gamma"))
            );
        } else {
            assert_eq!(visible(&plain_text_tags.id), "alpha, beta +1");
            assert!(reading(&plain_text_tags.id).ends_with(" · Text · alpha, beta +1"));
        }

        for (prompt, label) in [(&plain_image, "Image"), (&plain_video, "Video")] {
            let expected = format!("{label} · {}", &prompt.updated_at[..10]);
            assert_eq!(visible(&prompt.id), expected);
            assert!(reading(&prompt.id).ends_with(&format!(" · {expected}")));
        }

        let date = &custom_text.updated_at[..10];
        match (ready, grid) {
            (true, true) => {
                let expected = format!("Analysis · {date} · alpha");
                assert_eq!(visible(&custom_text.id), expected);
                assert!(reading(&custom_text.id).ends_with(&format!(" · {expected}")));
            }
            (true, false) => {
                assert_eq!(visible(&custom_text.id), "Analysis · alpha");
                assert!(reading(&custom_text.id).ends_with(" · Analysis · alpha"));
            }
            (false, true) => {
                assert_eq!(visible(&custom_text.id), format!("{date} · alpha"));
                assert!(reading(&custom_text.id).ends_with(&format!(" · Text · {date} · alpha")));
            }
            (false, false) => {
                assert_eq!(visible(&custom_text.id), "alpha");
                assert!(reading(&custom_text.id).ends_with(" · Text · alpha"));
            }
        }

        let image_name = if ready { "Storyboard" } else { "Image" };
        let expected = format!("{image_name} · {}", &custom_image.updated_at[..10]);
        assert_eq!(visible(&custom_image.id), expected);
        assert!(reading(&custom_image.id).ends_with(&format!(" · {expected}")));
    };

    let (send, types) = tokio::sync::watch::channel(TypesReply::Loading);
    let mut w = Window::with_context(state.state.clone(), by_title(), desktop().with(types));
    check(&w, false, false);
    w.press("layout-grid");
    check(&w, true, false);

    send.send(TypesReply::Ready).unwrap();
    w.until(|w| w.text[&w.id(&format!("prompt-preview-{}", custom_text.id))].contains("Analysis"));
    check(&w, true, true);
    w.press("layout-list");
    check(&w, false, true);

    let (_send, failed) = tokio::sync::watch::channel(TypesReply::Failed);
    let mut w = Window::with_context(state.state.clone(), by_title(), desktop().with(failed));
    check(&w, false, false);
    w.press("layout-grid");
    check(&w, true, false);
}

#[test]
fn chinese_search_catalogs_use_localized_prompt_term() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    for (tag, term) in [("zh", "提示词"), ("zh-TW", "提示詞")] {
        let words = Words::for_tag(tag);
        for value in [words.search, words.empty, words.local, words.read_failed] {
            assert!(value.contains(term), "{tag}: {value}");
            assert!(!value.contains("Prompt"), "{tag}: {value}");
        }
        let w = Window::with_context(
            state.state.clone(),
            SearchQuery::default(),
            desktop().with(tag),
        );
        assert_eq!(w.label("search-input"), words.search);
        assert!(w.text.values().any(|t| t == words.local), "{tag}");

        let w = Window::with_context(
            state.state.clone(),
            SearchQuery {
                keyword: Some("absent".into()),
                ..Default::default()
            },
            desktop().with(tag),
        );
        assert_eq!(w.text[&w.id("search-results")], words.empty);
    }
}
