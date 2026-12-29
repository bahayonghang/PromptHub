use super::*;

#[test]
fn grid_reflows_by_measured_pane_without_shrinking_the_reading_area() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 25);
    let mut w = library(state.state.clone(), by_title());
    w.press("layout-grid");
    // The default rail and divider consume 233 units. Cross each
    // boundary in both directions, including a true one-column Grid.
    for (width, columns) in [
        (800., 2),
        (776., 1),
        (777., 2),
        (1048., 2),
        (1049., 3),
        (1200., 3),
        (1320., 3),
        (1321., 4),
        (1900., 4),
        (1320., 3),
        (1048., 2),
        (776., 1),
    ] {
        w.core.set_viewport(size(px(width), px(800.)));
        w.render();
        let panel = w.id("prompt-grid");
        let measure = |i: usize| {
            w.core
                .measure(w.id(&format!("prompt-card-{}", ids[i])))
                .unwrap()
        };
        let top = measure(0).page.y;
        let first_band = (0..5).take_while(|i| measure(*i).page.y == top).count();
        assert_eq!(
            first_band,
            columns,
            "client {width} pane {:?}",
            w.core.measure(panel)
        );
        assert_eq!(w.nodes[&panel].accessibility.role, AccessibilityRole::Grid);
        let viewport = w.core.measure(panel).unwrap();
        let mut visible = w
            .order
            .iter()
            .filter_map(|node| {
                let id = w
                    .nodes
                    .get(node)?
                    .test_id
                    .as_deref()?
                    .strip_prefix("prompt-cell-")?;
                // NSH can retain unmeasured or recycled nodes in overscan.
                let m = w.core.measure(*node)?;
                let size = m.frame.size;
                (size.width.0 > 0.
                    && size.height.0 > 0.
                    && m.page.x >= viewport.page.x
                    && m.page.y >= viewport.page.y
                    && m.page.x + size.width <= viewport.page.x + viewport.frame.size.width
                    && m.page.y + size.height <= viewport.page.y + viewport.frame.size.height)
                    .then_some((m.page.y.0 as i32, m.page.x.0 as i32, id))
            })
            .collect::<Vec<_>>();
        visible.sort_unstable();
        let (_, content, frame, _) = w.core.scroll_listener(panel).unwrap();
        assert_eq!(
            content.height,
            px(ids.len().div_ceil(columns) as f32 * 188.)
        );
        let bands = visible.chunk_by(|a, b| a.0 == b.0).collect::<Vec<_>>();
        assert_eq!(bands.len(), ((frame.height.0 + 8.) / 188.).floor() as usize);
        for (i, band) in bands.iter().enumerate() {
            assert_eq!(
                band.iter().map(|entry| entry.2).collect::<Vec<_>>(),
                ids[i * columns..(i + 1) * columns]
            );
        }
    }
}

#[test]
fn compare_visible_previews_and_complete_footers_in_seven_languages() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let description =
        "改写标题 · Introduce the headline\n比较两种角度 · Compare contrasting angles. ".repeat(6);
    let prompt = prompt_create(
        PromptCreate {
            title: "A · 分镜 Storyboard ".repeat(10),
            description: Some(description),
            user_prompt: "not in the search projection".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let mut ids = vec![prompt.id];
    ids.extend(seed(&state, 8));
    for language in prompthub_native::locale::LANGUAGES {
        let (sender, updates) = tokio::sync::watch::channel(Reading::default());
        let mut w = Window::with_context(
            state.state.clone(),
            by_title(),
            desktop().with(language).with(updates),
        );
        w.press("layout-grid");
        for (width, percent, columns) in [(1200., 100, 3), (800., 100, 2), (800., 200, 1)] {
            w.core.set_viewport(size(px(width), px(600.)));
            sender
                .send(Reading {
                    percent,
                    contrast: percent == 200,
                })
                .unwrap();
            // The desktop adapter consumes the ambient font-scale request.
            // This Core mount has no platform adapter to relay it.
            w.core.set_font_scale(percent as f32 / 100.);
            w.render();
            let measurement = |part: &str, id: &str| {
                w.core
                    .measure(w.id(&format!("prompt-{part}-{id}")))
                    .unwrap()
            };
            let first = &ids[0];
            let title = measurement("title", first);
            let preview = measurement("preview", first);
            let scale = percent as f32 / 100.;
            assert!(
                title.frame.size.height.0 >= 24. * scale
                    && title.frame.size.height.0 <= 48. * scale,
                "{language} {width} {percent} {title:?}"
            );
            assert!(
                preview.frame.size.height.0 >= 20. * scale
                    && preview.frame.size.height.0 <= 60. * scale,
                "{language} {width} {percent} {preview:?}"
            );
            let viewport = w.core.measure(w.id("prompt-grid")).unwrap();
            if percent == 100 || viewport.frame.size.height.0 >= 300. {
                assert_eq!(title.frame.size.height, px(48. * scale));
                assert_eq!(preview.frame.size.height, px(60. * scale));
            }
            assert!(preview.page.y >= title.page.y + title.frame.size.height);
            assert!(
                w.label(&format!("prompt-reading-{first}"))
                    .contains("Compare contrasting angles")
            );
            assert!(
                !w.text
                    .values()
                    .any(|s| s.contains("not in the search projection"))
            );
            let top = measurement("cell", first).page.y;
            let footer = measurement("copy", first).page.y;
            for id in &ids[..columns] {
                let cell = format!("prompt-cell-{id}");
                assert!(
                    in_view(&w, "prompt-grid", &cell),
                    "{language} {width} {percent} {:?} in {:?}",
                    measurement("cell", id),
                    w.core.measure(w.id("prompt-grid"))
                );
                assert_eq!(measurement("cell", id).page.y, top);
                let reading = measurement("reading", id);
                let count = measurement("count", id);
                assert!(in_view(&w, &cell, &format!("prompt-reading-{id}")));
                assert!(in_view(&w, &cell, &format!("prompt-count-{id}")));
                assert!(reading.page.y + reading.frame.size.height <= count.page.y);
                let mut right = count.page.x + count.frame.size.width;
                for key in ["favorite", "copy"] {
                    let action = measurement(key, id);
                    assert!(in_view(&w, &cell, &format!("prompt-{key}-{id}")));
                    assert_eq!(action.page.y, footer);
                    assert!(
                        right <= action.page.x
                            && reading.page.y + reading.frame.size.height <= action.page.y
                    );
                    right = action.page.x + action.frame.size.width;
                }
            }
            assert!(measurement("cell", &ids[columns]).page.y > top);
        }
    }
}

#[test]
fn zoom_preserves_the_visible_page_two_anchor_and_recycled_keyboard_targets() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 85);
    let page = &ids[43..];
    let (sender, updates) = tokio::sync::watch::channel(Reading::default());
    let mut w = Window::with_context(
        state.state.clone(),
        SearchQuery {
            limit: Some(43),
            offset: Some(43),
            ..by_title()
        },
        desktop().with(updates),
    );
    w.press("layout-grid");
    let card = |i: usize| format!("prompt-card-{}", page[i]);
    w.key(&card(0), "Home");
    let (_, content, _, _) = w.core.scroll_listener(w.id("prompt-grid")).unwrap();
    w.scroll_to("prompt-grid", 5.25 * content.height.0 / 14.);
    for (percent, bands) in [(200, 42), (100, 14)] {
        sender
            .send(Reading {
                percent,
                contrast: false,
            })
            .unwrap();
        w.core.set_font_scale(percent as f32 / 100.);
        w.render();
        let grid = w.id("prompt-grid");
        let (_, content, _, _) = w.core.scroll_listener(grid).unwrap();
        let band = content.height.0 / bands as f32;
        let first = w
            .core
            .measure(w.id(&format!("prompt-cell-{}", page[15])))
            .unwrap();
        let y = first.page.y.0 - w.core.measure(grid).unwrap().page.y.0;
        assert!((y + band / 4. - 8.).abs() < 1., "{percent}: {y}, {band}");
    }
    w.key(&card(18), "ArrowRight");
    w.key(&card(19), "ArrowDown");
    assert_eq!(w.focus, Some(w.id(&card(22))));
    w.key(&card(22), "End");
    assert_eq!(w.focus, Some(w.id(&card(41))));
    w.key(&card(41), "PageUp");
    let prior = w.focus.unwrap();
    let name = w.nodes[&prior].test_id.clone().unwrap();
    assert_ne!(name.as_ref(), card(41));
    w.key(&name, "PageDown");
    let next = w.focus.unwrap();
    assert_ne!(next, prior);
    let name = w.nodes[&next].test_id.clone().unwrap();
    w.key(&name, "Home");
    assert_eq!(w.focus, Some(w.id(&card(0))));
}

#[test]
fn grid_falls_back_to_public_metadata_for_a_blank_description() {
    use prompthub_core::{
        commands::prompt_type::prompt_type_create, services::prompt_type::PromptTypeCreate,
    };
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let custom = prompt_type_create(
        PromptTypeCreate {
            name: "Storyboard".into(),
            base_kind: "image".into(),
        },
        &state,
    )
    .unwrap();
    let prompt = prompt_create(
        PromptCreate {
            title: "Notes".into(),
            description: Some("  \n ".into()),
            user_prompt: "omitted body".into(),
            prompt_type: Some("image".into()),
            type_definition_id: Some(custom.id),
            is_pinned: Some(true),
            tags: Some(vec!["alpha".into(), "beta".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let mut w = library(state.state.clone(), by_title());
    w.press("layout-grid");
    let actual = &w.text[&w.id(&format!("prompt-preview-{}", prompt.id))];
    for field in ["Storyboard", "alpha", "beta", &prompt.updated_at[..10]] {
        assert!(actual.contains(field), "{field}: {actual}");
    }
    assert!(
        w.label(&format!("prompt-card-{}", prompt.id))
            .contains("Pinned")
    );
    assert!(!actual.contains("omitted body"));
}
