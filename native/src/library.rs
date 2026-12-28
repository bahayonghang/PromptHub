mod context;
mod favorite;
mod filters;
#[cfg(test)]
mod grid_tests;
mod launch;
mod organize;
mod palette;
mod search;
mod toolbar;
mod words;

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use nsh_core::{LiveRegion, element::after_render, prelude::*};
use prompthub_core::{
    commands::settings::settings_get,
    error::AppError,
    models::{PromptPage, Settings},
    state::AppState,
};
use prompthub_native::{
    locale::{self, LibraryText},
    publication::Read,
    startup,
};

use crate::{
    controls::{Panel, focus_ref, primary, track_focus},
    copy::CopyFlow,
    design::{Design, Palette, Reading, system_design},
    editor::Editor,
    prompt_list,
    return_point::{Viewport, nearest},
    window, workbench,
};

use context::{Context, Load};
use favorite::Favorites;
use launch::LaunchText;
use search::{Change, Dispatch, Search, fetch_page};
use words::Words;

pub struct Library;

#[derive(Clone)]
enum Screen {
    Loading,
    Failed(AppError),
    Ready { page: PromptPage, refreshed: bool },
}

impl Screen {
    /// Rows, selection and the live announcement share one authorization
    /// boundary. Defer all reactive bindings until after the mutex is released.
    fn deliver(
        request: Read,
        state: &AppState,
        display: Signal<Self>,
        result: Result<PromptPage, AppError>,
        refreshed: bool,
        ready: impl FnOnce(&PromptPage),
    ) {
        batch(|| {
            if let Err(error) = request.publish(state, || {
                display.set(match result {
                    Ok(page) => {
                        ready(&page);
                        Self::Ready { page, refreshed }
                    }
                    Err(error) => Self::Failed(error),
                });
            }) {
                display.set(Self::Failed(error));
            }
        });
    }

    fn results(&self) -> Option<&PromptPage> {
        match self {
            Self::Ready { page, .. } if !page.items.is_empty() => Some(page),
            _ => None,
        }
    }

    fn message(&self, copy: &LibraryText, no_results: Option<&str>) -> String {
        let mut message = match self {
            Self::Loading => copy.loading.to_owned(),
            Self::Failed(error) => copy.failure_message(error),
            Self::Ready { page, .. } if page.items.is_empty() => {
                no_results.unwrap_or(copy.empty).to_owned()
            }
            Self::Ready { page, .. } => copy.page_range(
                u64::from(page.offset) + 1,
                u64::from(page.offset) + page.items.len() as u64,
                page.total,
            ),
        };
        if matches!(
            self,
            Self::Ready {
                refreshed: true,
                ..
            }
        ) {
            message.push_str(" · ");
            message.push_str(copy.refreshed);
        }
        message
    }
}

/// Owned by the window, not by a particular route or list cell.
#[derive(Clone, Copy)]
pub struct Surface {
    pub host: window::Host,
    temporary: bool,
    pub session: Signal<Option<Rc<Session>>>,
    pub settings: Signal<Rc<Settings>>,
    pub design: Memo<Design>,
    pub language: Memo<&'static str>,
    display: Signal<Screen>,
    selected: Signal<Option<String>>,
}

/// Keep only identities and scroll geometry across the modal lifetime.
/// The old cell refs cease to be valid when authorization remounts the page.
struct Origin {
    target: Option<ElementRef>,
    row: Option<(usize, Vec<SharedString>)>,
    viewport: Viewport,
}

#[derive(Clone, Copy)]
pub struct Resume {
    pub index: Option<usize>,
    pub viewport: Viewport,
}

pub struct Session {
    pub panel: Panel,
    pub copy: Rc<CopyFlow>,
    pub editor: Rc<Editor>,
    pub new_button: ElementRef,
    new_focused: Stored<bool>,
    pub details: Signal<Option<usize>>,
    pub viewport: Stored<Viewport>,
    pub resume: Stored<Option<Resume>>,
    pub(crate) layout: Signal<prompt_list::Layout>,
    pub(crate) pane_width: Signal<f32>,
    favorites: Favorites,
    pub(crate) organize: organize::Organization,
    origin: RefCell<Option<Origin>>,
    context: Context,
    search: RefCell<Search>,
    query_changed: Signal<()>,
    scope_changed: Signal<()>,
    composing: Signal<bool>,
    pub search_field: ElementRef,
    debounce: RefCell<Option<Spawned<()>>>,
    visible: Cell<bool>,
    surface: Surface,
}

impl Session {
    fn new(panel: Panel, surface: Surface) -> Rc<Self> {
        let session = surface.session;
        effect(move || {
            if let Some(live) = session.get() {
                live.search.borrow_mut().view.select(surface.selected.get());
            }
        });
        let editor = Editor::new(
            panel.clone(),
            Rc::new(move |changed| {
                if let Some(live) = session.get_untracked() {
                    live.finish_edit(changed);
                }
            }),
        );
        let new_button = focus_ref();
        let new_focused = track_focus(new_button);
        Rc::new(Self {
            copy: editor.copy.clone(),
            editor,
            new_button,
            new_focused,
            details: signal(None),
            viewport: stored(Viewport::default()),
            resume: stored(None),
            layout: signal(prompt_list::Layout::List),
            pane_width: signal(0.),
            favorites: Favorites::new(),
            organize: organize::Organization::new(),
            origin: RefCell::default(),
            panel,
            context: Context::new(),
            search: RefCell::default(),
            query_changed: signal_with((), SignalEquals::Never),
            scope_changed: signal_with((), SignalEquals::Never),
            composing: signal(false),
            search_field: element_ref(),
            debounce: RefCell::default(),
            visible: Cell::new(true),
            surface,
        })
    }

    pub fn refresh(&self, user_action: bool) {
        if self.visible.get() {
            self.reload(user_action, None);
            self.context.refresh(&self.panel);
        }
    }

    pub fn navigate(&self, visible: bool) {
        if self.visible.replace(visible) == visible {
            return;
        }
        self.invalidate();
        if visible {
            self.refresh(false);
        } else {
            self.search.borrow_mut().composing = false;
            self.composing.set(false);
        }
    }

    fn cancel_timer(&self) {
        if let Some(task) = self.debounce.take() {
            task.cancel();
        }
    }

    fn invalidate(&self) {
        self.cancel_timer();
        self.resume.replace(None);
        self.context.invalidate();
        self.organize.reset();
        self.favorites.leave_page();
        self.search.borrow_mut().view.invalidate();
        self.details.set(None);
        self.surface.display.set(Screen::Loading);
    }

    pub fn composing(&self) -> bool {
        self.composing.get()
    }

    fn change(&self, change: Change<'_>) {
        if !self.visible.get() {
            return;
        }
        self.cancel_timer();
        self.organize.return_to_toggle.replace(false);
        self.favorites.leave_page();
        batch(|| {
            if let Change::Composition(active) = change {
                self.composing.set(active);
            }
            let page_move = matches!(change, Change::Page(_));
            let filters = !matches!(
                change,
                Change::Composition(_) | Change::Text(_) | Change::Clear | Change::Page(_)
            );
            let dispatch = self.search.borrow_mut().change(change);
            self.surface.selected.set(None);
            if filters {
                self.scope_changed.set(());
            }
            self.query_changed.set(());
            match dispatch {
                Dispatch::Hold => {}
                Dispatch::Now => {
                    self.reload(false, None);
                    if page_move {
                        self.resume.replace(Some(Resume {
                            index: Some(0),
                            viewport: Viewport::default(),
                        }));
                    }
                }
                Dispatch::Debounce => {
                    self.surface.display.set(Screen::Loading);
                    let session = self.surface.session;
                    self.panel.owner.run(|| {
                        // Leave most of the input-to-display budget for SQLite
                        // and presentation. No keystroke waits on a worker.
                        self.debounce.replace(Some(set_timeout(
                            Duration::from_millis(40),
                            move || {
                                if let Some(live) = session.get_untracked() {
                                    live.debounce.take();
                                    live.reload(false, None);
                                }
                            },
                        )));
                    });
                }
            }
        });
    }

    pub fn type_name(&self, id: &str) -> Option<String> {
        self.context.types.value.with(|types| match types {
            Load::Ready(types) => types
                .iter()
                .find(|ty| ty.id == id)
                .map(|ty| ty.name.clone()),
            _ => None,
        })
    }

    pub fn modal_active(&self) -> bool {
        self.details.get().is_some()
            || self.copy.active()
            || self.editor.active()
            || self.organize.open()
    }

    pub fn create(&self) {
        if self.modal_active() || self.favorite_pending() {
            return;
        }
        self.origin.replace(Some(Origin {
            target: Some(self.new_button),
            row: None,
            viewport: self.viewport.get(),
        }));
        let folder = self.search.borrow().view.active_folder().map(str::to_owned);
        self.editor.create(folder);
    }

    pub fn edit(&self, index: usize, ids: Vec<SharedString>, target: ElementRef) {
        let id = ids[index].to_string();
        self.origin.replace(Some(Origin {
            target: Some(target),
            row: Some((index, ids)),
            viewport: self.viewport.get(),
        }));
        self.editor.open(id);
    }

    fn restore_target(&self, target: ElementRef) {
        let fallback = self.search_field;
        after_render(move || {
            if target.node().is_some() {
                target.focus();
            } else {
                fallback.focus();
            }
        });
    }

    fn finish_edit(&self, changed: bool) {
        let Some(origin) = self.origin.take() else {
            return;
        };
        if !changed && let Some(target) = origin.target {
            return self.restore_target(target);
        }
        self.reload(false, Some(origin));
        if changed {
            self.context.refresh(&self.panel);
        }
    }

    fn reload(&self, user_action: bool, origin: Option<Origin>) {
        self.cancel_timer();
        self.resume.replace(None);
        if self.search.borrow().composing || !self.visible.get() {
            return;
        }
        self.details.set(None);
        let resume = self.resume;
        let new_button = self.new_button;
        let display = self.surface.display;
        let state = &self.panel.state;
        let session = self.surface.session;
        let (request, query) = match self.search.borrow_mut().request(state) {
            Ok(request) => request,
            Err(error) => return display.set(Screen::Failed(error)),
        };
        display.set(Screen::Loading);
        let state = state.clone();
        let selected = self.surface.selected;
        self.panel.owner.run(|| {
            spawn(async move {
                let worker = state.clone();
                let requested_offset = query.offset.unwrap_or_default();
                let page = blocking(move || fetch_page(query, &worker))
                    .await
                    .unwrap_or_else(|_| Err(AppError::internal("Library worker stopped")));
                Screen::deliver(request, &state, display, page, user_action, |page| {
                    let corrected = page.offset != requested_offset;
                    if let Some(live) = session.get_untracked() {
                        if corrected {
                            live.search.borrow_mut().view.edit_query().offset = Some(page.offset);
                        }
                        // Filtered pages can hide selections. Only a published empty
                        // library proves that there is nothing left to operate on.
                        if page.total == 0
                            && !live.filtered()
                            && live.organize.batch.get_untracked()
                        {
                            let restore = live.organize.return_to_toggle.get();
                            live.organize.leave_batch();
                            if restore {
                                after_render(move || {
                                    if live.visible.get() && !live.modal_active() {
                                        new_button.focus();
                                    }
                                });
                            }
                        }
                    }
                    if let Some(origin) = origin {
                        let index = origin.row.and_then(|(index, ids)| {
                            if corrected {
                                return page.items.len().checked_sub(1);
                            }
                            nearest(&ids, index, page.items.iter().map(|item| item.id.as_str()))
                        });
                        if let Some(index) = index {
                            selected.set(Some(page.items[index].id.clone()));
                        } else {
                            after_render(move || new_button.focus());
                        }
                        if !page.items.is_empty() {
                            resume.replace(Some(Resume {
                                index,
                                viewport: origin.viewport,
                            }));
                        }
                    }
                    if selected.with_untracked(|id| {
                        id.as_ref()
                            .is_some_and(|id| !page.items.iter().any(|row| &row.id == id))
                    }) {
                        selected.set(None);
                    }
                });
            });
        });
    }
}

impl Component for Library {
    type Props = ();
    type Event = NoEvent;

    fn view(_: (), _: Scope<NoEvent>) -> impl IntoElement {
        let display = signal_with(Screen::Loading, SignalEquals::Never);
        let session = signal_with(None::<Rc<Session>>, SignalEquals::Never);
        let settings = signal(Rc::new(Settings {
            language: locale_settings().languages.first().as_str().to_owned(),
            theme: "system".into(),
            ..Default::default()
        }));
        let language = computed(move || settings.with(|s| locale::normalize(&s.language)));
        let reading = signal(Reading::default());
        let design = system_design(settings, reading);
        let selected = signal(None::<String>);
        let launch = engine_context::<startup::Launch>().expect("host supplies the desktop claim");
        let surface = Surface {
            host: window::Host::new(),
            temporary: launch.mode() == startup::Mode::Temporary,
            session,
            settings,
            language,
            design,
            selected,
            display,
        };
        let owner = Owner::current();
        let saving = signal(false);
        let maintenance_busy = signal(false);
        surface.install_window(saving, maintenance_busy);
        // The component owner cancels both the subscription and pending UI deliveries.
        spawn(async move {
            let opened = blocking(move || {
                let desktop = launch.open()?;
                let changes = desktop.subscribe_authorization()?;
                let saved = settings_get(&desktop)?;
                let language = locale::normalize(&saved.language);
                Words::for_tag(language);
                Ok::<_, AppError>((desktop, changes, saved, language))
            })
            .await
            .unwrap_or_else(|_| Err(AppError::internal("Startup worker stopped")));
            let (desktop, mut changes, saved, tray_language) = match opened {
                Ok(opened) => opened,
                Err(error) => {
                    display.set(Screen::Failed(error));
                    surface.ready(None);
                    return;
                }
            };
            let mut activations = desktop.activations();
            spawn(async move {
                while activations.changed().await.is_ok() {
                    surface.activate();
                }
            });
            let panel = Panel {
                host: surface.host,
                owner,
                state: desktop.state.clone(),
                runtime: Arc::default(),
                settings,
                design,
                language,
                saving,
                reading,
                maintenance_busy,
                data_recovery: true,
            };
            let live = Session::new(panel, surface);
            batch(|| {
                settings.set(Rc::new(saved));
                session.set(Some(live.clone()));
                live.refresh(false);
            });
            surface.ready(Some(tray_language));
            while changes.changed().await.is_ok() {
                // Remove visual and accessibility nodes together, even if lock and
                // unlock were coalesced by the watcher into one notification.
                batch(|| {
                    live.copy.revoke();
                    if let Some(origin) = live.origin.borrow_mut().as_mut() {
                        origin.target = None;
                    }
                    live.editor.revoke();
                    live.invalidate();
                    live.search.borrow_mut().view.select(None);
                    selected.set(None);
                    live.refresh(false);
                });
            }
        });
        surface.mount()
    }
}

impl Surface {
    fn mount(self) -> AnyElement {
        let content = workbench::mount(self);
        if !self.temporary {
            return content.into_element();
        }
        // Keep the session identity visible across routes and empty/loading states.
        view()
            .size_full()
            .flex_col()
            .child(
                text(move || LaunchText::for_tag(self.language.get()).temporary)
                    .test_id("temporary-library")
                    .flex_shrink_0()
                    .max_w_full()
                    .px_4()
                    .py_1()
                    .text_center()
                    .text_size(px(14.))
                    .text_color(move || rgb(self.design.get().colors.ink))
                    .bg(move || rgb(self.design.get().colors.sheet)),
            )
            .child(view().flex_1().min_h(px(0.)).child(content))
            .into_element()
    }

    pub fn copy(self) -> &'static LibraryText {
        LibraryText::for_tag(self.language.get())
    }

    pub fn rows(self) -> AnyElement {
        dynamic(move || {
            self.display.with(|screen| match screen.results() {
                Some(page) => prompt_list::content(
                    page,
                    self.design.get(),
                    self.language.get(),
                    self.selected,
                    self.session
                        .get()
                        .expect("a loaded page belongs to a session"),
                ),
                None => self.notice(screen).into_element(),
            })
        })
        .into_element()
    }

    fn notice(self, screen: &Screen) -> View {
        let copy = self.copy();
        let words = Words::for_tag(self.language.get());
        let colors = self.design.get().colors;
        let live = self.session.get();
        let filtered = live.as_ref().is_some_and(|session| session.filtered());
        let message = match screen {
            Screen::Failed(error) if live.is_some() => {
                format!("{} · {}", words.read_failed, error.code_str())
            }
            _ => screen.message(copy, filtered.then_some(words.empty)),
        };
        let body = view()
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .flex_col()
            .items_center()
            .justify_center()
            .gap_3()
            .p_5()
            .child(
                text(message)
                    .test_id("search-results")
                    .accessibility_live_region(|| LiveRegion::Polite)
                    .max_w_full()
                    .text_center()
                    .text_size(px(20.))
                    .font_weight(FontWeight::SEMIBOLD),
            );
        let Some(live) = live else {
            // A failed claim has no session, and must never offer a read or create.
            return body;
        };
        match screen {
            Screen::Loading => body,
            Screen::Failed(_) => body.child(
                primary(copy.retry, copy.retry, colors, move || {
                    let target = live.search_field;
                    live.reload(false, None);
                    after_render(move || target.focus());
                })
                .test_id("search-retry"),
            ),
            Screen::Ready { .. } if filtered => body.child(live.reset_button(words, colors)),
            Screen::Ready { .. } => body
                .child(
                    text(if self.temporary {
                        LaunchText::for_tag(self.language.get()).empty
                    } else {
                        words.local
                    })
                    .max_w_full()
                    .text_center()
                    .text_color(rgb(colors.muted)),
                )
                .child(live.create_button(colors)),
        }
    }
}

impl Session {
    fn create_button(self: &Rc<Self>, colors: Palette) -> View {
        let title = self.editor.new_label();
        // The rail and the empty page share one action, but not a mounted node.
        // Only follow it if the user hasn't moved on during the read.
        if self.new_focused.get() {
            let target = self.new_button;
            after_render(move || target.focus());
        }
        let live = self.clone();
        primary(title, title, colors, move || live.create())
            .test_id("prompt-new")
            .element_ref(&self.new_button)
    }

    pub fn rail_create(self: &Rc<Self>, colors: Palette) -> AnyElement {
        let live = self.clone();
        let display = self.surface.display;
        let show = computed(move || {
            display.with(|screen| {
                !matches!(screen, Screen::Ready { page, .. } if page.items.is_empty() && !live.filtered())
            })
        });
        let live = self.clone();
        dynamic(move || show.get().then(|| live.create_button(colors))).into_element()
    }
}

#[cfg(test)]
mod failure_tests {
    use super::*;
    use prompthub_core::services::data_path::{DATABASE_FILE_NAME, validate_database_directory};

    #[test]
    fn library_status_distinguishes_validation_failures_without_showing_diagnostics() {
        let root = tempfile::TempDir::new().unwrap();
        let directory = root.path().join("private-location");
        std::fs::create_dir(&directory).unwrap();
        let rejected = || {
            let error = validate_database_directory(&directory).unwrap_err();
            assert_eq!(error.code_str(), "VALIDATION");
            Screen::Failed(error.with_details(serde_json::json!({"private": "private-details"})))
        };
        let missing = rejected();
        std::fs::write(directory.join(DATABASE_FILE_NAME), b"not SQLite").unwrap();
        let corrupt = rejected();
        for tag in locale::LANGUAGES {
            let copy = LibraryText::for_tag(tag);
            let missing = missing.message(copy, None);
            let corrupt = corrupt.message(copy, None);
            assert_ne!(missing, corrupt, "{tag}");
            for message in [&missing, &corrupt] {
                assert!(message.contains("VALIDATION"), "{tag}");
                assert!(!message.contains("private-"), "{tag}");
                assert!(!message.contains("invalid selected database"), "{tag}");
            }
        }
    }
}
