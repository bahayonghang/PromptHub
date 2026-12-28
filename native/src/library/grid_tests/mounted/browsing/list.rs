use super::*;

fn frame(w: &Window, name: &str) -> Bounds<Points> {
    let measured = w.core.measure(w.id(name)).unwrap();
    Bounds::new(measured.page, measured.frame.size)
}

fn complete(viewport: Bounds<Points>, cell: Bounds<Points>, parts: &[Bounds<Points>]) -> bool {
    cell.is_contained_within(&viewport)
        && parts.iter().enumerate().all(|(i, part)| {
            !part.is_empty()
                && part.is_contained_within(&cell)
                && !parts[..i].iter().any(|other| part.intersects(other))
        })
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
        let mut parts = ["reading", "count", "favorite", "edit", "copy"].map(part);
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
        assert!(w.label(&format!("prompt-count-{id}")).contains("Uses: 0"));
        full.push(id);

        // A title-only observer would still count the last item if Copy
        // extended one point past the bottom of the visible list.
        parts[4].origin.y = viewport.bottom() - parts[4].size.height + px(1.);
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
            let open = if i == 0 { "edit" } else { "show-info" };
            let parts = ["reading", "count", "favorite", open, "copy"].map(part);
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
                assert!(w.text[&w.id(&node("summary"))].contains("alpha"));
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
            w.until(|w| w.find(&format!("prompt-{prefix}-{}", ids[item])).is_some());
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
