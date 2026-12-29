mod divider;
#[cfg(windows)]
mod frost;
mod navigation;

use super::*;
use nsh_core::{PayloadValue, ROOT_ID, keymap::Keystroke, time::Clock};
use prompthub_core::commands::{
    prompt::{prompt_get, prompt_suggestions},
    settings::settings_get,
};
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};

mod dashboard;
mod header;
mod icons;
mod settings;

impl Window {
    fn binding(&self, key: &str, repeat: bool) -> Option<u32> {
        self.bindings
            .find(Keystroke::parse_with(key, false).unwrap(), true, repeat)
            .fired()
    }

    pub(super) fn command(&mut self, key: &str) {
        let id = self
            .binding(key, false)
            .unwrap_or_else(|| panic!("unbound {key}"));
        assert!(self.core.component_event(
            ROOT_ID,
            EventKind::KeyCommand,
            &EventPayload::Value(PayloadValue::Number(id as f64)),
        ));
        self.render();
    }

    pub(super) fn type_text(&mut self, name: &str, text: &str, count: u32) {
        let id = self.id(name);
        self.core.input_changed(id, text, count);
        assert!(self.core.component_event(
            id,
            EventKind::ChangeText,
            &EventPayload::Text {
                text: text.to_owned(),
                count
            },
        ));
        self.render();
    }

    fn compose(&mut self, composing: bool) {
        self.compose_at("palette-input", composing);
    }

    fn compose_at(&mut self, name: &str, composing: bool) {
        let payload = EventPayload::Map(vec![
            ("composing", PayloadValue::Bool(composing)),
            (
                "text",
                PayloadValue::Str(if composing {
                    "zhong".into()
                } else {
                    String::new()
                }),
            ),
        ]);
        assert!(
            self.core
                .component_event(self.id(name), EventKind::CompositionChange, &payload)
        );
        self.render();
    }

    fn request_close(&mut self) {
        use nsh_core::desktop::{CloseReason, WindowEvent};

        self.core.component_event(
            ROOT_ID,
            EventKind::Window,
            &EventPayload::Window(Box::new(WindowEvent::ClosePress {
                reason: CloseReason::CloseButton,
            })),
        );
        self.render();
    }

    fn dispatch_search(&mut self, clock: &Clock) {
        clock.advance_to(self.core.next_task_timer().expect("pending search"));
        self.render();
    }
}

fn add(state: &AppState, title: &str) -> String {
    prompt_create(
        PromptCreate {
            title: title.to_owned(),
            user_prompt: "synthetic content".into(),
            ..Default::default()
        },
        state,
    )
    .unwrap()
    .id
}

pub(super) struct Workbench(pub(super) nsh_core::element::Environment);
pub(super) struct WatchAccess;
pub(super) struct TrackWrites(pub Arc<std::sync::atomic::AtomicBool>);
pub(super) struct ObserveIcons;

fn desktop(os: nsh_core::platform::Os) -> EngineContext {
    EngineContext::default().with(Workbench(nsh_core::element::Environment {
        os,
        idiom: nsh_core::platform::Idiom::Desktop,
        reduce_motion: true,
        screen_reader: true,
        ..Default::default()
    }))
}

fn workbench(state: Arc<AppState>) -> Window {
    Window::with_context(
        state,
        SearchQuery {
            keyword: Some("absent".into()),
            ..Default::default()
        },
        desktop(nsh_core::platform::Os::Windows),
    )
}

#[test]
fn native_glass_landmarks_share_the_full_client_when_shrinking_and_growing() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let mut window = workbench(state.state.clone());
    for settings in [false, true] {
        if settings {
            window.press("nav-settings");
        }
        for width in [
            1200., 800., 761., 760., 759., 720., 759., 760., 761., 800., 1200.,
        ] {
            let height = if width == 1200. { 800. } else { 600. };
            window.core.set_viewport(size(px(width), px(height)));
            window.render();
            let rail = window.id("workbench-rail");
            let content = window.id("workbench-content");
            assert_eq!(
                window.nodes[&rail].accessibility.role,
                AccessibilityRole::Navigation
            );
            assert_eq!(
                window.nodes[&content].accessibility.role,
                AccessibilityRole::Region
            );
            let nav = window.core.measure(rail).unwrap();
            let work = window.core.measure(content).unwrap();
            assert_eq!(nav.page.x.0, 0.);
            assert_eq!(nav.page.y.0, 0.);
            assert_eq!(work.page.y.0, 0.);
            assert_eq!(
                nav.frame.size.width.0,
                if width <= 760. { 56. } else { 232. }
            );
            for id in if settings {
                ["nav-palette", "nav-security", "nav-storage"]
            } else {
                ["nav-palette", "nav-dashboard", "nav-settings"]
            } {
                let target = window.core.measure(window.id(id)).unwrap();
                assert!(!window.label(id).is_empty());
                assert!((36. ..=40.).contains(&target.frame.size.height.0), "{id}");
                assert!(target.page.x.0 + target.frame.size.width.0 <= work.page.x.0);
                assert!(target.page.y.0 + target.frame.size.height.0 <= height);
            }
            assert_eq!(nav.frame.size.height.0, height);
            assert_eq!(work.frame.size.height.0, height);
            assert_eq!(nav.frame.size.width.0, work.page.x.0);
            assert_eq!(work.page.x.0 + work.frame.size.width.0, width);
            if settings {
                assert!(window.find("nav-security").is_some());
            } else {
                assert!(window.find("search-input").is_some());
            }
        }
    }
}

#[test]
fn the_active_editor_tab_keeps_its_selection_wash_under_the_pointer() {
    use nsh_core::tailwind::state::{HOVERED, PRESSED};

    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let mut window = workbench(state.state.clone());
    window.command("mod+n");
    window.until(|w| w.find("editor-title").is_some());
    let tab = window.id("editor-definition");
    assert!(window.nodes[&tab].accessibility.state.selected);

    // NSH emits a style only when paint changes. A pressed outline must
    // change the paint, but not the wash beneath the accent caption.
    let mut fill = None;
    for state in [HOVERED, HOVERED | PRESSED, 0] {
        window.core.set_states(tab, state);
        let mut changed = false;
        for item in window
            .core
            .commit()
            .into_iter()
            .flat_map(|batch| batch.items)
        {
            if let MountItem::ViewStyle { id, style } = item
                && id == tab
            {
                changed = true;
                assert_eq!(
                    *fill.get_or_insert(style.background_color),
                    style.background_color
                );
            }
        }
        if state & PRESSED != 0 {
            assert!(changed, "press must remain visible on a selected tab");
        }
    }
}

#[test]
fn overlay_copy_preserves_the_field_and_transfers_once_after_a_repaint() {
    use std::sync::Mutex;

    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let transfers = Arc::new(Mutex::new(Vec::new()));
    let sink = transfers.clone();
    let (sender, reading) = tokio::sync::watch::channel(Reading::default());
    let context =
        desktop(nsh_core::platform::Os::Windows)
            .with(reading)
            .with(crate::copy::Clipboard(Arc::new(move |text| {
                sink.lock().unwrap().push(text);
                Ok(())
            })));
    let mut window = Window::with_context(state.state.clone(), SearchQuery::default(), context);
    window.command("mod+n");
    window.until(|w| w.find("editor-title").is_some());
    window.type_text("editor-title", "Template", 1);
    window.type_text("editor-message-0", "Hello {{name}}", 1);
    window.press("editor-copy");
    window.until(|w| w.find("copy-value-0").is_some());
    window.type_text("copy-value-0", "Ada", 1);
    let field = window.id("copy-value-0");
    let panel = window.id("prompt-copy-fill");
    let width = window.core.measure(panel).unwrap().frame.size.width;
    sender.send_replace(Reading {
        percent: 150,
        contrast: true,
    });
    window.until(|w| w.core.measure(panel).unwrap().frame.size.width > width);
    assert_eq!(window.id("copy-value-0"), field);
    window.request_close();
    // A release queued for the now-covered button must not copy anything.
    window.press("copy-confirm");
    window.command("escape");
    assert!(window.find("window-dialog").is_none());
    assert_eq!(window.id("copy-value-0"), field);
    assert!(transfers.lock().unwrap().is_empty());
    window.press("copy-confirm");
    window.until(|w| w.find("prompt-copy-feedback").is_some());
    assert_eq!(&*transfers.lock().unwrap(), &["Hello Ada"]);
    let feedback = window.id("prompt-copy-feedback");
    assert_eq!(window.nodes[&feedback].pointer_events, PointerEvents::None);
    assert_eq!(
        window.nodes[&feedback].accessibility.role,
        AccessibilityRole::Status
    );
    assert_eq!(window.focus, Some(window.id("editor-copy")));
    window.press("editor-copy");
    window.until(|w| w.find("copy-cancel").is_some());
    window.compose_at("copy-value-0", true);
    assert!(window.binding("escape", false).is_none());
    assert!(window.binding("enter", false).is_none());
    window.compose_at("copy-value-0", false);
    window.command("escape");
    assert!(window.find("prompt-copy-fill").is_none());
    assert!(window.find("editor-confirm").is_none());
    assert_eq!(&*transfers.lock().unwrap(), &["Hello Ada"]);
}

#[test]
fn overlay_multiline_copy_tabs_within_the_dialog_and_cancel_skips_usage() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let id = prompt_create(
        PromptCreate {
            title: "Report".into(),
            user_prompt: "{{notes}}".into(),
            variables: Some(vec![prompthub_core::models::Variable {
                name: "notes".into(),
                label: None,
                r#type: "textarea".into(),
                required: true,
                default_value: None,
                options: None,
            }]),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;
    let context =
        desktop(nsh_core::platform::Os::Windows).with(crate::copy::Clipboard(Arc::new(|_| {
            panic!("cancel copied")
        })));
    let mut window = Window::with_context(state.state.clone(), SearchQuery::default(), context);
    let button = format!("prompt-copy-{id}");
    for (key, destination) in [("tab", "copy-cancel"), ("shift+tab", "copy-confirm")] {
        window.press(&button);
        window.until(|w| w.find("copy-value-0").is_some());
        let field = window.id("copy-value-0");
        window
            .core
            .component_event(field, EventKind::Focus, &EventPayload::None);
        window.render();
        window.command(key);
        assert_eq!(window.focus, Some(window.id(destination)));
        window.press("copy-cancel");
        assert_eq!(window.focus, Some(window.id(&button)));
    }
    assert_eq!(prompt_get(id, &state).unwrap().usage_count, 0);
}

#[test]
fn changing_theme_keeps_the_active_variable_input() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let mut window = workbench(state.state.clone());
    window.command("mod+n");
    window.until(|w| w.find("editor-title").is_some());
    window.type_text("editor-title", "Travel", 1);
    window.type_text("editor-message-0", "{{who}}", 1);
    window.press("editor-variables");
    window.press("editor-discover");
    window.type_text("editor-default-0", "旅人", 1);
    let input = window.id("editor-default-0");
    let previous = settings_get(&state).unwrap().theme;
    window.command("mod+k");
    window.press("palette-theme");
    window.until(|_| settings_get(&state).unwrap().theme != previous);
    assert_eq!(window.id("editor-default-0"), input);
    window.press("editor-save");
    window.until(|w| w.text.values().any(|s| s == "Saved"));
    let hit = prompt_suggestions("Travel", &state).unwrap().remove(0);
    let saved = prompt_get(hit.id, &state).unwrap();
    assert_eq!(saved.variables[0].default_value.as_deref(), Some("旅人"));
}

#[test]
fn native_glass_reaches_the_list_cards_and_settings_without_replacing_input_owners() {
    use crate::window::Material;

    fn check_surfaces(w: &Window) {
        let rail = w.id("workbench-rail");
        let content = w.id("workbench-content");
        let tint = |id| w.fills.get(&id).copied().unwrap_or_default() & 255;
        assert!(0 < tint(rail) && tint(rail) < tint(content) && tint(content) < 255);
        // A wrapper under either pane, including the root, header and
        // virtual viewport, must not add another full-area coat.
        for (&id, &fill) in &w.fills {
            if id == content || id == rail || fill & 255 == 0 {
                continue;
            }
            if let Some(bounds) = w.core.measure(id) {
                let size = bounds.frame.size;
                assert!(
                    size.width.0 < 900. || size.height.0 < 44.,
                    "extra coat {fill:08x} at {bounds:?}"
                );
            }
        }
    }

    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 3);
    let clock = Clock::manual(std::time::SystemTime::now());
    let _clock = clock.enter();
    let (send, receiver) = tokio::sync::watch::channel(Material::Acrylic);
    let context = desktop(nsh_core::platform::Os::Windows).with(receiver);
    let mut w = Window::with_context(state.state.clone(), by_title(), context);
    check_surfaces(&w);
    let search = w.id("search-input");
    assert_eq!(w.fills[&search] & 255, 255);
    w.press("layout-grid");
    check_surfaces(&w);
    let card = w.id(&format!("prompt-cell-{}", ids[1]));
    assert!(w.fills.get(&card).is_none_or(|fill| fill & 255 < 255));
    send.send(Material::Failed).unwrap();
    w.until(|w| w.fills[&w.id("workbench-content")] & 255 == 255);
    assert_eq!(w.fills[&w.id("workbench-rail")] & 255, 255);
    assert_eq!(w.fills[&card] & 255, 255);
    assert_eq!(w.id("search-input"), search);
    send.send(Material::Acrylic).unwrap();
    w.until(|w| w.fills[&card] & 255 < 255);
    w.type_text("search-input", "absent", 1);
    w.dispatch_search(&clock);
    w.until(|w| w.text.values().any(|s| s.contains("No prompts found")));
    check_surfaces(&w);
    w.press("nav-settings");
    check_surfaces(&w);
    press_label(&mut w, "Appearance");
    check_surfaces(&w);
    let status = w.id("window-material");
    assert!(w.text[&status].contains("Acrylic requested"));
    for (state, reason) in [
        (Material::Failed, "could not"),
        (Material::HighContrast, "high contrast"),
        (Material::TransparencyOff, "transparency"),
        (Material::EffectsOff, "advanced effects"),
        (Material::Inactive, "inactive"),
        (Material::Unsupported, "not support"),
    ] {
        send.send(state).unwrap();
        w.until(|w| w.text[&status].contains(reason));
        assert_eq!(w.fills[&w.id("workbench-content")] & 255, 255);
        assert_eq!(w.fills[&w.id("workbench-rail")] & 255, 255);
    }
    send.send(Material::Acrylic).unwrap();
    w.until(|w| w.text[&status].contains("Acrylic requested"));
    assert_eq!(w.id("window-material"), status);
    check_surfaces(&w);
}

#[test]
fn native_glass_shows_solid_offscreen_and_restores_the_other_themes_accent() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let mut window = workbench(state.state.clone());
    window.press("nav-settings");
    press_label(&mut window, "Appearance");
    let status = window.id("window-material");
    assert_eq!(
        window.nodes[&status].accessibility.role,
        AccessibilityRole::Status
    );
    assert!(
        window
            .text
            .values()
            .any(|s| s == "Window background: solid.")
    );

    press_label(&mut window, "Theme: Claude");
    window.until(|w| w.find("window-material").is_none());
    press_label(&mut window, "Accent color: Sapphire");
    window.until(|w| {
        w.nodes.values().any(|p| {
            p.accessibility.label.as_deref() == Some("Accent color: Sapphire")
                && p.accessibility.state.pressed == Some(Checked::True)
        })
    });
    press_label(&mut window, "Theme: Native Glass");
    window.until(|w| w.find("window-material").is_some());
    let saved = settings_get(&state).unwrap();
    assert_eq!(saved.theme_family.as_deref(), Some("airy-glass"));
    assert_eq!(saved.accent_color.as_deref(), Some("Sapphire"));
    press_label(&mut window, "Theme: Claude");
    window.until(|w| w.find("window-material").is_none());
    assert!(window.nodes.values().any(|p| {
        p.accessibility.label.as_deref() == Some("Accent color: Sapphire")
            && p.accessibility.state.pressed == Some(Checked::True)
    }));
}

#[test]
fn auto_save_retry_is_unavailable_only_while_another_preference_is_writing() {
    let root = tempfile::tempdir().unwrap();
    let desktop = startup::open(root.path()).unwrap();
    let original = settings_get(&desktop).unwrap().auto_save;
    let mut window = workbench(desktop.state.clone());
    window.press("nav-settings");
    let pool = desktop.pool.lock().unwrap().clone().unwrap();
    let mut held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    let db = held.pop().unwrap();
    db.execute_batch(
        "CREATE TEMP TRIGGER deny_save BEFORE INSERT ON settings
         BEGIN SELECT RAISE(ABORT, 'write failed'); END;",
    )
    .unwrap();
    drop(db);
    press_label(&mut window, "Auto-save");
    let retry = "Retry saving this preference";
    let available = |w: &Window, disabled| {
        w.nodes.values().any(|props| {
            props.accessibility.label.as_deref() == Some(retry)
                && props.accessibility.state.disabled == disabled
        })
    };
    window.until(|w| available(w, false));
    assert!(window.find("autosave-saved-on").is_none());
    assert!(window.find("autosave-saved-off").is_none());
    assert_eq!(settings_get(&desktop).unwrap().auto_save, original);
    press_label(&mut window, "Appearance");
    let db = pool.get().unwrap();
    db.execute_batch("DROP TRIGGER deny_save").unwrap();
    press_label(&mut window, "Theme: Claude");
    assert!(available(&window, true));
    drop(db);
    window.until(|w| available(w, false));
    assert_eq!(settings_get(&desktop).unwrap().auto_save, original);
    press_label(&mut window, retry);
    window.until(|w| {
        w.text.values().any(|t| t == "Saved")
            && !available(w, false)
            && !w.text.values().any(|t| t == "Saving…")
    });
    let saved = settings_get(&desktop).unwrap();
    assert_eq!(saved.auto_save, !original);
    assert_eq!(saved.theme_family.as_deref(), Some("claude"));
}

#[test]
fn compact_appearance_keeps_the_zoom_reset_in_view_at_double_size() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let mut window = workbench(state.state.clone());
    window.core.set_viewport(size(px(800.), px(600.)));
    window.render();
    window.press("nav-settings");
    let by_label = |window: &Window, label: &str| {
        window
            .nodes
            .iter()
            .find_map(|(id, props)| {
                (props.accessibility.label.as_deref() == Some(label)).then_some(*id)
            })
            .unwrap_or_else(|| panic!("missing {label}"))
    };
    for name in ["Appearance", "Zoom for this window: 200%"] {
        let id = by_label(&window, name);
        window
            .core
            .component_event(id, EventKind::Press, &EventPayload::None);
        window.render();
    }
    let reset = by_label(&window, "Zoom for this window: 100%");
    let bounds = window.core.measure(reset).unwrap();
    assert!(bounds.frame.size.height.0 >= 24.);
    assert!(
        bounds.page.y.0 + bounds.frame.size.height.0 <= 600.,
        "{bounds:?}"
    );
    window
        .core
        .component_event(reset, EventKind::Press, &EventPayload::None);
    window.render();
    assert!(
        window.nodes[&by_label(&window, "Zoom for this window: 100%")]
            .accessibility
            .state
            .selected
    );
}

#[test]
fn repaint_during_palette_search_preserves_the_keyboard_command() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let clock = Clock::manual(std::time::SystemTime::now());
    let _clock = clock.enter();
    let (sender, updates) = tokio::sync::watch::channel(Reading::default());
    let mut window = Window::with_context(
        state.state.clone(),
        SearchQuery::default(),
        desktop(nsh_core::platform::Os::Windows).with(updates),
    );
    window.command("mod+k");
    window.type_text("palette-input", "absent", 1);
    window.command("down");
    window.command("down");
    let list = window.id("palette-list");
    let height = window.core.scroll_listener(list).unwrap().1.height;
    sender.send_replace(Reading {
        percent: 150,
        contrast: true,
    });
    window.until(|w| w.core.scroll_listener(list).unwrap().1.height > height);
    assert!(
        window.nodes[&window.id("palette-favorites")]
            .accessibility
            .state
            .selected
    );
    window.command("enter");
    assert!(window.find("remove-favorites").is_some());
}

#[test]
fn exiting_batch_with_no_matches_restores_keyboard_search() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    add(&state, "Only");
    let mut window = Window::with_context(
        state.state.clone(),
        SearchQuery::default(),
        desktop(nsh_core::platform::Os::Windows),
    );
    window.press("batch-toggle");
    window.press("filter-favorites");
    window.until(|w| w.find("search-reset").is_some());
    window.press("batch-toggle");
    assert!(window.find("batch-toggle").is_none());
    assert_eq!(window.focus, Some(window.id("search-input")));
}

#[test]
fn clearing_a_search_relocates_only_a_still_focused_creation_target() {
    for move_away in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let state = startup::open(root.path()).unwrap();
        let clock = Clock::manual(std::time::SystemTime::now());
        let _clock = clock.enter();
        let mut window = workbench(state.state.clone());
        window.type_text("search-input", "", 1);
        window.command("mod+n");
        window.until(|w| w.find("editor-title").is_some());
        window.command("escape");
        let rail = window.id("prompt-new");
        assert_eq!(window.focus, Some(rail));
        window
            .core
            .set_states(rail, nsh_core::tailwind::state::FOCUSED);
        window.render();
        if move_away {
            window.command("mod+f");
            let search = window.id("search-input");
            assert_eq!(window.focus, Some(search));
            // GPUI reports the pair together. A lone blur is held for a frame.
            window.core.set_states(rail, 0);
            window
                .core
                .set_states(search, nsh_core::tailwind::state::FOCUSED);
            window.render();
        }
        window.dispatch_search(&clock);
        window.until(|w| w.text.values().any(|t| t.contains("saved locally")));
        let expected = if move_away {
            "search-input"
        } else {
            "prompt-new"
        };
        assert_eq!(window.focus, Some(window.id(expected)));
    }
}

#[test]
fn organize_batch_reselecting_a_refreshed_page_keeps_the_original_versions() {
    use prompthub_core::{commands::prompt::prompt_update, services::prompt::PromptUpdate};

    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 2);
    let mut w = Window::with_context(
        state.state.clone(),
        by_title(),
        desktop(nsh_core::platform::Os::Windows),
    );
    w.press("batch-toggle");
    w.invoke(&format!("prompt-row-{}", ids[1]));
    prompt_update(
        ids[1].clone(),
        PromptUpdate {
            tags: Some(vec!["changed".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    press_label(&mut w, "Refresh library");
    w.until(|w| w.find("filter-tag-changed").is_some() && w.find("prompt-list").is_some());
    assert_eq!(w.label("batch-count"), "Selected: 1 · Off page: 0");
    w.press("batch-page");
    w.press("batch-delete");
    w.press("organize-confirm");
    w.until(|w| w.text.values().any(|t| t.starts_with("Library changed.")));
    assert_eq!(w.label("batch-count"), "Selected: 2 · Off page: 0");
    let page = fetch_page(by_title(), &state).unwrap();
    let remaining: Vec<_> = page
        .items
        .iter()
        .map(|p| (&p.id, p.current_version))
        .collect();
    assert_eq!(remaining, [(&ids[0], 1), (&ids[1], 2)]);
}

#[test]
fn organize_batch_empty_refresh_keeps_checks_until_the_user_clears_them() {
    use prompthub_core::commands::prompt::prompt_delete;

    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let id = add(&state, "Only");
    let mut w = Window::with_context(
        state.state.clone(),
        by_title(),
        desktop(nsh_core::platform::Os::Windows),
    );
    w.press("batch-toggle");
    w.press("batch-page");
    prompt_delete(id, &state).unwrap();
    press_label(&mut w, "Refresh library");
    w.until(|w| w.text.values().any(|t| t.contains("saved locally")));
    w.press("batch-page");
    assert_eq!(w.label("batch-count"), "Selected: 1 · Off page: 1");
    w.press("batch-delete");
    w.press("organize-confirm");
    w.until(|w| w.text.values().any(|t| t.starts_with("Library changed.")));
    w.press("organize-cancel");
    w.press("batch-clear");
    assert_eq!(w.label("batch-count"), "Selected: 0 · Off page: 0");
}

#[test]
fn organize_batch_scope_changes_clear_visibly_but_recent_only_resets_order_without_filters() {
    use prompthub_core::{commands::folder::folder_create, services::folder::CreateFolderInput};

    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let folder = folder_create(
        CreateFolderInput {
            name: "Studio".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let ids = seed(&state, 2);
    let mut w = Window::with_context(
        state.state.clone(),
        by_title(),
        desktop(nsh_core::platform::Os::Windows),
    );
    w.press("batch-toggle");
    w.invoke(&format!("prompt-row-{}", ids[1]));
    for sort in ["sort-created", "filter-recent", "filter-recent"] {
        w.press(sort);
        w.until(|w| w.find("prompt-list").is_some());
        assert_eq!(w.label("batch-count"), "Selected: 1 · Off page: 0");
        assert!(w.find("batch-notice").is_none());
    }
    for filter in [
        "filter-favorites",
        "filter-recent",
        "filter-tag-alpha",
        "remove-tag-alpha",
        &format!("filter-folder-{}", folder.id),
    ] {
        w.press(filter);
        assert_eq!(w.label("batch-count"), "Selected: 0 · Off page: 0");
        assert_eq!(
            w.label("batch-notice"),
            "Search changed. Selection cleared."
        );
        assert!(w.text.values().any(|t| t == w.label("batch-notice")));
        if filter.starts_with("filter-folder-") {
            w.until(|w| w.find("search-reset").is_some());
            break;
        }
        w.until(|w| w.find("prompt-list").is_some());
        w.invoke(&format!("prompt-row-{}", ids[1]));
        assert!(w.find("batch-notice").is_none());
    }
}

#[test]
fn organize_batch_only_committed_search_changes_clear_checks_and_reject_old_page_actions() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 2);
    let clock = Clock::manual(std::time::SystemTime::now());
    let _clock = clock.enter();
    let (late, delayed) = tokio::sync::watch::channel(());
    let mut w = Window::with_context(
        state.state.clone(),
        by_title(),
        desktop(nsh_core::platform::Os::Windows).with(delayed),
    );
    w.press("batch-toggle");
    w.invoke(&format!("prompt-row-{}", ids[0]));
    w.compose_at("search-input", true);
    w.type_text("search-input", "zhong", 1);
    w.press("batch-page");
    assert_eq!(w.label("batch-count"), "Selected: 1 · Off page: 0");
    w.type_text("search-input", "", 2);
    w.compose_at("search-input", false);
    w.dispatch_search(&clock);
    w.until(|w| w.find("prompt-list").is_some());
    w.type_text("search-input", "", 3);
    w.dispatch_search(&clock);
    w.until(|w| w.find("prompt-list").is_some());
    assert_eq!(w.label("batch-count"), "Selected: 1 · Off page: 0");
    assert!(w.find("batch-notice").is_none());
    w.compose_at("search-input", true);
    w.type_text("search-input", "absent", 4);
    w.compose_at("search-input", false);
    w.press("batch-page");
    w.press("batch-delete");
    assert!(w.find("organize-dialog").is_none());
    assert_eq!(w.label("batch-count"), "Selected: 0 · Off page: 0");
    assert_eq!(
        w.label("batch-notice"),
        "Search changed. Selection cleared."
    );
    w.dispatch_search(&clock);
    w.until(|w| w.find("search-reset").is_some());
    w.press("search-clear");
    w.until(|w| w.find("prompt-list").is_some());
    w.invoke(&format!("prompt-row-{}", ids[1]));
    late.send(()).unwrap();
    w.render();
    assert_eq!(w.label("batch-count"), "Selected: 1 · Off page: 0");
    assert!(
        w.label(&format!("prompt-row-{}", ids[1]))
            .contains("Selected")
    );
}

#[test]
fn organize_batch_favorites_command_compares_the_destination_not_the_intermediate_reset() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 2);
    let mut w = Window::with_context(
        state.state.clone(),
        SearchQuery {
            keyword: Some("Atlas".into()),
            is_favorite: Some(true),
            ..by_title()
        },
        desktop(nsh_core::platform::Os::Windows),
    );
    let row = format!("prompt-row-{}", ids[1]);
    w.press("batch-toggle");
    for (source, expected) in [("nav-dashboard", false), ("nav-settings", true)] {
        w.invoke(&row);
        w.press(source);
        w.command("mod+k");
        w.press("palette-favorites");
        w.until(|w| w.find(&row).is_some());
        assert!(w.find("remove-favorites").is_some());
        assert!(w.find("search-clear").is_none());
        assert_eq!(w.label(&row).contains("Selected"), expected);
        assert_eq!(w.find("batch-notice").is_some(), !expected);
    }
}

#[test]
fn organize_batch_freezes_reviewed_counts_and_retires_confirmation_on_scope_change() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 2);
    let mut w = Window::with_context(
        state.state.clone(),
        SearchQuery {
            limit: Some(2),
            ..by_title()
        },
        desktop(nsh_core::platform::Os::Windows),
    );
    w.press("batch-toggle");
    w.invoke(&format!("prompt-row-{}", ids[1]));
    w.press("nav-dashboard");
    let first = add(&state, "Aardvark");
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    w.press("nav-library");
    w.press("batch-delete");
    let stale = w.id("organize-confirm");
    drop(held);
    w.until(|w| w.find(&format!("prompt-row-{first}")).is_some());
    assert_eq!(w.label("batch-count"), "Selected: 1 · Off page: 1");
    assert_eq!(w.text[&w.id("organize-count")], "Selected: 1 · Off page: 0");
    // Deliver a queued filter event and then the now-obsolete confirmation.
    w.press("filter-favorites");
    assert!(w.find("organize-dialog").is_none());
    w.core
        .component_event(stale, EventKind::Press, &EventPayload::None);
    w.render();
    w.until(|w| w.find("prompt-list").is_some());
    assert_eq!(w.label("batch-count"), "Selected: 0 · Off page: 0");
    assert_eq!(fetch_page(by_title(), &state).unwrap().total, 3);
}

#[test]
fn organize_batch_revokes_the_review_and_late_page_after_lock_and_immediate_unlock() {
    use prompthub_core::commands::security::security_unlock;

    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let password = "synthetic fixture";
    security_set_master_password(password.into(), &state).unwrap();
    let ids = seed(&state, 2);
    let (late, delayed) = tokio::sync::watch::channel(());
    let mut w = Window::with_context(
        state.state.clone(),
        by_title(),
        desktop(nsh_core::platform::Os::Windows)
            .with(WatchAccess)
            .with(delayed),
    );
    w.press("batch-toggle");
    w.press("batch-page");
    w.press("batch-delete");
    let stale = w.id("organize-confirm");
    let next = add(&state, "New");
    security_lock(&state).unwrap();
    security_unlock(password.into(), &state).unwrap();
    w.core
        .component_event(stale, EventKind::Press, &EventPayload::None);
    w.render();
    let row = format!("prompt-row-{next}");
    w.until(|w| w.find("organize-dialog").is_none() && w.find(&row).is_some());
    assert!(w.label("batch-notice").contains("Select again"));
    late.send(()).unwrap();
    w.render();
    assert!(w.find(&row).is_some());
    w.press("batch-toggle");
    assert_eq!(w.label("batch-count"), "Selected: 0 · Off page: 0");
    let page = fetch_page(by_title(), &state).unwrap();
    let survivors: Vec<_> = page.items.iter().map(|p| &p.id).collect();
    assert_eq!(survivors, [&ids[0], &ids[1], &next]);
}

#[test]
fn deleting_the_last_prompt_leaves_batch_only_after_unfiltered_confirmation() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let id = add(&state, "Only");
    let mut window = Window::with_context(
        state.state.clone(),
        SearchQuery::default(),
        desktop(nsh_core::platform::Os::Windows),
    );
    let row = format!("prompt-row-{id}");
    window.press("batch-toggle");
    window.invoke(&row);
    window.press("filter-favorites");
    window.until(|w| w.find("search-reset").is_some());
    assert_eq!(window.label("batch-count"), "Selected: 0 · Off page: 0");
    window.press("batch-page");
    window.press("batch-delete");
    assert!(window.find("organize-dialog").is_none());
    window.press("search-reset");
    window.until(|w| w.find(&row).is_some());
    assert!(!window.label(&row).contains("Selected"));
    window.invoke(&row);
    window.press("batch-delete");
    window.press("organize-confirm");
    window.until(|w| w.text.values().any(|t| t.contains("saved locally")));
    assert!(window.find("batch-toggle").is_none());
    assert!(window.find("sort-updated").is_none());
    assert_eq!(window.focus, Some(window.id("prompt-new")));
}

#[test]
fn resetting_an_empty_batch_does_not_hijack_search_focus() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let id = add(&state, "Only");
    let mut window = Window::with_context(
        state.state.clone(),
        SearchQuery {
            keyword: Some("Only".into()),
            ..Default::default()
        },
        desktop(nsh_core::platform::Os::Windows),
    );
    window.press("batch-toggle");
    window.invoke(&format!("prompt-row-{id}"));
    window.press("batch-delete");
    window.press("organize-confirm");
    window.until(|w| {
        w.find("organize-dialog").is_none()
            && w.find("prompt-list").is_none()
            && w.find("search-reset").is_some()
    });
    assert_eq!(window.label("batch-count"), "Selected: 0 · Off page: 0");
    window.press("search-reset");
    window.until(|w| w.text.values().any(|t| t.contains("saved locally")));
    assert!(window.find("batch-toggle").is_none());
    assert_eq!(window.focus, Some(window.id("search-input")));
}

fn deny_prompt_reads(state: &AppState, read: impl FnOnce()) {
    let pool = state.pool.lock().unwrap().clone().unwrap();
    // Keep all but one connection checked out so the read and the cleanup
    // use the same connection regardless of pool ordering.
    let mut held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    let db = held.pop().unwrap();
    db.authorizer(Some(|ctx: AuthContext<'_>| match ctx.action {
        AuthAction::Read {
            table_name: "prompts",
            ..
        } => Authorization::Deny,
        _ => Authorization::Allow,
    }));
    drop(db);
    read();
    pool.get()
        .unwrap()
        .authorizer(None::<fn(AuthContext<'_>) -> Authorization>);
}

#[test]
fn recovered_empty_sort_returns_focus_only_if_the_toolbar_still_owns_it() {
    use nsh_core::tailwind::state::FOCUSED;

    for move_away in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let state = startup::open(root.path()).unwrap();
        add(&state, "First");
        let clock = Clock::manual(std::time::SystemTime::now());
        let _clock = clock.enter();
        let mut window = Window::with_context(
            state.state.clone(),
            SearchQuery::default(),
            desktop(nsh_core::platform::Os::Windows),
        );
        deny_prompt_reads(&state, || {
            window.type_text("search-input", "absent", 1);
            window.dispatch_search(&clock);
            window.until(|w| w.find("search-retry").is_some());
        });
        let sort = window.id("sort-title");
        window.core.set_states(sort, FOCUSED);
        window.render();
        if move_away {
            // An accessibility invocation need not own keyboard focus.
            window.core.set_states(sort, 0);
            window.core.set_states(window.id("nav-palette"), FOCUSED);
            window.render();
        }
        window.press("sort-title");
        window.until(|w| w.find("search-reset").is_some());
        assert!(window.find("sort-title").is_none());
        assert_eq!(window.focus == Some(window.id("search-input")), !move_away);
    }
}

#[test]
fn failed_paging_keeps_a_keyboard_target_and_retries_the_requested_offset() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 2);
    let mut window = Window::with_context(
        state.state.clone(),
        SearchQuery {
            limit: Some(1),
            ..by_title()
        },
        desktop(nsh_core::platform::Os::Windows),
    );
    deny_prompt_reads(&state, || {
        window.press("page-next");
        window.until(|w| w.find("search-retry").is_some());
        assert_eq!(window.focus, Some(window.id("search-input")));
    });
    window.press("search-retry");
    window.until(|w| w.find(&format!("prompt-row-{}", ids[1])).is_some());
    assert!(window.find(&format!("prompt-row-{}", ids[0])).is_none());
}

#[test]
fn cancelling_creation_during_debounce_returns_to_a_mounted_target() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let clock = Clock::manual(std::time::SystemTime::now());
    let _clock = clock.enter();
    let mut window = workbench(state.state.clone());
    window.type_text("search-input", "pending", 1);
    window.command("mod+n");
    window.until(|w| w.find("editor-title").is_some());
    window.command("escape");
    assert_eq!(window.focus, Some(window.id("prompt-new")));
    window.dispatch_search(&clock);
    window.until(|w| w.find("search-reset").is_some());
    assert_eq!(window.focus, Some(window.id("prompt-new")));
}

#[test]
fn retry_reads_the_same_search_without_exposing_a_database_error() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let id = add(&state, "First");
    let clock = Clock::manual(std::time::SystemTime::now());
    let _clock = clock.enter();
    let mut window = Window::with_context(
        state.state.clone(),
        SearchQuery::default(),
        desktop(nsh_core::platform::Os::Windows),
    );
    let sort = window.id("sort-title");
    deny_prompt_reads(&state, || {
        window.type_text("search-input", "First", 1);
        assert_eq!(
            window.text[&window.id("search-results")],
            "Loading prompts…"
        );
        window.dispatch_search(&clock);
        window.until(|w| w.find("search-retry").is_some());
        assert!(window.text[&window.id("search-results")].starts_with("Could not load prompts"));
        assert_eq!(window.id("sort-title"), sort);
    });
    let input = window.id("search-input");
    window.press("search-retry");
    window.until(|w| w.find(&format!("prompt-row-{id}")).is_some());
    assert_eq!(window.id("search-input"), input);
    assert_eq!(window.focus, Some(input));
}

#[test]
fn no_matches_keep_the_search_until_reset_and_do_not_invite_first_use() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let id = add(&state, "First");
    let mut window = workbench(state.state.clone());
    assert_eq!(window.text[&window.id("search-input")], "absent");
    assert!(window.text.values().any(|t| t.contains("No prompts found")));
    assert!(!window.text.values().any(|t| t.contains("saved locally")));
    assert!(window.find("page-next").is_none());
    window.press("search-reset");
    window.until(|w| w.find(&format!("prompt-row-{id}")).is_some());
    assert_eq!(window.focus, Some(window.id("search-input")));
    assert!(window.find("search-reset").is_none());
}

#[test]
fn first_prompt_replaces_the_invitation_and_returns_focus_on_cancel() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let mut window = Window::with_context(
        state.state.clone(),
        SearchQuery::default(),
        desktop(nsh_core::platform::Os::Windows),
    );
    assert_eq!(window.text[&window.id("search-results")], "No prompts yet");
    assert!(window.text.values().any(|t| t.contains("saved locally")));
    for id in ["sort-updated", "batch-toggle", "page-next", "search-reset"] {
        assert!(window.find(id).is_none(), "{id}");
    }
    window.press("prompt-new");
    window.until(|w| w.find("editor-title").is_some());
    window.command("escape");
    assert_eq!(window.focus, Some(window.id("prompt-new")));
    window.press("prompt-new");
    window.until(|w| w.find("editor-title").is_some());
    window.type_text("editor-title", "First", 1);
    window.type_text("editor-message-0", "Example", 1);
    window.press("editor-save");
    window.until(|w| w.text.values().any(|t| t == "Saved"));
    window.press("editor-close");
    window.until(|w| w.find("prompt-list").is_some());
    assert!(window.find("sort-updated").is_some());
    assert!(window.find("batch-toggle").is_some());
    assert!(!window.text.values().any(|t| t.contains("saved locally")));
    assert_eq!(window.focus, Some(window.id("prompt-new")));
}

#[test]
fn empty_library_shortcuts_work_without_a_focused_row_and_inside_search() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let mut window = workbench(state.state.clone());
    window.command("mod+n");
    window.until(|w| w.find("editor-title").is_some());
    window.command("escape");
    window.command("mod+f");
    assert_eq!(window.focus, Some(window.id("search-input")));
    window.command("mod+n");
    window.until(|w| w.find("editor-title").is_some());
    assert!(window.find("editor-confirm").is_none());
}

#[test]
fn mac_palette_uses_command_for_the_opener_and_action_hints() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let mut window = Window::with_context(
        state.state.clone(),
        by_title(),
        desktop(nsh_core::platform::Os::MacOs),
    );
    assert!(window.binding("ctrl+k", false).is_none());
    window.command("cmd+k");
    for name in ["nav-palette", "palette-new", "palette-theme"] {
        let hint = window.nodes[&window.id(name)]
            .accessibility
            .hint
            .as_deref()
            .unwrap();
        assert!(hint.contains('⌘'), "{hint}");
    }
}

#[test]
fn rail_opens_a_focused_palette_with_five_results_outside_the_library_filter() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    seed(&state, 7);
    let mut window = workbench(state.state.clone());
    window.press("nav-palette");
    window.until(|w| w.titles("palette-prompt-").len() == 5);
    assert_eq!(window.focus, Some(window.id("palette-input")));
    assert!(window.titles("prompt-row-").is_empty());
    assert_eq!(window.label("command-palette"), "Command palette");
}

#[test]
fn eighty_movements_reveal_the_announced_option_without_moving_focus_or_leaking_shortcuts() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    seed(&state, 6);
    let mut window = workbench(state.state.clone());
    window.press("nav-palette");
    window.until(|w| w.titles("palette-prompt-").len() == 5);
    let input = window.id("palette-input");
    let list = window.id("palette-list");
    let (_, content, frame, _) = window.core.scroll_listener(list).unwrap();
    let height = content.height.0 / 9.;
    assert!(height > 0. && frame.height.0 < content.height.0);
    assert_eq!(window.label("palette-input"), "Search all prompts");
    assert_eq!(window.binding("enter", true), None);
    assert!(window.binding("down", true).is_some());
    for key in ["mod+n", "mod+s", "mod+shift+l", "mod+k"] {
        assert_eq!(window.binding(key, false), None, "{key}");
    }
    for i in 0..80 {
        let step = i % 16;
        let expected = if step < 8 { step + 1 } else { 15 - step };
        window.command(if step < 8 { "down" } else { "up" });
        let offset = window.scroll.get(&list).copied().unwrap_or(0.);
        let top = expected as f32 * height - offset;
        assert!(
            top >= -0.5 && top + height <= frame.height.0 + 0.5,
            "step {i}: {top}"
        );
        assert_eq!(window.focus, Some(input));
        let rows: Vec<_> = window
            .order
            .iter()
            .copied()
            .filter(|id| {
                window
                    .nodes
                    .get(id)
                    .is_some_and(|p| p.accessibility.role == AccessibilityRole::Option)
            })
            .collect();
        let chosen = rows[expected];
        assert!(window.nodes[&chosen].accessibility.state.selected);
        assert!(window.nodes[&chosen].accessibility.label.is_some());
        assert_eq!(
            window.nodes[&input].accessibility.active_descendant,
            Some(chosen)
        );
    }
    window.command("escape");
    assert!(window.find("command-palette").is_none());
    assert_eq!(window.focus, Some(window.id("nav-palette")));
}

#[test]
fn committed_ime_replaces_rapid_edits_and_empty_results_still_offer_commands() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let clock = Clock::manual(std::time::SystemTime::now());
    let _clock = clock.enter();
    let prompt = prompt_create(
        PromptCreate {
            title: "中文".into(),
            user_prompt: "fixture".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let mut window = workbench(state.state.clone());
    window.command("mod+k");
    let input = window.id("palette-input");
    window.type_text("palette-input", "old", 1);
    window.type_text("palette-input", "older", 2);
    window.compose(true);
    window.type_text("palette-input", "中文", 3);
    assert_eq!(window.binding("enter", false), None);
    assert_eq!(window.binding("escape", false), None);
    assert!(window.core.next_task_timer().is_none());
    window.compose(false);
    window.dispatch_search(&clock);
    window.until(|w| w.titles("palette-prompt-") == [prompt.id.as_str()]);
    assert_eq!(window.id("palette-input"), input);
    window.type_text("palette-input", "missing", 4);
    window.dispatch_search(&clock);
    window.until(|w| {
        w.find("palette-status")
            .is_some_and(|id| w.text[&id] == "No matching prompts")
    });
    assert!(window.titles("palette-prompt-").is_empty());
    window.command("enter");
    window.until(|w| w.find("editor-title").is_some());
    assert!(window.find("command-palette").is_none());
}

#[test]
fn a_keyboard_command_is_available_during_search_and_stays_selected_when_hits_arrive() {
    for resolve in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let state = startup::open(root.path()).unwrap();
        let clock = Clock::manual(std::time::SystemTime::now());
        let _clock = clock.enter();
        add(&state, "Findable");
        let mut window = workbench(state.state.clone());
        window.command("mod+k");
        window.type_text("palette-input", "Findable", 1);
        window.command("enter");
        assert!(window.find("command-palette").is_some());
        for _ in 0..4 {
            window.command("down");
        }
        if resolve {
            window.dispatch_search(&clock);
            window.until(|w| w.titles("palette-prompt-").len() == 1);
        }
        assert!(
            window.nodes[&window.id("palette-theme")]
                .accessibility
                .state
                .selected
        );
        let before = settings_get(&state).unwrap().theme;
        window.command("enter");
        assert!(window.find("command-palette").is_none());
        window.until(|_| settings_get(&state).unwrap().theme != before);
    }
}

#[test]
fn a_view_action_acquired_during_search_still_switches_view_after_results_arrive() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let clock = Clock::manual(std::time::SystemTime::now());
    let _clock = clock.enter();
    for i in 0..5 {
        add(&state, &format!("Findable {i}"));
    }
    let mut window = Window::with_context(
        state.state.clone(),
        SearchQuery::default(),
        desktop(nsh_core::platform::Os::Windows),
    );
    assert_eq!(window.titles("prompt-row-").len(), 5);
    window.command("mod+k");
    window.type_text("palette-input", "Findable", 1);
    let target = window.id("palette-view");
    window.dispatch_search(&clock);
    window.until(|w| w.titles("palette-prompt-").len() == 5);
    window
        .core
        .component_event(target, EventKind::Press, &EventPayload::None);
    window.render();
    assert_eq!(window.titles("prompt-card-").len(), 5);
    assert!(window.find("prompt-editor").is_none());
    assert!(window.find("command-palette").is_none());
}

#[test]
fn suggestions_never_need_a_total_or_prompt_content_projection() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    seed(&state, 7);
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let mut held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    let db = held.pop().unwrap();
    db.authorizer(Some(|context: AuthContext<'_>| match context.action {
        AuthAction::Function { function_name } if function_name.eq_ignore_ascii_case("count") => {
            Authorization::Deny
        }
        AuthAction::Read {
            table_name: "prompts",
            column_name: "user_prompt" | "system_prompt" | "description",
        } => Authorization::Deny,
        _ => Authorization::Allow,
    }));
    drop(db);
    for keyword in ["", " Atlas ", "synthetic"] {
        let results = prompt_suggestions(keyword, &state).unwrap();
        assert_eq!(results.len(), 5);
        assert!(results.iter().all(|row| row.title.starts_with("Atlas")));
    }
}

#[test]
fn a_slow_old_query_cannot_publish_over_a_new_query_or_a_reopened_palette() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let clock = Clock::manual(std::time::SystemTime::now());
    let _clock = clock.enter();
    let previous = add(&state, "Previous");
    let current = add(&state, "Current");
    let mut window = workbench(state.state.clone());
    let pool = state.pool.lock().unwrap().clone().unwrap();
    for reopen in [false, true] {
        window.command("mod+k");
        window.until(|w| w.titles("palette-prompt-").len() == 2);
        let mut held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
        let db = held.pop().unwrap();
        let (entered, started) = mpsc::channel();
        let (release, gate) = mpsc::channel();
        let mut gate = Some(std::sync::Mutex::new(gate));
        db.authorizer(Some(move |context: AuthContext<'_>| {
            if matches!(
                context.action,
                AuthAction::Read {
                    table_name: "prompts",
                    column_name: "title"
                }
            ) && let Some(gate) = gate.take()
            {
                entered.send(()).unwrap();
                if gate
                    .into_inner()
                    .unwrap()
                    .recv_timeout(Duration::from_secs(5))
                    .is_err()
                {
                    return Authorization::Deny;
                }
            }
            Authorization::Allow
        }));
        drop(db);
        window.type_text("palette-input", "Previous", 1);
        window.dispatch_search(&clock);
        started.recv_timeout(Duration::from_secs(5)).unwrap();
        drop(held.pop().unwrap());
        if reopen {
            window.command("escape");
            assert!(window.find("palette-input").is_none());
            window.command("mod+k");
        }
        window.type_text("palette-input", "Current", 2);
        window.dispatch_search(&clock);
        window.until(|w| w.titles("palette-prompt-") == [current.as_str()]);
        release.send(()).unwrap();
        // Acquiring both remaining connections proves the old worker has
        // completed its SQLite read before the final UI drain.
        held.push(pool.get().unwrap());
        held.push(pool.get().unwrap());
        window.render();
        assert_eq!(window.titles("palette-prompt-"), [current.as_str()]);
        assert!(window.find(&format!("palette-prompt-{previous}")).is_none());
        window.command("escape");
    }
}

#[test]
fn switching_an_edited_prompt_off_page_obeys_keep_failed_save_save_and_discard() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let first = add(&state, "Alpha");
    let second = add(&state, "Beta");
    let target = format!("palette-prompt-{second}");
    let origin = format!("prompt-row-{first}");
    let mut window = Window::with_context(
        state.state.clone(),
        SearchQuery {
            limit: Some(1),
            ..by_title()
        },
        desktop(nsh_core::platform::Os::Windows),
    );
    assert_eq!(window.titles("prompt-row-"), [first.as_str()]);
    window.key(&origin, "Enter");
    window.until(|w| w.find("editor-title").is_some());
    let draft = window.id("editor-title");
    window.type_text("editor-title", "Alpha changed", 1);
    let choose = |window: &mut Window| {
        window.command("mod+k");
        assert!(window.binding("mod+s", false).is_none());
        assert!(window.binding("mod+n", false).is_none());
        window.until(|w| w.find(&target).is_some());
        window.press(&target);
        assert!(window.find("editor-confirm").is_some());
    };
    choose(&mut window);
    window.press("editor-cancel");
    assert_eq!(window.id("editor-title"), draft);
    choose(&mut window);
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let mut held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    let db = held.pop().unwrap();
    db.execute_batch("CREATE TEMP TRIGGER reject_save BEFORE UPDATE ON prompts BEGIN SELECT RAISE(ABORT, 'fixture'); END").unwrap();
    drop(db);
    window.press("editor-confirm-save");
    window.until(|w| w.text.values().any(|t| t.contains("Couldn’t save")));
    assert_eq!(window.id("editor-title"), draft);
    assert_eq!(prompt_get(first.clone(), &state).unwrap().title, "Alpha");
    pool.get()
        .unwrap()
        .execute_batch("DROP TRIGGER reject_save")
        .unwrap();
    drop(held);
    choose(&mut window);
    window.press("editor-confirm-save");
    window.until(|w| w.find("editor-title").is_some_and(|id| id != draft));
    assert_eq!(window.text[&window.id("editor-title")], "Beta");
    assert_eq!(
        prompt_get(first.clone(), &state).unwrap().title,
        "Alpha changed"
    );
    window.type_text("editor-title", "Unsaved beta", 1);
    window.command("mod+k");
    window.press("palette-new");
    window.press("editor-discard");
    assert_eq!(window.label("prompt-editor"), "New prompt");
    assert_eq!(prompt_get(second, &state).unwrap().title, "Beta");
    window.command("escape");
    window.until(|w| w.find(&origin).is_some_and(|id| w.focus == Some(id)));
    assert!(window.label(&origin).contains("Selected"));
}

#[test]
fn a_failed_save_never_replays_an_old_view_change_after_an_unrelated_close() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    seed(&state, 1);
    let mut window = Window::with_context(
        state.state.clone(),
        by_title(),
        desktop(nsh_core::platform::Os::Windows),
    );
    window.press("prompt-new");
    window.until(|w| w.find("editor-title").is_some());
    window.type_text("editor-title", "Draft", 1);
    window.type_text("editor-message-0", "Synthetic", 1);
    window.command("mod+k");
    window.press("palette-view");
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let held: Vec<_> = (1..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    pool.get().unwrap().execute_batch("CREATE TEMP TRIGGER reject_insert BEFORE INSERT ON prompts BEGIN SELECT RAISE(ABORT, 'fixture'); END").unwrap();
    window.press("editor-confirm-save");
    window.until(|w| w.text.values().any(|t| t.contains("Couldn’t save")));
    drop(held);
    window.command("escape");
    window.press("editor-discard");
    assert!(window.find("prompt-list").is_some());
    assert!(window.find("prompt-grid").is_none());
}

#[test]
fn an_epoch_change_between_publication_and_activation_cannot_open_an_old_hit() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    add(&state, "Saved");
    let mut window = workbench(state.state.clone());
    window.command("mod+k");
    window.until(|w| w.titles("palette-prompt-").len() == 1);
    security_lock(&state).unwrap();
    window.command("enter");
    assert!(window.find("command-palette").is_none());
    assert!(window.find("editor-notice").is_none());
    assert!(window.find("prompt-editor").is_none());
}

#[test]
fn library_commands_only_leave_a_dirty_editor_after_approval() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    seed(&state, 1);
    let mut window = workbench(state.state.clone());
    window.press("prompt-new");
    window.until(|w| w.find("editor-title").is_some());
    window.type_text("editor-title", "Draft", 1);
    let draft = window.id("editor-title");
    window.command("mod+k");
    window.press("palette-view");
    window.press("editor-cancel");
    assert_eq!(window.id("editor-title"), draft);
    window.command("mod+k");
    window.press("palette-favorites");
    window.press("editor-discard");
    window.until(|w| !w.titles("prompt-row-").is_empty());
    assert!(window.find("prompt-editor").is_none());
    assert!(
        window.nodes[&window.id("filter-favorites")]
            .accessibility
            .state
            .selected
    );
    assert_eq!(prompt_counts(&state).unwrap().total, 1);
}

#[test]
fn first_press_after_ask_reaches_the_focused_filter_close() {
    use nsh_core::tailwind::state::FOCUSED;

    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let mut window = workbench(state.state.clone());
    window.core.set_viewport(size(px(720.), px(600.)));
    window.render();
    for keyboard in [true, false] {
        window.press("nav-context");
        let close = window.id("nav-context-close");
        window.core.set_states(close, FOCUSED);
        window.render();
        window.request_close();
        let cancel = window.id("window-cancel");
        window.core.set_states(close, 0);
        window.core.set_states(cancel, FOCUSED);
        window.render();
        if keyboard {
            window.command("escape");
        } else {
            window.press("window-cancel");
        }
        assert_eq!(window.id("nav-context-close"), close);
        assert_eq!(window.focus, Some(close));
        window.core.set_states(close, FOCUSED);
        window.render();
        window.press("nav-context-close");
        assert!(window.find("nav-context-close").is_none());
        assert_eq!(window.focus, Some(window.id("nav-context")));
    }
}

#[test]
fn late_release_after_ask_does_not_discard_a_draft() {
    use nsh_core::{TouchPhase, tailwind::state::FOCUSED};

    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let mut window = workbench(state.state.clone());
    window.command("mod+n");
    window.until(|w| w.find("editor-title").is_some());
    window.type_text("editor-title", "Keep this", 1);
    window.type_text("editor-message-0", "Unchanged", 1);
    let title = window.id("editor-title");
    window.command("escape");
    let keep = window.id("editor-cancel");
    let discard = window.id("editor-discard");
    // A pointer can be down on a different control from the keyboard stop.
    window.core.set_states(keep, FOCUSED);
    window.render();
    let at = window.core.measure(discard).unwrap().page;
    window.pointer(discard, TouchPhase::Start, at);
    window.request_close();
    window.command("escape");
    window.pointer(discard, TouchPhase::End, at);
    window.press("editor-discard");
    assert_eq!(window.id("editor-cancel"), keep);
    window.press("editor-cancel");
    assert_eq!(window.id("editor-title"), title);
    window.press("editor-save");
    window.until(|w| w.text.values().any(|text| text == "Saved"));
    let hit = prompt_suggestions("Keep this", &state).unwrap().remove(0);
    assert_eq!(prompt_get(hit.id, &state).unwrap().user_prompt, "Unchanged");
}

#[test]
fn overlay_window_close_returns_to_the_covered_unsaved_confirmation() {
    use nsh_core::tailwind::state::FOCUSED;

    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let mut window = workbench(state.state.clone());
    window.command("mod+n");
    window.until(|w| w.find("editor-title").is_some());
    window.type_text("editor-title", "Keep me", 1);
    window.type_text("editor-message-0", "Not discarded", 1);
    window.command("escape");
    let keep = window.id("editor-cancel");
    for keyboard in [true, false] {
        window.core.set_states(keep, FOCUSED);
        window.render();
        window.request_close();
        let cancel = window.id("window-cancel");
        assert_eq!(window.focus, Some(cancel));
        assert!(window.binding("mod+s", false).is_none());
        assert!(window.binding("mod+k", false).is_none());
        window.core.set_states(keep, 0);
        window.core.set_states(cancel, FOCUSED);
        window.render();
        if keyboard {
            window.command("escape");
        } else {
            window.press("window-cancel");
        }
        assert!(window.find("window-dialog").is_none());
        assert_eq!(window.id("editor-cancel"), keep);
        assert_eq!(window.focus, Some(keep));
    }
    window.core.set_states(keep, FOCUSED);
    window.render();
    window.press("editor-cancel");
    assert!(window.find("editor-confirm").is_none());
    window.command("escape");
    assert!(window.find("editor-confirm").is_some());
    window.command("escape");
    assert!(window.find("editor-confirm").is_none());
    assert_eq!(prompt_counts(&state).unwrap().total, 0);
    window.press("editor-save");
    window.until(|w| w.text.values().any(|text| text == "Saved"));
    let hit = prompt_suggestions("Keep me", &state).unwrap().remove(0);
    assert_eq!(
        prompt_get(hit.id, &state).unwrap().user_prompt,
        "Not discarded"
    );
}

#[test]
fn overlay_preview_owns_settings_keys_until_the_last_cancel() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let mut window = workbench(state.state.clone());
    window.press("nav-settings");
    press_label(&mut window, "Data directory");
    window.until(|w| {
        w.nodes
            .values()
            .any(|props| props.accessibility.label.as_deref() == Some("Preview change"))
    });
    let id = |w: &Window, label: &str| {
        w.nodes
            .iter()
            .find_map(|(id, props)| {
                (props.accessibility.label.as_deref() == Some(label)).then_some(*id)
            })
            .unwrap_or_else(|| panic!("missing {label}"))
    };
    let path = state.paths.data.to_string_lossy();
    let input = id(&window, "New folder (absolute path)");
    window.core.input_changed(input, &path, 1);
    window.core.component_event(
        input,
        EventKind::ChangeText,
        &EventPayload::Text {
            text: path.into_owned(),
            count: 1,
        },
    );
    window.render();
    let preview = id(&window, "Preview change");
    press_label(&mut window, "Preview change");
    window.until(|w| w.find("maintenance-confirmation").is_some());
    assert!(
        window
            .text
            .values()
            .any(|s| s == "This is already the active folder.")
    );
    let cancel = id(&window, "Cancel");
    assert_eq!(window.focus, Some(cancel));
    assert!(window.binding("mod+k", false).is_none());
    assert!(window.binding("mod+n", false).is_none());
    window.request_close();
    window.command("escape");
    assert!(window.find("window-dialog").is_none());
    assert_eq!(id(&window, "Cancel"), cancel);
    window.command("escape");
    assert_eq!(window.focus, Some(preview));
    assert_eq!(id(&window, "Preview change"), preview);
    window.command("mod+k");
    assert_eq!(window.focus, Some(window.id("palette-input")));
}

#[test]
fn a_result_opens_above_the_current_destination_and_escape_returns_there() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    add(&state, "Remote page");
    let mut window = workbench(state.state.clone());
    window.press("nav-dashboard");
    window.press("nav-palette");
    window.until(|w| w.titles("palette-prompt-").len() == 1);
    window.command("enter");
    window.until(|w| w.find("editor-title").is_some());
    assert_eq!(window.text[&window.id("editor-title")], "Remote page");
    window.command("escape");
    assert!(window.find("search-input").is_none());
    assert!(
        window.nodes[&window.id("nav-dashboard")]
            .accessibility
            .state
            .selected
    );
    assert_eq!(window.focus, Some(window.id("nav-palette")));
}

#[test]
fn keyboard_dismissal_restores_the_origin_but_not_a_recycled_cell() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 3);
    let (release, gate) = tokio::sync::watch::channel(());
    let mut window = Window::with_context(
        state.state.clone(),
        by_title(),
        desktop(nsh_core::platform::Os::Windows).with(gate),
    );
    let row = window.id(&format!("prompt-row-{}", ids[1]));
    window
        .core
        .set_states(row, nsh_core::tailwind::state::FOCUSED);
    window.render();
    window.command("mod+k");
    window.command("escape");
    assert_eq!(window.focus, Some(row));
    window.command("mod+k");
    // A pending refresh remounts the page under the dialog.
    release.send(()).unwrap();
    window.render();
    assert!(!window.nodes.contains_key(&row));
    window.command("escape");
    assert_eq!(window.focus, Some(window.id("nav-palette")));
}

#[test]
fn overlay_window_close_skips_a_recycled_row_after_refresh() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 3);
    let (release, gate) = tokio::sync::watch::channel(());
    let mut window = Window::with_context(
        state.state.clone(),
        by_title(),
        desktop(nsh_core::platform::Os::Windows).with(gate),
    );
    let row = window.id(&format!("prompt-row-{}", ids[1]));
    window
        .core
        .set_states(row, nsh_core::tailwind::state::FOCUSED);
    window.render();
    window.request_close();
    release.send(()).unwrap();
    window.render();
    assert!(!window.nodes.contains_key(&row));
    window.command("escape");
    assert_eq!(window.focus, Some(window.id("search-input")));
}

#[test]
fn dashboard_and_settings_can_launch_all_four_commands() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    seed(&state, 2);
    let mut window = workbench(state.state.clone());
    for destination in ["nav-dashboard", "nav-settings"] {
        window.press(destination);
        window.command("mod+k");
        window.command("escape");
        assert!(window.find("search-input").is_none());
        let previous = settings_get(&state).unwrap().theme;
        window.press("nav-palette");
        window.press("palette-theme");
        window.until(|_| settings_get(&state).unwrap().theme != previous);
        assert!(window.find("search-input").is_none());
        window.command("mod+k");
        window.press("palette-favorites");
        window.until(|w| w.titles("prompt-row-").len() + w.titles("prompt-card-").len() == 2);
        assert!(
            window.nodes[&window.id("filter-favorites")]
                .accessibility
                .state
                .selected
        );
        let layout = if window.find("prompt-grid").is_none() {
            "prompt-grid"
        } else {
            "prompt-list"
        };
        window.press(destination);
        window.press("nav-palette");
        window.press("palette-view");
        window.until(|w| w.find(layout).is_some());
        window.press(destination);
        window.command("mod+k");
        window.press("palette-new");
        window.until(|w| w.find("editor-title").is_some());
        window.command("escape");
        assert!(window.find("prompt-editor").is_none());
    }
}
