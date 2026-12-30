use super::*;
use nsh_core::tailwind::state::{
    ARIA_PRESSED, CHECKED, FOCUS_VISIBLE, FOCUSED, HOVERED, PRESSED, SELECTED,
};
use nsh_core::{BorderStyle, ResolvedTextStyle, ViewStyle};

fn packed(color: u32) -> u32 {
    (color << 8) | 0xff
}

fn palette_for(dark: bool, contrast: bool) -> Palette {
    if contrast {
        let (sheet, ink) = if dark { (0, 0xffffff) } else { (0xffffff, 0) };
        return Palette {
            sheet,
            rail: sheet,
            ink,
            muted: ink,
            accent: ink,
            line: ink,
        };
    }
    if dark {
        Palette {
            sheet: 0x292929,
            rail: 0x334750,
            ink: 0xf3f3f3,
            muted: 0xc8c8c8,
            accent: 0x76d4ff,
            line: 0x303030,
        }
    } else {
        Palette {
            sheet: 0xf9f9f9,
            rail: 0xdbe7f1,
            ink: 0x1a1a1a,
            muted: 0x464646,
            accent: 0x004584,
            line: 0xe4e4e4,
        }
    }
}

fn state_style(w: &mut Window, id: NodeId, states: u16) -> ViewStyle {
    w.core.set_states(id, states);
    let mut latest = w.styles.get(&id).cloned();
    for item in w.core.commit().into_iter().flat_map(|batch| batch.items) {
        if let MountItem::ViewStyle { id: target, style } = item {
            w.fills.insert(target, style.background_color.0);
            w.styles.insert(target, *style.clone());
            if target == id {
                latest = Some(*style);
            }
        }
    }
    latest.expect("view style for node")
}

fn child_text_style(w: &Window, parent: NodeId, needle: &str) -> ResolvedTextStyle {
    let bounds = w.core.measure(parent).unwrap();
    let frame = Bounds::new(bounds.page, bounds.frame.size);
    let (&id, _) = w
        .text
        .iter()
        .find(|(id, text)| {
            text.contains(needle)
                && w.core
                    .measure(**id)
                    .is_some_and(|m| Bounds::new(m.page, m.frame.size).is_contained_within(&frame))
        })
        .unwrap_or_else(|| panic!("missing text '{needle}' in {parent:?}"));
    w.text_styles[&id]
}

fn has_bar(w: &Window, parent: NodeId, color: u32, vertical: bool) -> bool {
    let bounds = w.core.measure(parent).unwrap();
    let frame = Bounds::new(bounds.page, bounds.frame.size);
    w.styles.iter().any(|(&id, style)| {
        if style.background_color.0 != packed(color) {
            return false;
        }
        let Some(m) = w.core.measure(id) else {
            return false;
        };
        let b = Bounds::new(m.page, m.frame.size);
        if !b.is_contained_within(&frame) {
            return false;
        }
        if vertical {
            (b.size.width.0 - 3.).abs() < 0.1
                && b.size.height.0 >= 12.
                && (b.left().0 - frame.left().0).abs() <= 2.
        } else {
            (b.size.height.0 - 2.).abs() < 0.1
                && b.size.width.0 >= 12.
                && (frame.bottom().0 - b.bottom().0).abs() <= 4.
        }
    })
}

fn window_with_mode(
    state: Arc<AppState>,
    query: SearchQuery,
    dark: bool,
    contrast: bool,
) -> Window {
    use prompthub_core::commands::settings::settings_update;
    let theme = if dark { "dark" } else { "light" };
    settings_update(
        &serde_json::json!({"theme": theme, "themeFamily": "airy-glass"}),
        &state,
    )
    .unwrap();
    let (send, reading) = tokio::sync::watch::channel(Reading::default());
    let mut w = Window::with_context(state, query, desktop().with(reading));
    if contrast {
        send.send_replace(Reading {
            percent: 100,
            contrast: true,
        });
        w.render();
    }
    w
}

#[test]
fn unified_selected_style_and_combined_states_in_normal_and_contrast_modes() {
    use prompthub_core::commands::folder::folder_create;
    use prompthub_core::services::folder::CreateFolderInput;
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let folder = folder_create(
        CreateFolderInput {
            name: "Work".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let ids = seed(&state, 7);
    security_set_master_password("synthetic pw".into(), &state).unwrap();
    let locked = prompt_create(
        PromptCreate {
            title: "Locked entry".into(),
            user_prompt: "secret".into(),
            is_private: Some(true),
            tags: Some(vec!["alpha".into()]),
            folder_id: Some(folder.id.clone()),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    security_lock(&state).unwrap();
    for id in &ids[..5] {
        prompt_update_folder_and_tag(&state.state, id, &folder.id);
    }

    for (dark, contrast) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut w = window_with_mode(
            state.state.clone(),
            SearchQuery {
                folder_id: Some(folder.id.clone()),
                tags: Some(vec!["alpha".into()]),
                limit: Some(5),
                ..Default::default()
            },
            dark,
            contrast,
        );
        let label = format!("dark={dark}, contrast={contrast}");
        let p = palette_for(dark, contrast);

        // Vertical list: folder and tag filters keep normal ink/weight, no underline, 3-unit leading bar.
        w.until(|w| w.find(&format!("filter-folder-{}", folder.id)).is_some());
        w.until(|w| w.find("filter-tag-alpha").is_some());
        for fid in [
            format!("filter-folder-{}", folder.id),
            "filter-tag-alpha".into(),
        ] {
            let id = w.id(&fid);
            assert!(w.nodes[&id].accessibility.state.selected, "{label}: {fid}");
            assert_eq!(w.fills[&id], packed(p.rail), "{label}: {fid}");
            assert!(has_bar(&w, id, p.focus(), true), "{label}: bar on {fid}");
            let needle = if fid.contains("folder") {
                "Work"
            } else {
                "alpha"
            };
            let ts = child_text_style(&w, id, needle);
            assert!(!ts.decoration.underline, "{label}: underline on {fid}");
            assert_eq!(ts.color.0, packed(p.ink), "{label}: ink on {fid}");
            assert!(ts.font_weight <= 400, "{label}: weight on {fid}");

            let before = w.core.measure(id).unwrap().frame.size;
            let hovered = state_style(&mut w, id, SELECTED | HOVERED);
            assert_eq!(
                hovered.background_color.0,
                packed(p.rail),
                "{label}: sel+hov {fid}"
            );
            if contrast {
                assert!(hovered.borders.is_visible(), "{label}: hc hover edge {fid}");
                assert_eq!(
                    hovered.borders.colors[0].0,
                    packed(p.edge()),
                    "{label}: {fid}"
                );
            }
            assert_eq!(
                w.core.measure(id).unwrap().frame.size,
                before,
                "{label}: shift {fid}"
            );
            let pressed = state_style(&mut w, id, SELECTED | HOVERED | PRESSED);
            assert_eq!(pressed.outline.width, px(1.), "{label}: press width {fid}");
            assert_eq!(
                pressed.outline.offset,
                px(-1.),
                "{label}: press offset {fid}"
            );
            assert_eq!(
                pressed.outline.color.0,
                packed(p.focus()),
                "{label}: press color {fid}"
            );
            let focused = state_style(&mut w, id, SELECTED | FOCUSED | FOCUS_VISIBLE);
            assert_eq!(focused.outline.width, px(2.), "{label}: focus width {fid}");
            assert_eq!(
                focused.outline.color.0,
                packed(p.focus()),
                "{label}: focus color {fid}"
            );
            state_style(&mut w, id, SELECTED);
        }

        // Unselected vertical filter hover uses neutral fill (normal) or edge border (high contrast).
        let fav = w.id("filter-favorites");
        let fav_size = w.core.measure(fav).unwrap().frame.size;
        let fav_hover = state_style(&mut w, fav, HOVERED);
        if contrast {
            assert_eq!(
                fav_hover.background_color.0,
                packed(p.sheet),
                "{label}: fav hc bg"
            );
            assert!(fav_hover.borders.is_visible(), "{label}: fav hc border");
            assert_eq!(
                fav_hover.borders.colors[0].0,
                packed(p.edge()),
                "{label}: fav hc edge"
            );
        } else {
            let fill = fav_hover.background_color.0;
            assert_eq!(fill & 0xff, 0xff, "{label}: fav hover opaque");
            assert_ne!(fill, packed(p.rail), "{label}: fav hover != rail");
            assert_ne!(fill, packed(p.window()), "{label}: fav hover != window");
            assert_ne!(fill, packed(p.sheet), "{label}: fav hover != sheet");
        }
        assert_eq!(
            w.core.measure(fav).unwrap().frame.size,
            fav_size,
            "{label}: fav shift"
        );
        state_style(&mut w, fav, 0);

        // Horizontal group: sort key keeps normal ink, arrow, and 2-unit bottom bar.
        let sort = w.id("sort-updated");
        assert!(
            w.nodes[&sort].accessibility.state.selected,
            "{label}: sort-updated"
        );
        assert_eq!(w.fills[&sort], packed(p.rail), "{label}: sort fill");
        assert!(
            has_bar(&w, sort, p.focus(), false),
            "{label}: sort bottom bar"
        );
        let sort_ts = child_text_style(&w, sort, "Updated");
        assert_eq!(sort_ts.color.0, packed(p.ink), "{label}: sort ink");
        assert!(sort_ts.font_weight <= 400, "{label}: sort weight");
        let sort_frame = w.core.measure(sort).unwrap();
        let sort_bounds = Bounds::new(sort_frame.page, sort_frame.frame.size);
        assert!(
            w.nodes.iter().any(|(id, p)| {
                p.accessibility.role == AccessibilityRole::Image
                    && w.core.measure(*id).is_some_and(|m| {
                        Bounds::new(m.page, m.frame.size).is_contained_within(&sort_bounds)
                    })
            }),
            "{label}: sort arrow missing"
        );
        let sort_hov = state_style(&mut w, sort, SELECTED | HOVERED);
        assert_eq!(
            sort_hov.background_color.0,
            packed(p.rail),
            "{label}: sort sel+hov"
        );
        state_style(&mut w, sort, SELECTED);

        // Horizontal group: layout-list / layout-grid.
        let list_btn = w.id("layout-list");
        assert!(
            has_bar(&w, list_btn, p.focus(), false),
            "{label}: layout-list bar"
        );
        let list_hov = state_style(&mut w, list_btn, SELECTED | HOVERED);
        assert_eq!(
            list_hov.background_color.0,
            packed(p.rail),
            "{label}: layout sel+hov"
        );
        state_style(&mut w, list_btn, SELECTED);

        // Multi-select checkbox: no resting fill when off, selected style + 2-unit bottom bar when on.
        let batch = w.id("batch-toggle");
        assert_eq!(
            w.nodes[&batch].accessibility.role,
            AccessibilityRole::Checkbox
        );
        assert_eq!(
            w.nodes[&batch].accessibility.state.checked,
            Some(Checked::False)
        );
        assert_eq!(
            w.styles[&batch].background_color.0 & 0xff,
            0,
            "{label}: batch-toggle resting fill"
        );
        w.press("batch-toggle");
        let batch = w.id("batch-toggle");
        assert_eq!(
            w.nodes[&batch].accessibility.state.checked,
            Some(Checked::True)
        );
        assert_eq!(w.fills[&batch], packed(p.rail), "{label}: batch on fill");
        assert!(
            has_bar(&w, batch, p.focus(), false),
            "{label}: batch on bar"
        );
        let batch_hov = state_style(&mut w, batch, CHECKED | HOVERED);
        assert_eq!(
            batch_hov.background_color.0,
            packed(p.rail),
            "{label}: batch checked+hov"
        );
        w.press("batch-toggle");

        // Disabled icon button: dashed outline ONLY in high contrast / monochrome.
        let prev = w.id("page-previous");
        let prev_props = &w.nodes[&prev];
        assert!(
            prev_props.accessibility.state.disabled,
            "{label}: prev disabled"
        );
        assert!(!prev_props.focus_stop(false), "{label}: prev unfocusable");
        assert_eq!(
            w.core.measure(prev).unwrap().frame.size,
            size(px(36.), px(36.)),
            "{label}: prev size"
        );
        let prev_style = &w.styles[&prev];
        if contrast {
            assert!(
                prev_style.borders.is_visible(),
                "{label}: hc disabled border"
            );
            assert_eq!(
                prev_style.borders.style,
                BorderStyle::Dashed,
                "{label}: hc dashed"
            );
            assert_eq!(
                prev_style.borders.colors[0].0,
                packed(p.edge()),
                "{label}: hc edge"
            );
        } else {
            assert!(
                !prev_style.borders.is_visible(),
                "{label}: normal disabled no outline"
            );
        }

        // Also check disabled locked copy button if visible on page 1.
        if let Some(locked_copy) = w.find(&format!("prompt-copy-{}", locked.id)) {
            let locked_style = &w.styles[&locked_copy];
            if contrast {
                assert!(
                    locked_style.borders.is_visible(),
                    "{label}: locked copy hc border"
                );
                assert_eq!(
                    locked_style.borders.style,
                    BorderStyle::Dashed,
                    "{label}: locked copy hc dashed"
                );
            } else {
                assert!(
                    !locked_style.borders.is_visible(),
                    "{label}: locked copy normal no outline"
                );
            }
        }

        // Secondary button (search-refresh) keeps its edge border on hover in normal mode.
        let refresh = w.id("search-refresh");
        let refresh_hover = state_style(&mut w, refresh, HOVERED);
        assert!(
            refresh_hover.borders.is_visible(),
            "{label}: refresh hover border"
        );
        assert_eq!(
            refresh_hover.borders.colors[0].0,
            packed(p.edge()),
            "{label}: refresh edge"
        );
        state_style(&mut w, refresh, 0);

        // Prompt row: unselected hover, selected+hovered, pressed, focus_visible.
        let first_id = w.titles("prompt-row-")[0].to_owned();
        let cell = w.id(&format!("prompt-cell-{first_id}"));
        let body = w.id(&format!("prompt-row-{first_id}"));
        let cell_hov = state_style(&mut w, cell, HOVERED);
        if contrast {
            assert_eq!(
                cell_hov.borders.colors[0].0,
                packed(p.edge()),
                "{label}: row hc edge"
            );
            assert_eq!(
                cell_hov.background_color.0,
                packed(p.sheet),
                "{label}: row hc bg"
            );
        } else {
            assert_ne!(
                cell_hov.background_color.0,
                packed(p.rail),
                "{label}: row hover != rail"
            );
            assert_ne!(
                cell_hov.background_color.0,
                packed(p.sheet),
                "{label}: row hover != sheet"
            );
        }
        let press_body = state_style(&mut w, body, PRESSED);
        assert_eq!(
            press_body.outline.width,
            px(1.),
            "{label}: row press outline"
        );
        assert_eq!(
            press_body.outline.offset,
            px(-1.),
            "{label}: row press offset"
        );
        let focus_body = state_style(&mut w, body, FOCUSED | FOCUS_VISIBLE);
        assert_eq!(
            focus_body.outline.width,
            px(2.),
            "{label}: row focus outline"
        );
        state_style(&mut w, cell, 0);
        state_style(&mut w, body, 0);

        // Shared callers: Dashboard tab and Editor tab/toggle keep rail fill when hovered while active.
        w.press("nav-dashboard");
        w.until(|w| w.find("dashboard-leaders").is_some());
        let dash = w.id("dashboard-leaders");
        let dash_hov = state_style(&mut w, dash, SELECTED | HOVERED);
        assert_eq!(
            dash_hov.background_color.0,
            packed(p.rail),
            "{label}: dash sel+hov"
        );
        assert!(
            dash_hov.borders.is_visible(),
            "{label}: dash bottom border kept"
        );
        assert_eq!(
            dash_hov.borders.colors[2].0,
            packed(p.focus()),
            "{label}: dash focus bar"
        );
        state_style(&mut w, dash, SELECTED);

        w.command("mod+n");
        w.until(|w| w.find("editor-definition").is_some());
        let ed_tab = w.id("editor-definition");
        let ed_hov = state_style(&mut w, ed_tab, SELECTED | HOVERED);
        assert_eq!(
            ed_hov.background_color.0,
            packed(p.rail),
            "{label}: editor tab sel+hov"
        );
        let ed_chat = w.id("editor-mode-chat");
        assert_eq!(
            w.nodes[&ed_chat].accessibility.state.pressed,
            Some(Checked::True),
            "{label}: editor-mode-chat pressed"
        );
        let chat_hov = state_style(&mut w, ed_chat, ARIA_PRESSED | HOVERED);
        assert_eq!(
            chat_hov.background_color.0,
            packed(p.rail),
            "{label}: editor toggle active hov"
        );
        let ed_text = w.id("editor-mode-text");
        assert_eq!(
            w.nodes[&ed_text].accessibility.state.pressed,
            Some(Checked::False),
            "{label}: editor-mode-text unpressed"
        );
        let text_hov = state_style(&mut w, ed_text, HOVERED);
        if contrast {
            assert_eq!(
                text_hov.background_color.0,
                packed(p.sheet),
                "{label}: editor toggle hc bg"
            );
            assert_eq!(
                text_hov.borders.colors[0].0,
                packed(p.edge()),
                "{label}: editor toggle hc edge"
            );
        } else {
            assert_eq!(
                text_hov.background_color.0,
                packed(p.hover()),
                "{label}: editor toggle hov"
            );
        }
    }
}

fn prompt_update_folder_and_tag(state: &AppState, id: &str, folder: &str) {
    use prompthub_core::{commands::prompt::prompt_update, services::prompt::PromptUpdate};
    prompt_update(
        id.to_owned(),
        PromptUpdate {
            folder_id: Some(folder.to_owned()),
            tags: Some(vec!["alpha".into()]),
            ..Default::default()
        },
        state,
    )
    .unwrap();
}

#[test]
fn pager_visibility_and_focus_rule_for_one_two_and_three_pages() {
    use prompthub_core::commands::prompt::prompt_trash_at;
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 5);

    // 1 page: both buttons hidden, range status stays.
    let w = library(
        state.state.clone(),
        SearchQuery {
            limit: Some(5),
            ..by_title()
        },
    );
    assert!(w.find("page-previous").is_none());
    assert!(w.find("page-next").is_none());
    assert_eq!(w.text[&w.id("search-results")], "1 to 5 of 5");

    // 2 pages: page 1 disables previous, enables next; page 2 enables previous, disables next.
    let extra = seed(&state, 2);
    let mut w = library(
        state.state.clone(),
        SearchQuery {
            limit: Some(5),
            ..by_title()
        },
    );
    let prev = w.id("page-previous");
    let next = w.id("page-next");
    assert!(w.nodes[&prev].accessibility.state.disabled);
    assert!(!w.nodes[&prev].focus_stop(false));
    assert!(!w.nodes[&next].accessibility.state.disabled);
    assert!(w.nodes[&next].focus_stop(false));

    w.press("page-next");
    w.until(|w| w.text[&w.id("search-results")] == "6 to 7 of 7");
    let prev = w.id("page-previous");
    let next = w.id("page-next");
    assert!(!w.nodes[&prev].accessibility.state.disabled);
    assert!(w.nodes[&prev].focus_stop(false));
    assert!(w.nodes[&next].accessibility.state.disabled);
    assert!(!w.nodes[&next].focus_stop(false));

    // Focus rule: focus page-previous on page 2, shrink library to 1 page and refresh.
    w.core.set_states(prev, FOCUSED);
    w.render();
    w.core
        .component_event(prev, EventKind::Focus, &EventPayload::None);
    w.render();
    for id in &extra {
        prompt_trash_at(id.clone(), state.authorization_snapshot().unwrap(), &state).unwrap();
    }
    let _ = ids;
    w.press("search-refresh");
    w.until(|w| w.find("page-previous").is_none() && w.find("page-next").is_none());
    assert_eq!(
        w.text[&w.id("search-results")],
        "1 to 5 of 5 · Library refreshed"
    );
    assert_eq!(
        w.focus,
        Some(w.id("search-input")),
        "focus was {:?} ({:?})",
        w.focus,
        w.focus
            .and_then(|id| w.nodes.get(&id))
            .map(|n| &n.accessibility.label)
    );

    // 3 pages: page 2 enables both buttons.
    let _more = seed(&state, 7);
    let mut w = library(
        state.state.clone(),
        SearchQuery {
            limit: Some(5),
            ..by_title()
        },
    );
    w.press("page-next");
    w.until(|w| w.text[&w.id("search-results")] == "6 to 10 of 12");
    let prev = w.id("page-previous");
    let next = w.id("page-next");
    assert!(!w.nodes[&prev].accessibility.state.disabled);
    assert!(w.nodes[&prev].focus_stop(false));
    assert!(!w.nodes[&next].accessibility.state.disabled);
    assert!(w.nodes[&next].focus_stop(false));
}
