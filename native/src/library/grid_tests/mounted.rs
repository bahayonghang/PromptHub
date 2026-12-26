use std::{collections::HashMap, sync::mpsc};

use super::*;
use nsh_core::{
    ApproxTextEngine, Checked, Command, Core, EventKind, EventPayload, MountItem, NodeId,
    ViewProps,
    element::{EngineContext, JsEvent, Root},
};
use prompthub_core::{
    commands::prompt::prompt_counts,
    models::{SortField, SortOrder},
};

// Mount the production library in NSH, without a desktop window, tray, or
// system clipboard. Inspect the same frame and accessibility operations
// handed to the native adapter, not a second model of the library.
struct Fixture {
    state: Arc<AppState>,
    query: SearchQuery,
}

impl Component for Fixture {
    type Props = ();
    type Event = NoEvent;

    fn view(_: (), _: Scope<NoEvent>) -> impl IntoElement {
        let fixture = engine_context::<Fixture>().unwrap();
        let page = fetch_page(fixture.query.clone(), &fixture.state).unwrap();
        let settings = signal(Rc::new(Settings::default()));
        let reading = signal(Reading::default());
        let surface = Surface {
            host: window::Host::new(),
            session: signal_with(None, SignalEquals::Never),
            settings,
            language: computed(|| "en"),
            design: system_design(settings, reading),
            selected: signal(None),
            display: signal_with(
                Screen::Ready {
                    page,
                    refreshed: false,
                },
                SignalEquals::Never,
            ),
        };
        let panel = Panel {
            host: surface.host,
            owner: Owner::current(),
            state: fixture.state.clone(),
            runtime: Arc::default(),
            settings,
            design: surface.design,
            language: surface.language,
            saving: signal(false),
            reading,
            maintenance_busy: signal(false),
            data_recovery: true,
        };
        let live = Session::new(panel, surface);
        live.search.borrow_mut().view.scope(fixture.query.clone());
        live.context
            .counts
            .value
            .set(Load::Ready(prompt_counts(&fixture.state).unwrap()));
        live.context.types.value.set(Load::Ready(
            prompthub_core::commands::prompt_type::prompt_type_list(&fixture.state).unwrap(),
        ));
        surface.session.set(Some(live.clone()));
        if engine_context::<crate::copy::Clipboard>().is_some() {
            surface.ready(None);
        }
        if let Some(delay) = engine_context::<tokio::sync::watch::Receiver<()>>() {
            let (read, query) = live.search.borrow_mut().request(&fixture.state).unwrap();
            let result = fetch_page(query, &fixture.state);
            let mut signal = (*delay).clone();
            let state = fixture.state.clone();
            spawn(async move {
                signal.changed().await.unwrap();
                Screen::deliver(read, &state, surface.display, result, false, |_| {});
            });
        }
        view()
            .size_full()
            .flex_row()
            .child(
                view()
                    .w(px(200.))
                    .child(live.filters(surface.copy(), surface.design.get().colors)),
            )
            .child(live.results())
            .child(live.copy.overlay())
            .child(live.editor.overlay())
    }
}

struct Window {
    core: Core<ApproxTextEngine>,
    nodes: HashMap<NodeId, Box<ViewProps>>,
    bindings: Arc<nsh_core::keymap::Keymap>,
    order: Vec<NodeId>,
    focus: Option<NodeId>,
    scroll: HashMap<NodeId, f32>,
    text: HashMap<NodeId, String>,
    wake: mpsc::Receiver<()>,
    _runtime: tokio::runtime::Runtime,
}

impl Window {
    fn new(state: Arc<AppState>, query: SearchQuery) -> Self {
        Self::with_context(state, query, EngineContext::default())
    }

    fn with_context(state: Arc<AppState>, query: SearchQuery, context: EngineContext) -> Self {
        let context = context.with(Fixture { state, query });
        let _entered = context.enter();
        let mut core = Core::new(ApproxTextEngine, size(px(1200.), px(800.)));
        core.set_environment(nsh_core::element::Environment {
            os: nsh_core::platform::Os::Windows,
            idiom: nsh_core::platform::Idiom::Desktop,
            ..Default::default()
        });
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        core.set_task_runtime(runtime.handle().clone());
        let (send, wake) = mpsc::channel();
        core.set_task_notify(Arc::new(move || {
            let _ = send.send(());
        }));
        core.set_tree_order_tracking(true);
        core.mount_root(&Root::new::<Fixture>(|| ()));
        let mut window = Self {
            core,
            nodes: HashMap::new(),
            bindings: Arc::default(),
            order: vec![],
            focus: None,
            scroll: HashMap::new(),
            text: HashMap::new(),
            wake,
            _runtime: runtime,
        };
        window.render();
        window
    }

    fn render(&mut self) {
        for _ in 0..16 {
            self.core.run_component_tasks();
            let batch = self.core.commit();
            let mut events = vec![];
            self.core.take_events(&mut events);
            if batch.is_none() && events.is_empty() {
                return;
            }
            for item in batch.into_iter().flat_map(|batch| batch.items) {
                match item {
                    MountItem::TreeOrder(ids) => self.order = ids,
                    MountItem::Keymap(map) => self.bindings = map,
                    MountItem::Text { id, text, .. } => {
                        self.text.insert(id, text.text.clone());
                    }
                    MountItem::Command {
                        id,
                        command: Command::ScrollTo { y, .. },
                    } => {
                        self.scroll.insert(id, y.0);
                    }
                    MountItem::ViewProps { id, props } => {
                        self.nodes.insert(id, props);
                    }
                    MountItem::AccessibilityLabel { id, label } => {
                        self.nodes.get_mut(&id).unwrap().accessibility.label = label
                    }
                    MountItem::Delete { id } => {
                        self.nodes.remove(&id);
                        self.text.remove(&id);
                    }
                    MountItem::Command {
                        id,
                        command: Command::Focus | Command::FocusInPlace,
                    } => self.focus = Some(id),
                    _ => {}
                }
            }
            for event in events {
                match event {
                    JsEvent::Event(id, kind, data) => {
                        self.core.component_event(id, kind, &data);
                    }
                    JsEvent::LayoutListener {
                        host,
                        id,
                        listener,
                        frame,
                    } => self.core.component_layout(host, id, &listener, frame),
                    _ => {}
                }
            }
        }
        panic!("NSH library did not settle");
    }

    fn until(&mut self, ready: impl Fn(&Self) -> bool) {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !ready(self) {
            self.wake
                .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
                .expect("no native publication");
            self.render();
        }
    }

    fn find(&self, name: &str) -> Option<NodeId> {
        self.nodes
            .iter()
            .find_map(|(id, props)| (props.test_id.as_deref() == Some(name)).then_some(*id))
    }

    fn id(&self, name: &str) -> NodeId {
        self.find(name).unwrap_or_else(|| panic!("missing {name}"))
    }

    fn label(&self, name: &str) -> &str {
        self.nodes[&self.id(name)]
            .accessibility
            .label
            .as_deref()
            .unwrap()
    }

    fn press(&mut self, name: &str) {
        self.core
            .component_event(self.id(name), EventKind::Press, &EventPayload::None);
        self.render();
    }

    fn key(&mut self, name: &str, key: &'static str) {
        let mut event = KeyEvent::default();
        event.key = key.into();
        event.default_prevented = true;
        let payload = EventPayload::Key(event);
        self.core
            .component_event(self.id(name), EventKind::KeyDown, &payload);
        self.render();
    }

    fn scroll_to(&mut self, name: &str, offset: f32) {
        let id = self.id(name);
        let position = point(px(0.), px(offset));
        self.core.set_scroll_offset(id, position, 1);
        self.core
            .component_event(id, EventKind::Scroll, &EventPayload::Scroll(position));
        self.render();
    }

    fn titles(&self, prefix: &str) -> Vec<&str> {
        self.order
            .iter()
            .filter_map(|id| self.nodes.get(id)?.test_id.as_deref()?.strip_prefix(prefix))
            .collect()
    }
}

fn seed(state: &AppState, count: usize) -> Vec<String> {
    (0..count)
        .map(|i| {
            prompt_create(
                PromptCreate {
                    title: format!("Atlas {i:02} · {}", "跨语言".repeat(20)),
                    user_prompt: "synthetic content".into(),
                    tags: Some(vec!["alpha".into(), "beta".into(), "gamma".into()]),
                    is_favorite: Some(true),
                    ..Default::default()
                },
                state,
            )
            .unwrap()
            .id
        })
        .collect()
}

mod authoring;

fn by_title() -> SearchQuery {
    SearchQuery {
        sort_by: Some(SortField::Title),
        sort_order: Some(SortOrder::Asc),
        ..Default::default()
    }
}

#[test]
fn remount_retains_identity_order_focus_and_keyboard_and_pointer_favorites() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 7);
    let mut window = Window::new(
        state.state.clone(),
        SearchQuery {
            keyword: Some("Atlas".into()),
            tags: Some(vec!["alpha".into()]),
            ..by_title()
        },
    );
    let row = format!("prompt-row-{}", ids[1]);
    let card = format!("prompt-card-{}", ids[1]);
    let star = format!("prompt-favorite-{}", ids[1]);
    window.press(&row);
    window.press("layout-grid");
    assert_eq!(window.titles("prompt-card-"), ids);
    assert!(window.label(&card).contains("Selected"));
    assert_eq!(window.focus, Some(window.id(&card)));
    assert_eq!(
        window.nodes[&window.id("layout-grid")]
            .accessibility
            .state
            .pressed,
        Some(Checked::True)
    );
    window.key(&card, "f");
    window.until(|w| w.label("filter-favorites") == "Favorites · 6");
    assert!(window.label(&star).starts_with("Add to favorites"));
    window.press("layout-list");
    assert_eq!(window.titles("prompt-row-"), ids);
    assert_eq!(window.focus, Some(window.id(&row)));
    assert!(window.label(&row).contains("Selected"));
    assert!(!window.label(&row).contains("Favorite"));
    window.press(&star);
    window.until(|w| w.label("filter-favorites") == "Favorites · 7");
    assert!(window.label(&row).contains("Favorite"));
    assert!(window.find(&format!("prompt-info-{}", ids[1])).is_none());
    let fresh = fetch_page(by_title(), &state).unwrap();
    assert_eq!(fresh.items[1].usage_count, 0);
    assert!(fresh.items[1].is_favorite);
}

#[test]
fn rejected_favorite_keeps_persisted_star_and_retry_only_reads_affected_metadata() {
    use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
    use std::sync::Mutex;
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 2);
    let mut window = Window::new(state.state.clone(), by_title());
    let star = format!("prompt-favorite-{}", ids[0]);
    let tag = window.id("filter-tag-alpha");
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let mut held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    let db = held.pop().unwrap();
    db.execute_batch("CREATE TEMP TRIGGER reject_favorite BEFORE UPDATE OF is_favorite ON prompts BEGIN SELECT RAISE(ABORT, 'fixture'); END").unwrap();
    drop(db);
    window.press(&star);
    window.until(|w| w.find("favorite-retry").is_some());
    assert!(window.label(&star).starts_with("Remove from favorites"));
    assert_eq!(window.label("filter-favorites"), "Favorites · 2");
    assert!(fetch_page(by_title(), &state).unwrap().items[0].is_favorite);

    let db = pool.get().unwrap();
    db.execute_batch("DROP TRIGGER reject_favorite").unwrap();
    let reads = Arc::new(Mutex::new(std::collections::BTreeSet::new()));
    let trace = reads.clone();
    db.authorizer(Some(move |event: AuthContext<'_>| {
        if let AuthAction::Read { table_name, .. } = event.action {
            trace.lock().unwrap().insert(table_name.to_owned());
        }
        Authorization::Allow
    }));
    drop(db);
    window.press("favorite-retry");
    window.until(|w| w.label("filter-favorites") == "Favorites · 1");
    assert!(window.find("favorite-retry").is_none());
    assert!(window.label(&star).starts_with("Add to favorites"));
    assert_eq!(window.id("filter-tag-alpha"), tag);
    let tables = reads.lock().unwrap();
    assert!(tables.contains("prompts") && tables.contains("prompt_versions"));
    for unrelated in [
        "json_each",
        "folders",
        "prompt_type_definitions",
        "prompt_references",
    ] {
        assert!(!tables.contains(unrelated), "unexpected read: {unrelated}");
    }
}

#[test]
fn removing_the_final_favorite_on_a_later_page_selects_the_nearest_survivor() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 3);
    let mut window = Window::new(
        state.state.clone(),
        SearchQuery {
            is_favorite: Some(true),
            limit: Some(2),
            offset: Some(2),
            ..by_title()
        },
    );
    window.press("layout-grid");
    let last = format!("prompt-card-{}", ids[2]);
    window.press(&last);
    window.key(&last, "f");
    let survivor = format!("prompt-card-{}", ids[1]);
    window.until(|w| w.find(&survivor).is_some());
    assert_eq!(window.label("filter-favorites"), "Favorites · 2");
    assert_eq!(window.titles("prompt-card-"), ids[..2]);
    assert!(window.label(&survivor).contains("Selected"));
    assert_eq!(
        window.text[&window.id("search-results")],
        LibraryText::for_tag("en").page_range(1, 2, 2)
    );
    assert_eq!(window.focus, Some(window.id(&survivor)));
    window.press("layout-list");
    assert_eq!(window.titles("prompt-row-"), ids[..2]);
    assert!(
        window
            .label(&format!("prompt-row-{}", ids[1]))
            .contains("Selected")
    );
}

#[test]
fn a_scrolled_page_keeps_the_anchor_and_fractional_offset_across_a_round_trip() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 42);
    let mut window = Window::new(state.state.clone(), by_title());
    let list = window.id("prompt-list");
    let (_, content, _, _) = window.core.scroll_listener(list).unwrap();
    let row_height = content.height.0 / 42.;
    let original = row_height * 13.25;
    window.scroll_to("prompt-list", original);
    let active = format!("prompt-row-{}", ids[15]);
    window.press(&active);
    window.press("layout-grid");
    let grid = window.id("prompt-grid");
    let (_, cards, _, _) = window.core.scroll_listener(grid).unwrap();
    // 1000-point pane: 3 cards per band. Row 13 lands in band 4.
    let band = cards.height.0 / 14.;
    assert!((window.scroll[&grid] - 4.25 * band).abs() < 1.);
    let card = format!("prompt-card-{}", ids[15]);
    assert_eq!(window.focus, Some(window.id(&card)));
    window.press("layout-list");
    assert!((window.scroll[&window.id("prompt-list")] - original).abs() < 1.);
    assert_eq!(window.focus, Some(window.id(&active)));
    // A move in grid supersedes the saved position, even if the active
    // record is still selected and is now above the viewport.
    window.press("layout-grid");
    window.scroll_to("prompt-grid", 6.25 * band);
    window.press("layout-list");
    assert!((window.scroll[&window.id("prompt-list")] - 18.25 * row_height).abs() < 1.);
}

#[test]
fn grid_arrows_follow_physical_rows_and_do_not_wrap_the_partial_last_band() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 5);
    let mut window = Window::new(state.state.clone(), by_title());
    let card = |i: usize| format!("prompt-card-{}", ids[i]);
    window.press("layout-grid");
    window.press(&card(1));
    window.key(&card(1), "ArrowDown");
    assert!(window.label(&card(4)).contains("Selected"));
    window.key(&card(4), "ArrowDown");
    assert!(window.label(&card(4)).contains("Selected"));
    window.key(&card(4), "ArrowLeft");
    assert!(window.label(&card(3)).contains("Selected"));
    window.key(&card(3), "ArrowUp");
    assert!(window.label(&card(0)).contains("Selected"));
    window.key(&card(0), "End");
    assert!(window.label(&card(4)).contains("Selected"));
}

#[test]
fn late_search_cannot_resurrect_a_removed_favorite_after_a_layout_switch() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 3);
    let (release, gate) = tokio::sync::watch::channel(());
    let mut window = Window::with_context(
        state.state.clone(),
        SearchQuery {
            is_favorite: Some(true),
            ..by_title()
        },
        EngineContext::default().with(gate),
    );
    window.press(&format!("prompt-favorite-{}", ids[0]));
    window.press("layout-grid");
    window.until(|w| w.titles("prompt-card-") == ids[1..]);
    release.send(()).unwrap();
    window.render();
    assert_eq!(release.receiver_count(), 0);
    assert_eq!(window.titles("prompt-card-"), ids[1..]);
    assert_eq!(window.label("filter-favorites"), "Favorites · 2");
    assert!(
        window
            .label(&format!("prompt-card-{}", ids[1]))
            .contains("Selected")
    );
}

#[test]
fn card_disclosure_retains_the_custom_type_pinned_status_and_all_tags() {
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
            title: "Story · 分镜".repeat(40),
            prompt_type: Some("image".into()),
            type_definition_id: Some(custom.id),
            is_pinned: Some(true),
            user_prompt: "synthetic body".into(),
            tags: Some(vec![
                "one".into(),
                "two".into(),
                "three".into(),
                "four".into(),
            ]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let mut window = Window::new(state.state.clone(), by_title());
    window.press("layout-grid");
    let card = format!("prompt-card-{}", prompt.id);
    let name = window.label(&card);
    assert!(name.contains(&prompt.title) && name.contains("Pinned"));
    let visible =
        |needle: &str, window: &Window| window.text.values().any(|text| text.contains(needle));
    assert!(visible("Storyboard", &window));
    assert!(visible("one, two +2", &window));
    window.press(&format!("prompt-details-{}", prompt.id));
    assert!(visible("Type: Storyboard", &window));
    assert!(visible("Tags: one, two, three, four", &window));
    assert!(!visible("synthetic body", &window));
    drop(window);

    // Enter now opens an editable image definition, not the body-free disclosure.
    let mut window = Window::new(state.state.clone(), by_title());
    window.press("layout-grid");
    window.key(&card, "Enter");
    window.until(|w| w.find("editor-body").is_some());
    window.press("editor-metadata");
    window.until(|w| w.find("editor-custom-0").is_some());
    assert_eq!(window.label("editor-custom-0"), "Storyboard · Image");
    for name in ["editor-custom-0", "editor-pin"] {
        assert_eq!(
            window.nodes[&window.id(name)].accessibility.state.pressed,
            Some(Checked::True)
        );
    }
    for (i, tag) in ["one", "two", "three", "four"].iter().enumerate() {
        assert_eq!(
            window.label(&format!("editor-remove-tag-{i}")),
            format!("Remove: {tag}")
        );
    }
}

#[test]
fn updated_sort_reorders_on_save_without_losing_the_selected_prompt() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 2);
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let db = pool.get().unwrap();
    db.execute(
        "UPDATE prompts SET updated_at = CASE id WHEN ?1 THEN 10 ELSE 20 END",
        [&ids[0]],
    )
    .unwrap();
    drop(db);
    let mut window = Window::new(state.state.clone(), SearchQuery::default());
    assert_eq!(
        window.titles("prompt-row-"),
        [ids[1].as_str(), ids[0].as_str()]
    );
    let row = format!("prompt-row-{}", ids[0]);
    window.press(&row);
    window.key(&row, "f");
    window.until(|w| w.titles("prompt-row-") == ids);
    assert_eq!(window.focus, Some(window.id(&row)));
    assert!(window.label(&row).contains("Selected"));
    assert_eq!(window.label("filter-favorites"), "Favorites · 1");
}
