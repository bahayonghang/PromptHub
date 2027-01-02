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

mod browsing;
mod bundle;
mod classification;
mod commands;
mod context_menu;
mod data;
mod filter_bar;
mod trash;
mod trash_toast;

#[derive(Clone, Copy)]
pub(super) enum TypesReply {
    Loading,
    Failed,
    Ready,
}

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
        if let Some(delay) = engine_context::<crate::maintenance::HoldPreview>() {
            provide_context(crate::maintenance::HoldPreview(delay.0.clone()));
        }
        if let Some(delay) = engine_context::<crate::maintenance::HoldBackupList>() {
            provide_context((*delay).clone());
        }
        let page = fetch_page(fixture.query.clone(), &fixture.state).unwrap();
        let initial_offset = page.offset;
        let settings = signal(Rc::new(settings_get(&fixture.state).unwrap()));
        let reading = signal(Reading::default());
        if let Some(updates) = engine_context::<tokio::sync::watch::Receiver<Reading>>() {
            let mut updates = (*updates).clone();
            spawn(async move {
                while updates.changed().await.is_ok() {
                    reading.set(*updates.borrow_and_update());
                }
            });
        }
        let language = engine_context::<&'static str>().map(|v| *v);
        let surface = Surface {
            host: window::Host::new(),
            session: signal_with(None, SignalEquals::Never),
            settings,
            language: computed(move || {
                language.unwrap_or_else(|| settings.with(|s| locale::normalize(&s.language)))
            }),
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
        if let Some(failure) = engine_context::<tokio::sync::watch::Receiver<Option<AppError>>>() {
            surface.display.set(Screen::Loading);
            let mut failure = (*failure).clone();
            spawn(async move {
                failure.changed().await.unwrap();
                let error = failure.borrow_and_update().clone().unwrap();
                surface.display.set(Screen::Failed(error));
                surface.ready(None);
            });
            return workbench::mount(surface).into_element();
        }
        if let Some(receiver) = engine_context::<tokio::sync::watch::Receiver<window::Material>>() {
            let mut updates = (*receiver).clone();
            let initial = *updates.borrow_and_update();
            let material = surface.host.material;
            material.set(initial);
            surface
                .host
                .backdrop_supported
                .set(initial != window::Material::Unsupported);
            spawn(async move {
                while updates.changed().await.is_ok() {
                    let next = *updates.borrow_and_update();
                    material.set(next);
                }
            });
        }
        #[cfg(windows)]
        if let Some(receiver) = engine_context::<tokio::sync::watch::Receiver<bool>>() {
            let mut effects = (*receiver).clone();
            let host = surface.host;
            host.frost.set(*effects.borrow_and_update());
            spawn(async move {
                while effects.changed().await.is_ok() {
                    host.frost.set(*effects.borrow_and_update());
                }
            });
        }
        if let Some(busy) = engine_context::<commands::TrackWrites>() {
            let host = surface.host;
            effect(move || {
                busy.0
                    .store(host.has_submissions(), std::sync::atomic::Ordering::Relaxed)
            });
        }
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
        if let Some(submissions) = engine_context::<data::Submissions>() {
            submissions.observe(&panel);
        }
        // As in startup, install the workbench's focus context before
        // constructing session-owned controls such as the filter close.
        let mounted = engine_context::<commands::Workbench>()
            .map(|_| workbench::mount(surface).into_element());
        let live = Session::new(
            panel,
            surface,
            workbench::NavigationWidth::read(&fixture.state),
        );
        live.search.borrow_mut().view.scope(fixture.query.clone());
        let mut published = fixture.query.clone();
        if initial_offset != published.offset.unwrap_or_default() {
            published.offset = Some(initial_offset);
        }
        live.published_query
            .replace(Some(LibraryQuery::Active(published)));
        live.context
            .counts
            .value
            .set(Load::Ready(prompt_counts(&fixture.state).unwrap()));
        if let Some(updates) = engine_context::<tokio::sync::watch::Receiver<TypesReply>>() {
            let mut updates = (*updates).clone();
            let types = live.context.types.value;
            let state = fixture.state.clone();
            let apply = move |reply: TypesReply| {
                types.set(match reply {
                    TypesReply::Loading => Load::Loading,
                    TypesReply::Failed => Load::Failed,
                    TypesReply::Ready => Load::Ready(
                        prompthub_core::commands::prompt_type::prompt_type_list(&state).unwrap(),
                    ),
                });
            };
            apply(*updates.borrow_and_update());
            spawn(async move {
                while updates.changed().await.is_ok() {
                    apply(*updates.borrow_and_update());
                }
            });
        } else {
            live.context.types.value.set(Load::Ready(
                prompthub_core::commands::prompt_type::prompt_type_list(&fixture.state).unwrap(),
            ));
        }
        live.context.folders.value.set(Load::Ready(Arc::new(
            prompthub_core::commands::folder::folder_list(&fixture.state).unwrap(),
        )));
        surface.session.set(Some(live.clone()));
        if engine_context::<crate::copy::Clipboard>().is_some() {
            surface.ready(None);
        }
        if let Some(delay) = engine_context::<tokio::sync::watch::Receiver<()>>() {
            let (read, query) = live.search.borrow_mut().request(&fixture.state).unwrap();
            let result = fetch_library_page(query, &fixture.state);
            let mut signal = (*delay).clone();
            let state = fixture.state.clone();
            spawn(async move {
                signal.changed().await.unwrap();
                Screen::deliver(read, &state, surface.display, result, false, |_| {});
            });
        }
        if let Some(mounted) = mounted {
            type TrayEvents = tokio::sync::mpsc::UnboundedReceiver<crate::tray::Event>;
            if let Some(events) = engine_context::<std::sync::Mutex<Option<TrayEvents>>>() {
                spawn(surface.tray_events(events.lock().unwrap().take().unwrap()));
            }
            if engine_context::<commands::WatchAccess>().is_some() {
                let mut changes = fixture.state.subscribe_authorization().unwrap();
                spawn(async move {
                    while changes.changed().await.is_ok() {
                        live.revoke_page();
                    }
                });
            }
            surface.ready(None);
            return mounted;
        }
        view()
            .relative()
            .size_full()
            .on_layout({
                let live = live.clone();
                move |bounds: &Bounds<Points>| {
                    if let Some(origin) = live.context_menu.set_viewport(bounds.size) {
                        live.restore_origin(origin);
                    }
                    if let Some(target) = live.filter_bar.set_viewport(bounds.size) {
                        live.restore_filter_trigger(target);
                    }
                }
            })
            .flex_row()
            .child(view().w(px(200.)).child(live.filters(
                surface.copy(),
                surface.design.get().colors,
                computed(|| false),
            )))
            .child(live.results())
            .child(live.toast_overlay())
            .child(live.duplicate_notice_overlay())
            .child(live.organization_dialog())
            .child(live.duplicate_dialog())
            .child(dynamic({
                let live = live.clone();
                move || live.trash_detail_dialog()
            }))
            .child(dynamic({
                let live = live.clone();
                move || live.trash_confirm_dialog()
            }))
            .child(live.context_menu_overlay())
            .child(live.filter_popover_overlay())
            .child(live.copy.overlay())
            .child(live.editor.overlay())
            .into_element()
    }
}

fn press_label(window: &mut Window, label: &str) {
    let id = window
        .nodes
        .iter()
        .find_map(|(id, props)| {
            (props.accessibility.label.as_deref() == Some(label)).then_some(*id)
        })
        .unwrap_or_else(|| panic!("missing {label}"));
    assert!(
        window
            .core
            .component_event(id, EventKind::Press, &EventPayload::None)
    );
    window.render();
}

struct Window {
    core: Core<ApproxTextEngine>,
    nodes: HashMap<NodeId, Box<ViewProps>>,
    bindings: Arc<nsh_core::keymap::Keymap>,
    order: Vec<NodeId>,
    focus: Option<NodeId>,
    scroll: HashMap<NodeId, f32>,
    scroll_x: HashMap<NodeId, f32>,
    applied: HashMap<NodeId, u32>,
    text: HashMap<NodeId, String>,
    fills: HashMap<NodeId, u32>,
    styles: HashMap<NodeId, nsh_core::ViewStyle>,
    text_styles: HashMap<NodeId, nsh_core::ResolvedTextStyle>,
    inputs: HashMap<NodeId, Box<nsh_core::InputConfig>>,
    input_content: HashMap<NodeId, Bounds<Points>>,
    drawings: Option<HashMap<NodeId, Arc<nsh_core::canvas::Drawing>>>,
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
        if let Some(workbench) = engine_context::<commands::Workbench>() {
            core.set_environment(workbench.0);
        } else {
            core.set_environment(nsh_core::element::Environment {
                os: nsh_core::platform::Os::Windows,
                idiom: nsh_core::platform::Idiom::Desktop,
                ..Default::default()
            });
        }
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
            scroll_x: HashMap::new(),
            applied: HashMap::new(),
            text: HashMap::new(),
            fills: HashMap::new(),
            styles: HashMap::new(),
            text_styles: HashMap::new(),
            inputs: HashMap::new(),
            input_content: HashMap::new(),
            drawings: engine_context::<commands::ObserveIcons>().map(|_| HashMap::new()),
            wake,
            _runtime: runtime,
        };
        window.render();
        window
    }

    fn render(&mut self) {
        self.render_commits(|_| {});
    }

    fn render_commits(&mut self, mut visit: impl FnMut(&Self)) {
        let mut updates = 0;
        for _ in 0..64 {
            self.core.run_component_tasks();
            let batch = self.core.commit();
            let mut events = vec![];
            self.core.take_events(&mut events);
            if batch.is_none() && events.is_empty() {
                return;
            }
            // NSH can split offscreen mounts across many turns on a column
            // change. Bound that work separately from reactive updates.
            if !self.core.has_paced_mounts() || !events.is_empty() {
                if updates == 16 {
                    break;
                }
                updates += 1;
            }
            let had_batch = batch.is_some();
            for item in batch.into_iter().flat_map(|batch| batch.items) {
                match item {
                    MountItem::TreeOrder(ids) => self.order = ids,
                    MountItem::Keymap(map) => self.bindings = map,
                    MountItem::Input { id, config } => {
                        self.inputs.insert(id, config);
                    }
                    MountItem::InputContent { id, content } => {
                        self.input_content.insert(id, content);
                    }
                    MountItem::InputValue { id, text, .. } => {
                        self.text.insert(id, text);
                    }
                    MountItem::Text { id, text, .. } => {
                        self.text.insert(id, text.text.clone());
                        if let Some(span) = text.spans.first() {
                            self.text_styles.insert(id, span.style);
                        }
                    }
                    MountItem::Command {
                        id,
                        command: Command::ScrollTo { x, y, .. },
                    } => {
                        self.scroll_x.insert(id, x.0);
                        self.scroll.insert(id, y.0);
                        *self.applied.entry(id).or_default() += 1;
                    }
                    MountItem::ScrollBy { id, dy, .. } => {
                        *self.scroll.entry(id).or_default() += dy.0;
                        *self.applied.entry(id).or_default() += 1;
                    }
                    MountItem::ViewStyle { id, style } => {
                        self.fills.insert(id, style.background_color.0);
                        self.styles.insert(id, *style);
                    }
                    MountItem::Canvas { id, drawing } => {
                        if let Some(drawings) = &mut self.drawings {
                            drawings.insert(id, drawing);
                        }
                    }
                    MountItem::ViewProps { id, props } => {
                        self.nodes.insert(id, props);
                    }
                    MountItem::AccessibilityLabel { id, label } => {
                        self.nodes.get_mut(&id).unwrap().accessibility.label = label
                    }
                    MountItem::Delete { id } => {
                        self.applied.remove(&id);
                        self.scroll_x.remove(&id);
                        self.nodes.remove(&id);
                        self.text.remove(&id);
                        self.fills.remove(&id);
                        self.styles.remove(&id);
                        self.text_styles.remove(&id);
                        self.inputs.remove(&id);
                        self.input_content.remove(&id);
                        if let Some(drawings) = &mut self.drawings {
                            drawings.remove(&id);
                        }
                    }
                    MountItem::Command {
                        id,
                        command: Command::Focus | Command::FocusInPlace,
                    } => self.focus = Some(id),
                    _ => {}
                }
            }
            if had_batch {
                visit(self);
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

    fn settled(&self) -> bool {
        self.find("search-results")
            .is_some_and(|id| !self.nodes[&id].accessibility.state.busy)
    }

    #[track_caller]
    fn until(&mut self, ready: impl Fn(&Self) -> bool) {
        self.until_observing(ready, |_| {});
    }

    #[track_caller]
    fn until_observing(&mut self, ready: impl Fn(&Self) -> bool, mut visit: impl FnMut(&Self)) {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !ready(self) {
            self.wake
                .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
                .expect("no native publication");
            self.render_commits(&mut visit);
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

    fn ctrl_press(&mut self, name: &str) {
        let press = nsh_core::PressEvent {
            clicks: 1,
            modifiers: nsh_core::keymap::Modifiers {
                ctrl: !cfg!(target_os = "macos"),
                cmd: cfg!(target_os = "macos"),
                ..Default::default()
            },
            ..Default::default()
        };
        self.core
            .component_event(self.id(name), EventKind::Press, &EventPayload::Press(press));
        self.render();
    }

    // GPUI maps AccessKit Click to the declared "activate" action, not
    // to a generic keyboard Press. UIA Select targets the outer option.
    fn invoke(&mut self, name: &str) {
        let id = self.id(name);
        assert!(
            self.nodes[&id]
                .accessibility
                .actions
                .iter()
                .any(|action| action.name.as_ref() == "activate")
        );
        assert!(self.core.component_event(
            id,
            EventKind::AccessibilityAction,
            &EventPayload::Map(vec![(
                "actionName",
                nsh_core::PayloadValue::Str("activate".into())
            )])
        ));
        self.render();
    }

    fn enter(&mut self, value: &str) {
        let id = self.id("organize-input");
        self.core.input_changed(id, value, 1);
        self.core.component_event(
            id,
            EventKind::ChangeText,
            &EventPayload::Text {
                text: value.into(),
                count: 1,
            },
        );
        self.render();
    }

    fn confirm(&mut self) {
        self.press("organize-confirm");
        self.until(|w| {
            w.find("organize-dialog").is_none()
                && w.find("filter-tag-alpha").is_some()
                && w.find("prompt-list").is_some()
                && w.settled()
        });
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

    fn drag(&mut self, from: &str, to: &str) {
        use nsh_core::TouchPhase;
        let source = self.id(from);
        for (phase, name) in [
            (TouchPhase::Start, from),
            (TouchPhase::Move, to),
            (TouchPhase::End, to),
        ] {
            let bounds = self.core.measure(self.id(name)).unwrap();
            let page = point(px(bounds.page.x.0 + 8.), px(bounds.page.y.0 + 8.));
            self.pointer(source, phase, page);
        }
    }

    fn pointer(&mut self, source: NodeId, phase: nsh_core::TouchPhase, page: Point<Points>) {
        use nsh_core::{PointerType, ROOT_ID, TouchEvent, TouchPhase, TouchPoint};
        let origin = self.core.measure(source).unwrap().page;
        let mut path = Vec::new();
        if phase == TouchPhase::Start {
            self.core.key_path(source, &mut path);
        }
        let payload = EventPayload::Touch(Box::new(TouchEvent {
            phase,
            timestamp: 0.,
            points: vec![TouchPoint {
                id: 1,
                target: source,
                path,
                page,
                location: point(page.x - origin.x, page.y - origin.y),
                changed: true,
                pointer_type: PointerType::Mouse,
                pressure: 0.5,
                tilt_x: 0.,
                tilt_y: 0.,
                coalesced: Vec::new(),
                eraser: false,
                barrel: false,
            }],
            modifiers: Default::default(),
            activated: None,
        }));
        self.core
            .component_event(ROOT_ID, EventKind::Touch, &payload);
        self.render();
    }

    fn scroll_to(&mut self, name: &str, offset: f32) {
        let id = self.id(name);
        let position = point(px(0.), px(offset));
        // Acknowledge every programmatic jump already mounted for this
        // scroller. Otherwise NSH replays an earlier reflow over this scroll.
        self.core.set_scroll_offset(
            id,
            position,
            self.applied.get(&id).copied().unwrap_or_default(),
        );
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
fn accessible_selection_moves_the_keyboard_to_the_exact_row_or_card() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 3);
    let mut window = Window::new(state.state.clone(), by_title());
    for (prefix, index) in [("row", 1), ("card", 0)] {
        let name = format!("prompt-{prefix}-{}", ids[index]);
        let option = format!("prompt-cell-{}", ids[index]);
        assert_eq!(
            window.nodes[&window.id(&option)].accessibility.role,
            AccessibilityRole::Option
        );
        let node = window.id(&name);
        window
            .core
            .component_event(node, EventKind::Focus, &EventPayload::None);
        window.press(&name);
        window.invoke(&option);
        assert_eq!(window.focus, Some(node));
        assert!(
            window.nodes[&window.id(&option)]
                .accessibility
                .state
                .selected
        );
        let body = &window.nodes[&node].accessibility;
        assert_eq!(body.role, AccessibilityRole::Button);
        assert!(!body.state.selected && body.state.checked.is_none());
        assert!(window.find("prompt-editor").is_none());
        assert!(window.find("batch-count").is_none());
        assert!(
            window
                .label(&name)
                .starts_with(&format!("Atlas {index:02}"))
        );
        assert!(window.label(&name).contains(" · Edit prompt · "));
        assert!(!window.label(&name).contains(&ids[index]));
        window.invoke(&name);
        window.until(|w| w.find("editor-body").is_some());
        assert!(window.text[&window.id("editor-title")].starts_with(&format!("Atlas {index:02}")));
        window.press("editor-close");
        assert_eq!(window.focus, Some(node));
        window.press("batch-toggle");
        window.invoke(&option);
        assert_eq!(window.label("batch-count"), "Selected: 0 · Off page: 0");
        window.invoke(&name);
        assert_eq!(window.label("batch-count"), "Selected: 1 · Off page: 0");
        window.press("batch-toggle");
        if prefix == "row" {
            window.press("layout-grid");
        }
    }
}

#[test]
fn organize_batch_unions_pages_and_deletes_only_reviewed_ids() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 7);
    let mut window = Window::new(
        state.state.clone(),
        SearchQuery {
            limit: Some(3),
            ..by_title()
        },
    );
    let row = |i: usize| format!("prompt-row-{}", ids[i]);
    let card = |i: usize| format!("prompt-card-{}", ids[i]);
    window.press("batch-toggle");
    window.invoke(&row(0));
    window.invoke(&row(1));
    window.press("page-next");
    window.until(|w| w.find(&row(3)).is_some());
    for _ in 0..2 {
        window.press("batch-page");
        assert_eq!(window.label("batch-count"), "Selected: 5 · Off page: 2");
    }
    window.key(&row(4), "Enter");
    window.press("sort-title");
    window.until(|w| w.find(&row(6)).is_some());
    window.press("layout-grid");
    window.core.set_viewport(size(px(800.), px(600.)));
    window.render();
    assert_eq!(window.titles("prompt-card-"), [&ids[6], &ids[5], &ids[4]]);
    for i in [4, 5, 6] {
        assert_eq!(window.label(&card(i)).contains("Selected"), i == 5);
    }
    for action in ["batch-move", "batch-add", "batch-delete"] {
        assert_eq!(window.label("batch-count"), "Selected: 4 · Off page: 3");
        window.press(action);
        assert_eq!(
            window.text[&window.id("organize-count")],
            "Selected: 4 · Off page: 3"
        );
        window.press("organize-cancel");
    }
    assert_eq!(fetch_page(by_title(), &state).unwrap().total, 7);
    window.press("batch-delete");
    window.press("organize-confirm");
    window.until(|w| w.titles("prompt-card-") == [&ids[6], &ids[4], &ids[2]]);
    let page = fetch_page(by_title(), &state).unwrap();
    let survivors: Vec<_> = page.items.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(survivors, [&ids[2], &ids[4], &ids[6]]);
    window.press("batch-page");
    window.press("batch-clear");
    assert_eq!(window.label("batch-count"), "Selected: 0 · Off page: 0");
    window.invoke(&card(6));
    window.press("batch-toggle");
    window.press("batch-toggle");
    assert_eq!(window.label("batch-count"), "Selected: 0 · Off page: 0");
}

#[test]
fn organize_batch_changes_only_selected_snapshots_and_rejects_stale_deletes() {
    use prompthub_core::{
        commands::{
            folder::folder_create,
            prompt::{prompt_get, prompt_update},
            version::prompt_version_list,
        },
        services::{folder::CreateFolderInput, prompt::PromptUpdate},
    };
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 3);
    let folder = folder_create(
        CreateFolderInput {
            name: "Studio".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let mut window = Window::new(state.state.clone(), by_title());
    let row = |i: usize| format!("prompt-row-{}", ids[i]);
    window.press("batch-toggle");
    for destination in [folder.id.as_str(), "none"] {
        window.invoke(&row(1));
        window.press("batch-move");
        window.press(&format!("organize-destination-{destination}"));
        window.confirm();
    }
    for _ in 0..2 {
        window.invoke(&row(1));
        window.press("batch-add");
        window.enter("delta, beta, delta, 文本");
        window.confirm();
    }
    let history = |index: usize| prompt_version_list(ids[index].clone(), &state).unwrap();
    let versions = history(1);
    assert_eq!(versions.len(), 4);
    assert_eq!(versions[1].folder_id.as_ref(), Some(&folder.id));
    assert_eq!(versions[2].folder_id, None);
    assert_eq!(
        versions[3].tags,
        ["alpha", "beta", "gamma", "delta", "文本"]
    );
    assert_eq!(history(0).len(), 1);
    assert_eq!(history(2).len(), 1);
    window.invoke(&row(0));
    window.invoke(&row(1));
    window.press("batch-delete");
    prompt_update(
        ids[1].clone(),
        PromptUpdate {
            tags: Some(vec!["concurrent".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    window.press("organize-confirm");
    window.until(|w| {
        w.text
            .values()
            .any(|text| text.starts_with("Library changed."))
    });
    window.press("organize-cancel");
    assert_eq!(window.label("batch-count"), "Selected: 2 · Off page: 0");
    assert_eq!(
        prompt_get(ids[1].clone(), &state).unwrap().tags,
        ["concurrent"]
    );
    assert_eq!(fetch_page(by_title(), &state).unwrap().total, 3);
}

#[test]
fn organize_tags_count_prompts_and_reconcile_only_the_edited_filter() {
    use prompthub_core::{
        commands::{folder::folder_create, prompt::prompt_get},
        services::folder::CreateFolderInput,
    };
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
    let add = |title: &str, favorite, tags: &[&str]| {
        prompt_create(
            PromptCreate {
                title: title.into(),
                folder_id: Some(folder.id.clone()),
                user_prompt: "fixture".into(),
                tags: Some(tags.iter().map(|t| t.to_string()).collect()),
                is_favorite: Some(favorite),
                ..Default::default()
            },
            &state,
        )
        .unwrap()
        .id
    };
    let first = add(
        "First",
        true,
        &[
            "alpha", "alpha", "bravo", "charlie", "delta", "echo", "foxtrot", "golf", "hotel",
            "india", "zulu",
        ],
    );
    let second = add("Second", true, &["alpha", "delta"]);
    let other = add("Other", false, &["alpha", "bravo"]);
    let mut window = Window::new(state.state.clone(), by_title());
    assert_eq!(window.label("filter-tag-alpha"), "alpha · 3");
    assert_eq!(
        window.titles("filter-tag-"),
        [
            "alpha", "bravo", "delta", "charlie", "echo", "foxtrot", "golf", "hotel"
        ]
    );
    window.press("tags-expand");
    assert_eq!(window.label("filter-tag-zulu"), "zulu · 1");
    window.press("filter-favorites");
    window.ctrl_press(&format!("filter-folder-{}", folder.id));
    window.ctrl_press("filter-tag-alpha");
    window.ctrl_press("filter-tag-zulu");
    window.until(|w| w.titles("prompt-row-") == [first.as_str()]);
    window.press("tag-edit-zulu");
    window.enter("  ");
    window.press("organize-confirm");
    window.until(|w| w.text.values().any(|s| s.starts_with("Check the name")));
    assert!(window.find("remove-tag-zulu").is_some());
    window.enter("bravo");
    window.confirm();
    assert!(window.find("remove-tag-zulu").is_none());
    assert!(window.find("remove-tag-bravo").is_some());
    assert_eq!(window.label("filter-tag-bravo"), "bravo · 2");
    assert_eq!(window.titles("prompt-row-"), [first.as_str()]);
    window.press("tag-edit-bravo");
    window.press("organize-delete");
    window.press("organize-cancel");
    assert_eq!(
        prompt_get(other.clone(), &state).unwrap().current_version,
        1
    );
    window.press("tag-edit-bravo");
    window.press("organize-delete");
    window.confirm();
    assert_eq!(
        window.titles("prompt-row-"),
        [first.as_str(), second.as_str()]
    );
    assert!(window.find("filter-tag-bravo").is_none());
    for chip in ["remove-tag-alpha", "remove-folder", "remove-favorites"] {
        assert!(window.find(chip).is_some(), "{chip}");
    }
    assert_eq!(prompt_get(other, &state).unwrap().tags, ["alpha"]);
    assert_eq!(prompt_get(first, &state).unwrap().current_version, 3);
    assert_eq!(prompt_get(second, &state).unwrap().current_version, 1);
}

#[test]
fn organize_folders_reject_cycles_reorder_siblings_and_restore_nested_scope() {
    use prompthub_core::commands::{
        folder::folder_list, prompt::prompt_get, version::prompt_version_list,
    };
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 1);
    let mut window = Window::new(state.state.clone(), by_title());
    let folders = || folder_list(&state).unwrap();
    let create = |window: &mut Window, name: &str, parent: Option<&str>| {
        window.press("folder-create");
        window.enter(name);
        if let Some(parent) = parent {
            window.press(&format!("organize-destination-{parent}"));
        }
        window.confirm();
        folders().into_iter().find(|f| f.name == name).unwrap().id
    };
    let a = create(&mut window, "A", None);
    let b = create(&mut window, "B", None);
    let c = create(&mut window, "Child", Some(&a));
    let edit = |id: &str| format!("folder-edit-{id}");
    let filter = |id: &str| format!("filter-folder-{id}");
    window.press(&edit(&b));
    window.press("folder-up");
    window.until(|w| w.titles("filter-folder-") == [&b, &a, &c]);
    window.press(&edit(&c));
    window.enter("Nested");
    window.press(&format!("organize-destination-{b}"));
    window.confirm();
    assert_eq!(window.titles("filter-folder-"), [&b, &c, &a]);
    assert_eq!(window.label(&filter(&c)), "B / Nested · 0");
    window.press(&edit(&b));
    assert!(window.find(&format!("organize-destination-{c}")).is_none());
    window.press("organize-cancel");
    window.press("batch-toggle");
    window.press("batch-page");
    window.press("batch-move");
    window.press(&format!("organize-destination-{c}"));
    window.confirm();
    window.press("batch-toggle");
    window.press("filter-favorites");
    window.ctrl_press("filter-tag-alpha");
    window.ctrl_press("filter-tag-beta");
    window.ctrl_press(&filter(&c));
    window.until(|w| w.settled() && w.titles("prompt-row-") == ids);
    window.press("remove-folder");
    assert!(window.find("remove-folder").is_none());
    window.ctrl_press(&filter(&c));
    window.press(&edit(&b));
    window.press("organize-delete");
    window.press("organize-cancel");
    assert!(window.find("remove-folder").is_some());
    assert_eq!(folders().len(), 3);
    window.press(&edit(&b));
    window.press("organize-delete");
    window.confirm();
    assert_eq!(window.titles("filter-folder-"), [a]);
    assert!(window.find("remove-folder").is_none());
    for chip in ["remove-tag-alpha", "remove-tag-beta", "remove-favorites"] {
        assert!(window.find(chip).is_some(), "{chip}");
    }
    assert_eq!(window.titles("prompt-row-"), ids);
    assert_eq!(prompt_get(ids[0].clone(), &state).unwrap().folder_id, None);
    let revisions = prompt_version_list(ids[0].clone(), &state).unwrap();
    assert_eq!(revisions.len(), 3);
    assert_eq!(revisions[1].folder_id.as_ref(), Some(&c));
    assert_eq!(revisions[2].folder_id, None);
}

#[test]
fn organize_drag_reparents_and_reorders_the_dropped_folder() {
    use prompthub_core::{commands::folder::folder_create, services::folder::CreateFolderInput};
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let add = |name: &str, parent_id| {
        folder_create(
            CreateFolderInput {
                name: name.into(),
                parent_id,
                ..Default::default()
            },
            &state,
        )
        .unwrap()
        .id
    };
    let a = add("Archive", None);
    let b = add("Notes", None);
    let child = add("Draft", Some(a.clone()));
    let filter = |id: &str| format!("filter-folder-{id}");
    let mut window = Window::new(state.state.clone(), by_title());
    window.core.set_viewport(size(px(800.), px(600.)));
    window.render();
    window.drag(&filter(&a), &filter(&child));
    window.until(|w| {
        w.text
            .values()
            .any(|text| text.starts_with("Check the name"))
    });
    window.press("organize-cancel");
    assert_eq!(window.label(&filter(&child)), "Archive / Draft · 0");
    window.drag(&filter(&child), &filter(&b));
    window.until(|w| w.label(&filter(&child)) == "Notes / Draft · 0");
    window.drag(&filter(&b), &filter(&a));
    window.until(|w| w.titles("filter-folder-") == [&b, &child, &a]);
    let header = window.id("folders-header");
    let source = window.id(&filter(&child));
    let source_bounds = window.core.measure(source).unwrap();
    let source_point = point(
        px(source_bounds.page.x.0 + 8.),
        px(source_bounds.page.y.0 + 8.),
    );
    let header_bounds = window.core.measure(header).unwrap();
    let header_point = point(
        px(header_bounds.page.x.0 + 8.),
        px(header_bounds.page.y.0 + 8.),
    );
    window.pointer(source, nsh_core::TouchPhase::Start, source_point);
    window.pointer(source, nsh_core::TouchPhase::Move, header_point);
    assert_eq!(window.styles[&header].outline.width, px(2.));
    window.pointer(source, nsh_core::TouchPhase::End, header_point);
    window.until(|w| w.label(&filter(&child)) == "Draft · 0");
    assert_eq!(window.titles("filter-folder-"), [&child, &b, &a]);
    window.press(&format!("folder-edit-{b}"));
    assert_eq!(window.focus, Some(window.id("organize-input")));
    for id in [
        "organize-fields",
        "organize-input",
        "organize-confirm",
        "organize-destination-none",
    ] {
        let bounds = window.core.measure(window.id(id)).unwrap();
        assert!(bounds.frame.size.height.0 >= 24., "{id}");
        assert!(bounds.page.y.0 + bounds.frame.size.height.0 <= 600., "{id}");
    }
}

#[test]
fn organize_rolled_back_batch_keeps_the_exact_selection_and_editable_input() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let ids = seed(&state, 3);
    let mut window = Window::new(state.state.clone(), by_title());
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let mut held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    let db = held.pop().unwrap();
    db.execute_batch(
        "CREATE TEMP TRIGGER reject_second BEFORE UPDATE OF tags ON prompts
         WHEN OLD.id = (SELECT max(id) FROM prompts)
         BEGIN SELECT RAISE(ABORT, 'fixture'); END",
    )
    .unwrap();
    drop(db);
    let mut ordered = ids;
    ordered.sort();
    window.press("batch-toggle");
    for i in [0, 2] {
        window.invoke(&format!("prompt-row-{}", ordered[i]));
    }
    window.press("batch-add");
    let input = window.id("organize-input");
    window.enter("first");
    window.press("organize-confirm");
    window.until(|w| w.text.values().any(|s| s.starts_with("Could not save.")));
    assert_eq!(window.id("organize-input"), input);
    assert_eq!(window.label("batch-count"), "Selected: 2 · Off page: 0");
    let page = fetch_page(by_title(), &state).unwrap();
    assert!(
        page.items
            .iter()
            .all(|p| p.current_version == 1 && !p.tags.iter().any(|t| t == "first"))
    );
    pool.get()
        .unwrap()
        .execute_batch("DROP TRIGGER reject_second")
        .unwrap();
    drop(held);
    window.enter("retry");
    window.confirm();
    assert_eq!(window.label("batch-count"), "Selected: 0 · Off page: 0");
    let page = fetch_page(by_title(), &state).unwrap();
    let mut changed: Vec<_> = page
        .items
        .iter()
        .filter(|p| p.tags.iter().any(|t| t == "retry"))
        .map(|p| &p.id)
        .collect();
    changed.sort();
    assert_eq!(changed, [&ordered[0], &ordered[2]]);
}

#[test]
fn organize_locked_targets_reject_the_whole_batch_tag_edit_and_subtree_delete() {
    use prompthub_core::{
        commands::{
            folder::{folder_change_at, folder_create, folder_list},
            prompt::{prompt_batch_at, prompt_tag_at},
        },
        services::{
            folder::{CreateFolderInput, FolderChange},
            prompt::BatchChange,
        },
    };
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    security_set_master_password("synthetic fixture".into(), &state).unwrap();
    let folder = folder_create(
        CreateFolderInput {
            name: "Studio".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let ids = seed(&state, 1);
    let private = prompt_create(
        PromptCreate {
            title: "Locked".into(),
            is_private: Some(true),
            user_prompt: "private fixture".into(),
            folder_id: Some(folder.id.clone()),
            tags: Some(vec!["alpha".into()]),
            ..Default::default()
        },
        &state,
    )
    .unwrap();
    let auth = state.authorization_snapshot().unwrap();
    security_lock(&state).unwrap();
    let selected = [(ids[0].clone(), 1), (private.id.clone(), 1)].into();
    let tree = folder_list(&state).unwrap();
    for access in [auth, state.authorization_snapshot().unwrap()] {
        let error = prompt_batch_at(&selected, BatchChange::Trash, access, &state).unwrap_err();
        assert_eq!(error.code_str(), "UNAUTHORIZED");
        let error = prompt_tag_at("alpha", Some("beta"), access, &state).unwrap_err();
        assert_eq!(error.code_str(), "UNAUTHORIZED");
        let error = folder_change_at(
            &tree,
            FolderChange::Delete(folder.id.clone()),
            access,
            &state,
        )
        .unwrap_err();
        assert_eq!(error.code_str(), "UNAUTHORIZED");
    }
    let mut window = Window::new(state.state.clone(), by_title());
    window.press("batch-toggle");
    window.press("batch-page");
    window.press("batch-delete");
    window.press("organize-confirm");
    window.until(|w| w.text.values().any(|s| s.starts_with("Cancel and unlock")));
    window.press("organize-cancel");
    assert_eq!(window.label("batch-count"), "Selected: 2 · Off page: 0");
    assert_eq!(window.label("filter-tag-alpha"), "alpha · 2");
    assert_eq!(folder_list(&state).unwrap(), tree);
    let page = fetch_page(by_title(), &state).unwrap();
    assert_eq!(page.total, 2);
    assert!(page.items.iter().all(|p| p.current_version == 1));
    assert_eq!(page.items[1].folder_id.as_ref(), Some(&folder.id));
    assert!(page.items[1].is_locked);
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
    window.key(&format!("prompt-row-{}", ids[0]), "ArrowDown");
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
    assert!(window.label(&star).ends_with(" · Add to favorites"));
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
    assert!(window.label(&star).ends_with(" · Remove from favorites"));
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
    assert!(window.label(&star).ends_with(" · Add to favorites"));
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
    window.key(&last, "Home");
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
    window.key(&format!("prompt-row-{}", ids[14]), "ArrowDown");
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
    window.key(&card(0), "ArrowRight");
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
fn card_editor_shows_saved_metadata_and_records_only_successful_copy() {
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
            description: Some("First line\nSecond line".into()),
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
    let writes = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let clipboard = writes.clone();
    let mut window = Window::with_context(
        state.state.clone(),
        by_title(),
        EngineContext::default().with(crate::copy::Clipboard(Arc::new(move |_| {
            clipboard.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        }))),
    );
    window.press("layout-grid");
    let card = format!("prompt-card-{}", prompt.id);
    let name = window.label(&card);
    assert!(name.contains(&prompt.title) && name.contains("Pinned"));
    assert!(window.text.values().any(|text| text.contains("Storyboard")));
    window.key(&card, "Enter");
    window.until(|w| w.find("editor-body").is_some());
    assert_eq!(window.text[&window.id("editor-title")], prompt.title);
    window.press("editor-metadata");
    window.until(|w| w.find("editor-custom-0").is_some());
    assert_eq!(
        window.text[&window.id("editor-description")],
        "First line\nSecond line"
    );
    assert_eq!(window.label("editor-custom-0"), "Storyboard · Image");
    let record = |window: &Window| window.text[&window.id("editor-record")].clone();
    assert!(record(&window).contains(&prompt.updated_at));
    assert!(record(&window).contains("Revision: 1"));
    assert!(record(&window).contains("Uses: 0"));
    assert_eq!(writes.load(std::sync::atomic::Ordering::SeqCst), 0);
    window.press("editor-copy");
    window.until(|w| record(w).contains("Uses: 1"));
    assert_eq!(writes.load(std::sync::atomic::Ordering::SeqCst), 1);
    let fresh = fetch_page(by_title(), &state).unwrap();
    assert_eq!(fresh.items[0].usage_count, 1);
    assert_eq!(fresh.items[0].updated_at, prompt.updated_at);
    assert_eq!(fresh.items[0].current_version, 1);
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
    window.key(&row, "End");
    window.key(&row, "f");
    window.until(|w| w.titles("prompt-row-") == ids);
    assert_eq!(window.focus, Some(window.id(&row)));
    assert!(window.label(&row).contains("Selected"));
    assert_eq!(window.label("filter-favorites"), "Favorites · 1");
}
