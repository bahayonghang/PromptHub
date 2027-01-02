mod commands;
mod context;
pub(crate) mod context_menu;
mod favorite;
mod filter_bar;
pub(crate) mod filters;
#[cfg(test)]
mod grid_tests;
mod organize;
mod search;
mod toast;
mod toolbar;
mod trash;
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
    state::{AppState, AuthorizationSnapshot},
};
use prompthub_native::{
    locale::{self, LibraryText},
    publication::Read,
    startup,
};

use crate::{
    controls::{FocusMemory, Panel, focus_ref, primary, track_focus},
    copy::CopyFlow,
    design::{Design, Palette, Reading, system_design},
    editor::{Editor, Finish},
    prompt_list,
    return_point::{Invoker, Viewport, nearest, nearest_by, nearest_surviving},
    window, workbench,
};

use context::{Context, Load};
use favorite::Favorites;
#[cfg(test)]
use search::fetch_page;
use search::{Change, Dispatch, LibraryQuery, Search, fetch_library_page};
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
    #[cfg(test)]
    fn deliver(
        request: Read,
        state: &AppState,
        display: Signal<Self>,
        result: Result<PromptPage, AppError>,
        refreshed: bool,
        ready: impl FnOnce(&PromptPage),
    ) {
        Self::deliver_with(request, state, display, result, refreshed, ready, |_| true);
    }

    fn deliver_with(
        request: Read,
        state: &AppState,
        display: Signal<Self>,
        result: Result<PromptPage, AppError>,
        refreshed: bool,
        ready: impl FnOnce(&PromptPage),
        mut failed: impl FnMut(&AppError) -> bool,
    ) {
        batch(|| {
            if let Err(error) = request.publish(state, || match result {
                Ok(page) => {
                    ready(&page);
                    display.set(Self::Ready { page, refreshed });
                }
                Err(error) => {
                    if failed(&error) {
                        display.set(Self::Failed(error));
                    }
                }
            }) && failed(&error)
            {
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
    pub session: Signal<Option<Rc<Session>>>,
    pub settings: Signal<Rc<Settings>>,
    pub design: Memo<Design>,
    pub language: Memo<&'static str>,
    display: Signal<Screen>,
    selected: Signal<Option<String>>,
}

/// Keep only identities and scroll geometry across the modal lifetime.
/// The old cell refs cease to be valid when authorization remounts the page.
#[derive(Clone)]
pub(crate) struct Origin {
    pub(super) target: Option<Invoker>,
    pub(super) row: Option<(usize, Vec<SharedString>)>,
    pub(super) viewport: Viewport,
}

enum FocusGoal {
    Origin(Origin),
    OriginStrict(Origin),
    BatchToolbar {
        fallback: ElementRef,
    },
    Restored(String),
    Duplicated {
        id: String,
        title: String,
        auth: AuthorizationSnapshot,
        origin: Origin,
    },
}

#[derive(Clone, Copy)]
pub struct Resume {
    pub index: Option<usize>,
    pub viewport: Viewport,
}

#[derive(Clone, Copy)]
struct Visit {
    authorization: AuthorizationSnapshot,
    resume: Resume,
    search: bool,
}

pub struct Session {
    pub panel: Panel,
    pub(crate) navigation_width: workbench::NavigationWidth,
    pub copy: Rc<CopyFlow>,
    pub editor: Rc<Editor>,
    pub new_button: ElementRef,
    new_focused: Stored<bool>,
    pub details: Signal<Option<SharedString>>,
    pub(crate) row_cursor: Stored<Option<prompt_list::Cursor>>,
    pub(crate) row_focused_since_scroll: Cell<bool>,
    pub(crate) viewable: Stored<Option<(usize, usize)>>,
    pub viewport: Stored<Viewport>,
    pub(crate) reading_position: Stored<prompt_list::Position>,
    pub resume: Stored<Option<Resume>>,
    pub(crate) layout: Signal<prompt_list::Layout>,
    pub(crate) pane_width: Signal<f32>,
    favorites: Favorites,
    pub(crate) organize: organize::Organization,
    pub(crate) context_menu: context_menu::ContextMenuState,
    pub(crate) filter_bar: filter_bar::FilterBarState,
    pub(crate) duplicate: context_menu::duplicate::DuplicateState,
    pub(crate) toast: toast::UndoToast,
    pub(crate) trash: trash::TrashState,
    origin: RefCell<Option<Origin>>,
    away: Cell<Option<Visit>>,
    page_authorization: Cell<Option<AuthorizationSnapshot>>,
    rows: ElementRef,
    rows_focused: Stored<bool>,
    search_focused: Stored<bool>,
    context: Context,
    context_open: Signal<bool>,
    context_toggle: ElementRef,
    context_close: ElementRef,
    search: RefCell<Search>,
    query_changed: Signal<()>,
    scope_changed: Signal<()>,
    trash_scope: Signal<bool>,
    composing: Signal<bool>,
    pub search_field: ElementRef,
    pager_previous: ElementRef,
    pager_next: ElementRef,
    published_query: RefCell<Option<LibraryQuery>>,
    pending: Signal<bool>,
    pending_slow: Signal<bool>,
    loading_timer: RefCell<Option<Spawned<()>>>,
    read_generation: Cell<u64>,
    in_flight: Cell<bool>,
    pending_refreshed: Cell<bool>,
    debounce: RefCell<Option<Spawned<()>>>,
    visible: Cell<bool>,
    surface: Surface,
}

impl Session {
    fn new(panel: Panel, surface: Surface, navigation_width: Result<f32, AppError>) -> Rc<Self> {
        let session = surface.session;
        effect(move || {
            if let Some(live) = session.get() {
                live.search.borrow_mut().view.select(surface.selected.get());
            }
        });
        let context = Context::new();
        let initial_counts = context.counts.value;
        let editor = Editor::new(
            panel.clone(),
            Rc::new(move || {
                initial_counts.with_untracked(|counts| match counts {
                    Load::Ready(counts) => Some(counts.clone()),
                    _ => None,
                })
            }),
            Rc::new(move |finish| {
                if let Some(live) = session.get_untracked() {
                    live.finish_edit(finish);
                }
            }),
        );
        let page_authorization = Cell::new(editor.authorization.get_untracked());
        let details = signal(None::<SharedString>);
        effect(move || {
            if let Some(id) = details.get()
                && !surface.display.with(|screen| {
                    screen.results().is_some_and(|page| {
                        page.items
                            .iter()
                            .any(|row| row.is_locked && row.id == id.as_str())
                    })
                })
            {
                details.set(None);
            }
        });
        let rows = element_ref();
        let search_field = element_ref();
        let new_button = focus_ref();
        let new_focused = track_focus(new_button);
        Rc::new(Self {
            navigation_width: workbench::NavigationWidth::new(navigation_width),
            copy: editor.copy.clone(),
            editor,
            new_button,
            new_focused,
            details,
            row_cursor: stored(None),
            row_focused_since_scroll: Cell::new(false),
            viewable: stored(None),
            viewport: stored(Viewport::default()),
            reading_position: stored(Default::default()),
            resume: stored(None),
            layout: signal(prompt_list::Layout::List),
            pane_width: signal(0.),
            favorites: Favorites::new(),
            organize: organize::Organization::new(),
            context_menu: context_menu::ContextMenuState::new(),
            filter_bar: filter_bar::FilterBarState::new(),
            duplicate: context_menu::duplicate::DuplicateState::new(),
            toast: toast::UndoToast::new(),
            trash: trash::TrashState::new(),
            origin: RefCell::default(),
            away: Cell::new(None),
            page_authorization,
            rows,
            rows_focused: track_focus(rows),
            search_focused: track_focus(search_field),
            panel,
            context,
            context_open: signal(false),
            context_toggle: focus_ref(),
            context_close: focus_ref(),
            search: RefCell::default(),
            query_changed: signal_with((), SignalEquals::Never),
            scope_changed: signal_with((), SignalEquals::Never),
            trash_scope: signal(false),
            composing: signal(false),
            search_field,
            pager_previous: focus_ref(),
            pager_next: focus_ref(),
            published_query: RefCell::default(),
            pending: signal(false),
            pending_slow: signal(false),
            loading_timer: RefCell::default(),
            read_generation: Cell::new(0),
            in_flight: Cell::new(false),
            pending_refreshed: Cell::new(false),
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

    // The query, layout and page stay with the window. Only a page from the
    // same authorization generation can be remounted while its refresh runs.
    pub fn navigate(&self, visible: bool) -> bool {
        if self.visible.replace(visible) == visible {
            return false;
        }
        if !visible {
            self.away
                .set(self.page_authorization.get().map(|authorization| Visit {
                    authorization,
                    resume: Resume {
                        index: self.visible_cursor(),
                        viewport: self.viewport.get(),
                    },
                    search: self.search_focused.get(),
                }));
            self.leave_page();
            self.settle_search();
            self.search.borrow_mut().cancel_composition();
            self.composing.set(false);
            return false;
        }
        let visit = self.away.take();
        if let Some(visit) = visit
            && self.panel.state.authorization_snapshot().ok() == Some(visit.authorization)
        {
            let same = self
                .published_query
                .borrow()
                .as_ref()
                .is_some_and(|published| {
                    search::same_library_query(published, &self.search.borrow().library_query())
                });
            self.read_page(false, None, Some(visit));
            self.context.revalidate(&self.panel);
            if visit.search {
                let target = self.search_field;
                after_render(move || target.focus());
            }
            return visit.search || (same && visit.resume.index.is_some());
        }
        if visit.is_some() {
            self.invalidate();
        }
        self.refresh(false);
        false
    }

    // Tab moves the cursor without changing selection. Do not scroll a
    // previously focused item back into view after the user scrolled past it.
    fn visible_cursor(&self) -> Option<usize> {
        self.row_cursor
            .get()
            .map(|cursor| cursor.index)
            .filter(|index| {
                self.surface.display.with_untracked(|screen| {
                    screen
                        .results()
                        .is_some_and(|page| *index < page.items.len())
                })
            })
            .or_else(|| self.selected_index())
            .filter(|index| {
                self.viewable
                    .get()
                    .is_none_or(|(first, last)| (first..=last).contains(index))
            })
    }

    fn selected_index(&self) -> Option<usize> {
        self.surface.selected.with_untracked(|id| {
            let id = id.as_deref()?;
            self.surface.display.with_untracked(|screen| {
                screen
                    .results()?
                    .items
                    .iter()
                    .position(|item| item.id == id)
            })
        })
    }

    fn cancel_timer(&self) {
        if let Some(task) = self.debounce.take() {
            task.cancel();
        }
    }

    fn cancel_loading_timer(&self) {
        if let Some(task) = self.loading_timer.take() {
            task.cancel();
        }
    }

    fn next_generation(&self) -> u64 {
        let next = self.read_generation.get().wrapping_add(1);
        self.read_generation.set(next);
        next
    }

    fn schedule_loading_timer(&self, generation: u64) {
        self.cancel_loading_timer();
        let session = self.surface.session;
        self.panel.owner.run(|| {
            self.loading_timer
                .replace(Some(set_timeout(Duration::from_millis(200), move || {
                    if let Some(live) = session.get_untracked()
                        && live.read_generation.get() == generation
                        && live.pending.get_untracked()
                    {
                        live.loading_timer.take();
                        live.pending_slow.set(true);
                    }
                })));
        });
    }

    fn begin_pending(&self, generation: u64, keep_timer: bool) {
        self.pending.set(true);
        if !keep_timer {
            self.pending_slow.set(false);
            self.schedule_loading_timer(generation);
        }
    }

    fn clear_pending(&self) {
        self.cancel_loading_timer();
        self.in_flight.set(false);
        self.pending_refreshed.set(false);
        self.pending.set(false);
        self.pending_slow.set(false);
    }

    fn finish_pending(&self, generation: u64) {
        if self.read_generation.get() == generation {
            self.clear_pending();
        }
    }

    fn may_move_focus(&self, memory: Option<FocusMemory>) -> bool {
        if !self.visible.get()
            || self.panel.host.covers_content()
            || self.modal_active()
            || self.composing()
        {
            return false;
        }
        match memory
            .and_then(|focus| focus.0.get())
            .filter(|stop| stop.mounted())
        {
            None => true,
            Some(stop) => {
                self.rows_focused.get() || stop.is(self.pager_previous) || stop.is(self.pager_next)
            }
        }
    }

    fn revoke_page(&self) {
        batch(|| {
            self.copy.revoke();
            self.editor.revoke();
            self.invalidate();
            self.refresh(false);
        });
    }

    // A pointer or accessibility action may beat the authorization watcher.
    pub(crate) fn accepts_row(&self, index: usize, id: &str) -> bool {
        if !self.visible.get()
            || self.panel.host.covers_content()
            || self.composing()
            || self.pending.get_untracked()
            || self.modal_active()
        {
            return false;
        }
        if self
            .page_authorization
            .get()
            .is_none_or(|access| self.panel.state.authorization_snapshot().ok() != Some(access))
        {
            self.revoke_page();
            return false;
        }
        self.surface.display.with_untracked(|screen| {
            screen
                .results()
                .and_then(|page| page.items.get(index))
                .is_some_and(|row| row.id == id)
        })
    }

    fn invalidate(&self) {
        self.away.set(None);
        self.page_authorization.set(None);
        self.published_query.replace(None);
        self.context.offset.replace(0.);
        self.context.clear();
        self.origin.take();
        self.context_menu.dismiss_without_focus();
        self.filter_bar.dismiss_without_focus();
        self.duplicate.dismiss_dialog();
        self.duplicate.dismiss_notice();
        self.toast.dismiss();
        self.organize.revoke();
        self.search.borrow_mut().view.select(None);
        self.surface.selected.set(None);
        self.leave_page();
        self.surface.display.set(Screen::Loading);
    }

    fn leave_page(&self) {
        self.cancel_timer();
        self.next_generation();
        self.clear_pending();
        self.resume.replace(None);
        self.reading_position.replace(Default::default());
        self.context.invalidate();
        self.context_open.set(false);
        self.context_menu.dismiss_without_focus();
        self.filter_bar.dismiss_without_focus();
        self.duplicate.dismiss_dialog();
        self.organize.dismiss();
        self.trash.dismiss();
        self.favorites.leave_page();
        self.search.borrow_mut().view.invalidate();
        self.details.set(None);
    }

    pub fn composing(&self) -> bool {
        self.composing.get() || self.filter_bar.composing()
    }

    fn settle_search(&self) {
        if self.search.borrow_mut().commit_pending() {
            self.organize.scope_changed();
            self.query_changed.set(());
        }
    }

    pub(crate) fn in_trash(&self) -> bool {
        self.search.borrow().in_trash()
    }

    pub(crate) fn in_trash_reactive(&self) -> bool {
        self.trash_scope.get()
    }

    pub(crate) fn published_in_trash(&self) -> bool {
        matches!(
            self.published_query.borrow().as_ref(),
            Some(LibraryQuery::Trash(_))
        )
    }

    pub(crate) fn enter_trash(&self) {
        if !self.visible.get()
            || self.panel.host.covers_content()
            || self.modal_active()
            || self.in_trash()
        {
            return;
        }
        self.change(Change::EnterTrash);
    }

    pub(crate) fn library_filtered(&self) -> bool {
        let search = self.search.borrow();
        search.in_trash()
            || search::has_rail_filters(search.view.query())
            || search::has_classification_filters(search.view.query())
    }

    fn empty_focus_target(&self) -> ElementRef {
        if self.filtered() || self.in_trash() {
            self.search_field
        } else {
            self.new_button
        }
    }

    pub(crate) fn library_filtered_reactive(&self) -> bool {
        self.scope_changed.get();
        self.library_filtered()
    }

    pub(crate) fn clear_filters(&self) {
        if !self.visible.get()
            || self.panel.host.covers_content()
            || self.modal_active()
            || !self.library_filtered()
        {
            return;
        }
        self.change(Change::ClearFilters);
    }

    fn change(&self, change: Change<'_>) {
        // Commands can set the destination while away. Navigation will fetch it.
        if !self.visible.get() && !matches!(change, Change::ShowFavorites) {
            return;
        }
        self.cancel_timer();
        self.context_menu.dismiss_without_focus();
        self.organize.return_to_toggle.replace(false);
        self.favorites.leave_page();
        batch(|| {
            let page_move = matches!(change, Change::Page(_));
            let filters = !matches!(
                change,
                Change::Composition(_) | Change::Text(_) | Change::Clear | Change::Page(_)
            );
            let (dispatch, changed) = self
                .search
                .borrow_mut()
                .change_with_batch(change, self.organize.has_selection());
            let in_trash = self.in_trash();
            if self.trash_scope.get_untracked() != in_trash {
                self.trash_scope.set(in_trash);
            }
            self.composing.set(dispatch == Dispatch::Hold);
            if changed {
                self.organize.scope_changed();
            }
            self.surface.selected.set(None);
            if filters {
                self.scope_changed.set(());
            }
            self.query_changed.set(());
            match dispatch {
                Dispatch::Hold => {
                    if !self.in_flight.get() {
                        self.next_generation();
                        self.clear_pending();
                    }
                }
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
                    let generation = self.next_generation();
                    self.in_flight.set(false);
                    self.pending_refreshed.set(false);
                    self.begin_pending(generation, false);
                    let session = self.surface.session;
                    self.panel.owner.run(|| {
                        // Leave most of the input-to-display budget for SQLite
                        // and presentation. No keystroke waits on a worker.
                        self.debounce.replace(Some(set_timeout(
                            Duration::from_millis(40),
                            move || {
                                if let Some(live) = session.get_untracked() {
                                    live.debounce.take();
                                    live.read_page_with(false, None, None, Some(generation));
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
        self.context_open.get() || self.task_modal_active()
    }

    pub(super) fn blocking_modal_active(&self) -> bool {
        self.context_open.get()
            || self.details.get().is_some()
            || self.copy.active()
            || self.editor.active()
            || self.organize.open()
            || self.trash.open()
            || self.duplicate.open()
    }

    fn task_modal_active(&self) -> bool {
        self.details.get().is_some()
            || self.copy.active()
            || self.editor.active()
            || self.organize.open()
            || self.trash.open()
            || self.context_menu.open()
            || self.filter_bar.open()
            || self.duplicate.open()
    }

    pub fn create(&self) {
        self.create_from(Invoker::Control(self.new_button));
    }

    pub(crate) fn create_from(&self, target: Invoker) {
        if self.panel.host.covers_content() || self.modal_active() || self.favorite_pending() {
            return;
        }
        if self.in_trash() {
            self.change(Change::ClearFilters);
        }
        self.origin.replace(Some(Origin {
            target: Some(target),
            row: None,
            viewport: self.viewport.get(),
        }));
        let folder = self.search.borrow().view.active_folder().map(str::to_owned);
        self.editor.create(folder);
    }

    pub fn edit(&self, index: usize, ids: Vec<SharedString>, target: ElementRef) {
        let id = ids[index].to_string();
        self.origin.replace(Some(Origin {
            target: Some(Invoker::Control(target)),
            row: Some((index, ids)),
            viewport: self.viewport.get(),
        }));
        self.editor.open(id);
    }

    fn restore_target(&self, target: ElementRef) {
        let fallback = if self.context_open.get_untracked() {
            self.context_close
        } else {
            self.search_field
        };
        Invoker::Control(target).restore(fallback);
    }

    fn finish_edit(&self, finish: Finish) {
        let Some(origin) = self.origin.take() else {
            // Locking invalidates the return target, not a surviving public edit.
            if finish.changed {
                if self.visible.get() {
                    self.refresh(false);
                } else {
                    self.context.counts.refresh(&self.panel);
                }
            }
            if let Some(receipt) = finish.trashed {
                self.show_trash_toast(receipt);
            }
            return;
        };
        if !finish.changed
            && let Some(target) = origin.target
        {
            // A refresh can replace the invoking cell under the editor.
            // Resolve against the current page and viewport, without another
            // read or transferring the old selection to its neighbor.
            if let Invoker::Control(button) = target
                && button.node().is_none()
                && let Some((index, ids)) = &origin.row
            {
                let next = self.surface.display.with_untracked(|screen| {
                    let page = screen.results()?;
                    nearest(ids, *index, page.items.iter().map(|item| item.id.as_str()))
                });
                if let Some(index) = next {
                    self.resume.replace(Some(Resume {
                        index: Some(index),
                        viewport: self.viewport.get(),
                    }));
                    self.surface.display.update(|_| {});
                } else {
                    self.restore_target(self.empty_focus_target());
                }
                return;
            }
            return target.restore(self.search_field);
        }
        self.reload(false, Some(origin));
        if finish.changed {
            self.context.refresh(&self.panel);
        }
        if let Some(receipt) = finish.trashed {
            self.show_trash_toast(receipt);
        }
    }

    fn reload(&self, user_action: bool, origin: Option<Origin>) {
        self.read_page_with(user_action, origin.map(FocusGoal::Origin), None, None);
    }

    pub(super) fn reload_strict_origin(&self, origin: Origin) {
        self.read_page_with(false, Some(FocusGoal::OriginStrict(origin)), None, None);
    }

    pub(super) fn reload_batch_toolbar(&self, fallback: ElementRef) {
        self.read_page_with(
            false,
            Some(FocusGoal::BatchToolbar { fallback }),
            None,
            None,
        );
    }

    fn reload_restored(&self, id: String, restore_focus: bool) {
        let goal = restore_focus.then_some(FocusGoal::Restored(id));
        self.read_page_with(false, goal, None, None);
    }

    pub(super) fn reload_duplicated(
        &self,
        id: String,
        title: String,
        auth: AuthorizationSnapshot,
        origin: Origin,
    ) {
        self.read_page_with(
            false,
            Some(FocusGoal::Duplicated {
                id,
                title,
                auth,
                origin,
            }),
            None,
            None,
        );
    }

    fn reload_keeping_timer(&self, user_action: bool, origin: Option<Origin>) {
        let keep = self
            .pending
            .get_untracked()
            .then(|| self.read_generation.get());
        self.read_page_with(user_action, origin.map(FocusGoal::Origin), None, keep);
    }

    fn read_page(&self, user_action: bool, origin: Option<Origin>, visit: Option<Visit>) {
        self.read_page_with(user_action, origin.map(FocusGoal::Origin), visit, None);
    }

    fn read_page_with(
        &self,
        user_action: bool,
        origin: Option<FocusGoal>,
        visit: Option<Visit>,
        kept_generation: Option<u64>,
    ) {
        self.cancel_timer();
        self.context_menu.dismiss_without_focus();
        self.resume.replace(None);
        if self.search.borrow().composing || !self.visible.get() {
            if let Some(generation) = kept_generation {
                self.finish_pending(generation);
            }
            if let Some(FocusGoal::Duplicated {
                id, title, auth, ..
            }) = origin
            {
                self.show_duplicate_notice(id, title, auth, true);
            }
            return;
        }
        self.settle_search();
        self.details.set(None);
        let resume = self.resume;
        let display = self.surface.display;
        let state = &self.panel.state;
        let session = self.surface.session;
        let (request, query) = match self.search.borrow_mut().request(state) {
            Ok(request) => request,
            Err(error) => {
                batch(|| {
                    self.next_generation();
                    self.clear_pending();
                    self.published_query.replace(None);
                    self.reading_position.replace(Default::default());
                    display.set(Screen::Failed(error));
                });
                if let Some(FocusGoal::Duplicated {
                    id, title, auth, ..
                }) = origin
                {
                    self.show_duplicate_notice(id, title, auth, true);
                }
                return;
            }
        };
        let authorization = request.authorization();
        if visit.is_some_and(|v| v.authorization != authorization)
            || self
                .page_authorization
                .get()
                .is_some_and(|page| page != authorization)
        {
            self.invalidate();
            return self.refresh(false);
        }
        let ready = display.with_untracked(|screen| matches!(screen, Screen::Ready { .. }));
        let matches_query = ready
            && self
                .published_query
                .borrow()
                .as_ref()
                .is_some_and(|published| search::same_library_query(published, &query));
        let returning_same = visit.is_some() && matches_query;
        let visit = visit.filter(|_| {
            matches_query && display.with_untracked(|screen| screen.results().is_some())
        });
        let generation = kept_generation.unwrap_or_else(|| self.next_generation());
        self.in_flight.set(true);
        self.pending_refreshed.set(user_action);
        if returning_same {
            self.cancel_loading_timer();
            self.pending.set(false);
            self.pending_slow.set(false);
            if let Some(visit) = visit {
                self.row_focused_since_scroll.set(false);
                resume.replace(Some(Resume {
                    index: visit.resume.index.filter(|_| !visit.search),
                    viewport: visit.resume.viewport,
                }));
            }
        } else {
            self.begin_pending(generation, kept_generation.is_some());
        }
        let state = state.clone();
        let selected = self.surface.selected;
        let memory = self.panel.owner.run(use_context::<FocusMemory>);
        self.panel.owner.run(|| {
            spawn(async move {
                let worker = state.clone();
                let requested_offset = query.offset();
                let delivered_query = query.clone();
                let page = blocking(move || fetch_library_page(query, &worker))
                    .await
                    .unwrap_or_else(|_| Err(AppError::internal("Library worker stopped")));
                // No new projection means no remount and no second focus request.
                if returning_same
                    && page.as_ref().is_ok_and(|page| {
                        display.with_untracked(|screen| match screen {
                            Screen::Ready { page: current, .. } => current == page,
                            _ => false,
                        })
                    })
                {
                    batch(|| {
                        if let Err(error) = request.publish(&state, || {
                            if let Some(live) = session.get_untracked() {
                                live.finish_pending(generation);
                            }
                        }) {
                            if let Some(live) = session.get_untracked()
                                && live.read_generation.get() == generation
                            {
                                live.published_query.replace(None);
                                live.clear_pending();
                            }
                            display.set(Screen::Failed(error));
                        }
                    });
                    return;
                }
                let is_origin = origin.is_some();
                let dup_fallback = match &origin {
                    Some(FocusGoal::Duplicated {
                        id, title, auth, ..
                    }) => Some((id.clone(), title.clone(), *auth)),
                    _ => None,
                };
                Screen::deliver_with(
                    request,
                    &state,
                    display,
                    page,
                    user_action,
                    |page| {
                        let corrected = page.offset != requested_offset;
                        let Some(live) = session.get_untracked() else {
                            return;
                        };
                        live.finish_pending(generation);
                        live.page_authorization.set(Some(authorization));
                        let mut resolved_query = delivered_query;
                        if corrected {
                            resolved_query.set_offset(page.offset);
                            live.search.borrow_mut().set_offset(page.offset);
                        }
                        live.published_query.replace(Some(resolved_query));
                        if let Some(visit) = visit {
                            live.reconcile_visit(visit, page, memory);
                        } else {
                            live.reading_position.replace(Default::default());
                        }
                        // A refresh can reveal external deletions. Keep the reviewed
                        // IDs for conflict reporting until the user clears them.
                        if page.total == 0
                            && !live.filtered()
                            && live.organize.batch.get_untracked()
                            && !live.organize.has_selection()
                        {
                            let restore = live.organize.return_to_toggle.get();
                            live.organize.leave_batch();
                            if restore {
                                let live = live.clone();
                                after_render(move || {
                                    if live.visible.get() && !live.modal_active() {
                                        live.empty_focus_target().focus();
                                    }
                                });
                            }
                        }
                        if let Some(goal) = origin {
                            match goal {
                                FocusGoal::Origin(origin) => {
                                    let index = origin.row.and_then(|(index, ids)| {
                                        if corrected {
                                            return page.items.len().checked_sub(1);
                                        }
                                        nearest(
                                            &ids,
                                            index,
                                            page.items.iter().map(|item| item.id.as_str()),
                                        )
                                    });
                                    let restore = live.can_restore(memory);
                                    if let Some(index) = index {
                                        selected.set(Some(page.items[index].id.clone()));
                                    } else if restore {
                                        live.restore_target(live.empty_focus_target());
                                    }
                                    if !page.items.is_empty() {
                                        resume.replace(Some(Resume {
                                            index: index.filter(|_| restore),
                                            viewport: origin.viewport,
                                        }));
                                    }
                                }
                                FocusGoal::OriginStrict(origin) => {
                                    let index = origin.row.and_then(|(index, ids)| {
                                        nearest_surviving(
                                            &ids,
                                            index,
                                            page.items.iter().map(|item| item.id.as_str()),
                                        )
                                    });
                                    let restore = live.can_restore(memory);
                                    if let Some(index) = index {
                                        selected.set(Some(page.items[index].id.clone()));
                                        resume.replace(Some(Resume {
                                            index: restore.then_some(index),
                                            viewport: origin.viewport,
                                        }));
                                    } else {
                                        if restore {
                                            live.restore_target(live.empty_focus_target());
                                        }
                                        if !page.items.is_empty() {
                                            resume.replace(Some(Resume {
                                                index: None,
                                                viewport: origin.viewport,
                                            }));
                                        }
                                    }
                                }
                                FocusGoal::BatchToolbar { fallback } => {
                                    let restore = live.can_restore(memory);
                                    if !page.items.is_empty() {
                                        resume.replace(Some(Resume {
                                            index: None,
                                            viewport: live.viewport.get(),
                                        }));
                                    }
                                    if restore {
                                        let target = if page.items.is_empty() {
                                            live.empty_focus_target()
                                        } else {
                                            fallback
                                        };
                                        live.restore_target(target);
                                    }
                                }
                                FocusGoal::Restored(id) => {
                                    let index = page.items.iter().position(|item| item.id == id);
                                    let restore = live.can_restore(memory);
                                    if index.is_some() {
                                        if restore {
                                            selected.set(Some(id));
                                        }
                                    } else if restore {
                                        live.restore_target(live.search_field);
                                    }
                                    if !page.items.is_empty() {
                                        resume.replace(Some(Resume {
                                            index: index.filter(|_| restore),
                                            viewport: live.viewport.get(),
                                        }));
                                    }
                                }
                                FocusGoal::Duplicated {
                                    id,
                                    title,
                                    auth,
                                    origin,
                                } => {
                                    let in_view = page.items.iter().position(|item| item.id == id);
                                    let restore = live.can_restore(memory);
                                    if let Some(index) = in_view {
                                        selected.set(Some(id.clone()));
                                        resume.replace(Some(Resume {
                                            index: restore.then_some(index),
                                            viewport: live.viewport.get(),
                                        }));
                                        if authorization == auth {
                                            live.present_duplicate_notice_unlocked(
                                                id, title, auth, false,
                                            );
                                        }
                                    } else {
                                        let index = origin.row.and_then(|(index, ids)| {
                                            if corrected {
                                                return page.items.len().checked_sub(1);
                                            }
                                            nearest(
                                                &ids,
                                                index,
                                                page.items.iter().map(|item| item.id.as_str()),
                                            )
                                        });
                                        if let Some(index) = index {
                                            selected.set(Some(page.items[index].id.clone()));
                                        } else if restore {
                                            live.restore_target(live.empty_focus_target());
                                        }
                                        if !page.items.is_empty() {
                                            resume.replace(Some(Resume {
                                                index: index.filter(|_| restore),
                                                viewport: origin.viewport,
                                            }));
                                        }
                                        if authorization == auth {
                                            live.present_duplicate_notice_unlocked(
                                                id, title, auth, true,
                                            );
                                        }
                                    }
                                }
                            }
                        } else if visit.is_none()
                            && let Some(pending_resume) = resume.get()
                            && pending_resume.index == Some(0)
                        {
                            if !live.may_move_focus(memory) {
                                resume.replace(Some(Resume {
                                    index: None,
                                    viewport: pending_resume.viewport,
                                }));
                            } else if page.items.is_empty() {
                                live.restore_target(live.empty_focus_target());
                            }
                        }
                        if selected.with_untracked(|id| {
                            id.as_ref()
                                .is_some_and(|id| !page.items.iter().any(|row| &row.id == id))
                        }) {
                            selected.set(None);
                        }
                    },
                    |_| {
                        let Some(live) = session.get_untracked() else {
                            return false;
                        };
                        if live.read_generation.get() == generation {
                            live.published_query.replace(None);
                            live.reading_position.replace(Default::default());
                            let page_move = !is_origin
                                && visit.is_none()
                                && resume.get().is_some_and(|r| r.index == Some(0));
                            live.clear_pending();
                            if page_move && live.may_move_focus(memory) {
                                let search = live.search_field;
                                after_render(move || search.focus());
                            }
                            if let Some((id, title, auth)) = &dup_fallback
                                && authorization == *auth
                            {
                                live.present_duplicate_notice_unlocked(
                                    id.clone(),
                                    title.clone(),
                                    *auth,
                                    true,
                                );
                            }
                            true
                        } else {
                            false
                        }
                    },
                );
            });
        });
    }
}

impl Session {
    fn can_restore(&self, memory: Option<FocusMemory>) -> bool {
        self.visible.get()
            && !self.panel.host.covers_content()
            && !self.modal_active()
            && !self.search_focused.get()
            && (self.rows_focused.get()
                || !memory
                    .and_then(|focus| focus.0.get())
                    .is_some_and(|stop| stop.mounted()))
    }

    fn reconcile_visit(&self, visit: Visit, page: &PromptPage, memory: Option<FocusMemory>) {
        let viewport = self.viewport.get();
        // Locked Info opened during this read owns focus, even if the original
        // visit started in search. Resolve its successor before unmounting.
        let removed = self.details.with_untracked(|id| {
            id.as_ref().is_some_and(|id| {
                !page
                    .items
                    .iter()
                    .any(|row| row.is_locked && row.id == id.as_str())
            })
        });
        let restore = if removed {
            self.details.set(None);
            self.visible.get() && !self.panel.host.covers_content() && !self.modal_active()
        } else {
            // A new focus event wins even when Shift+Tab returns to the
            // original row. Scrolling alone must not revive the old target.
            let unchanged =
                !visit.search && (viewport.offset - visit.resume.viewport.offset).abs() < 1.;
            (self.row_focused_since_scroll.get() || unchanged) && self.can_restore(memory)
        };
        if page.items.is_empty() {
            if restore {
                self.restore_target(self.empty_focus_target());
            }
            return;
        }
        // Recover focus by identity, never mutate selection to a different
        // prompt just because it now occupies the old index.
        let index = self.visible_cursor().filter(|_| restore).and_then(|index| {
            self.surface.display.with_untracked(|screen| {
                let old = screen.results()?;
                nearest_by(
                    &old.items,
                    index,
                    |item| item.id.as_str(),
                    page.items.iter().map(|row| row.id.as_str()),
                )
            })
        });
        self.resume.replace(Some(Resume { index, viewport }));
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
                // Finish reading before publishing the session. Once the divider
                // is interactive, no startup read can overwrite the user's choice.
                let width = workbench::NavigationWidth::read(&desktop);
                Ok::<_, AppError>((desktop, changes, saved, language, width))
            })
            .await
            .unwrap_or_else(|_| Err(AppError::internal("Startup worker stopped")));
            let (desktop, mut changes, saved, tray_language, width) = match opened {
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
            let live = Session::new(panel, surface, width);
            batch(|| {
                settings.set(Rc::new(saved));
                session.set(Some(live.clone()));
                live.refresh(false);
            });
            surface.ready(Some(tray_language));
            while changes.changed().await.is_ok() {
                // Remove visual and accessibility nodes together, even if lock and
                // unlock were coalesced by the watcher into one notification.
                live.revoke_page();
            }
        });
        workbench::mount(surface)
    }
}

impl Surface {
    pub fn copy(self) -> &'static LibraryText {
        LibraryText::for_tag(self.language.get())
    }

    pub fn rows(self) -> AnyElement {
        dynamic(move || {
            self.display.with(|screen| match screen.results() {
                Some(page) => {
                    let live = self
                        .session
                        .get()
                        .expect("a loaded page belongs to a session");
                    let in_trash = live.published_in_trash();
                    view()
                        .flex_1()
                        .min_h(px(0.))
                        .flex_col()
                        .element_ref(&live.rows)
                        .child(prompt_list::content(
                            page,
                            self.design.get(),
                            self.language.get(),
                            self.selected,
                            live,
                            in_trash,
                        ))
                        .into_element()
                }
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
        let in_trash = live
            .as_ref()
            .is_some_and(|session| session.published_in_trash());
        let trash_words = trash::TrashWords::for_tag(self.language.get());
        let empty_override = if in_trash {
            Some(if filtered {
                trash_words.no_matches
            } else {
                trash_words.empty_state
            })
        } else {
            filtered.then_some(words.empty)
        };
        let message = match screen {
            Screen::Failed(error) if live.is_some() => {
                format!("{} · {}", words.read_failed, error.code_str())
            }
            _ => screen.message(copy, empty_override),
        };
        let message = SharedString::from(message);
        let slow = live.as_ref().map(|session| session.pending_slow);
        let pending = live.as_ref().map(|session| session.pending);
        let loading = copy.loading;
        let startup_loading = matches!(screen, Screen::Loading);
        let status = computed(move || {
            if slow.is_some_and(|s| s.get()) {
                SharedString::from(loading)
            } else {
                message.clone()
            }
        });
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
                text(move || status.get())
                    .test_id("search-results")
                    .role(AccessibilityRole::Status)
                    .label(move || status.get())
                    .accessibility_state(move || AccessibilityState {
                        busy: startup_loading || pending.is_some_and(|p| p.get()),
                        ..Default::default()
                    })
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
                    if !live.pending.get_untracked() {
                        let target = live.search_field;
                        live.reload(false, None);
                        after_render(move || target.focus());
                    }
                })
                .test_id("search-retry"),
            ),
            Screen::Ready { .. } if filtered => body.child(live.reset_button(words, colors)),
            Screen::Ready { .. } if in_trash => body,
            Screen::Ready { .. } => body
                .child(
                    text(words.local)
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

    pub fn rail_create(self: &Rc<Self>, colors: Palette, compact: Memo<bool>) -> AnyElement {
        let live = self.clone();
        let display = self.surface.display;
        let show = computed(move || {
            live.scope_changed.get();
            display.with(|screen| {
                !matches!(screen, Screen::Ready { page, .. } if page.items.is_empty() && !live.filtered() && !live.in_trash())
            })
        });
        let live = self.clone();
        dynamic(move || {
            show.get().then(|| {
                use workbench::rail;
                let title = live.editor.new_label();
                let target = live.new_button;
                if live.new_focused.get() {
                    after_render(move || target.focus());
                }
                let create = live.clone();
                rail::item(
                    compact,
                    colors,
                    rail::Icon::Create,
                    title,
                    target,
                    move || create.create(),
                )
                .test_id("prompt-new")
                .tooltip(rail::tooltip(title, colors))
            })
        })
        .into_element()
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

    #[test]
    fn suppressed_failure_preserves_the_retained_page() {
        use nsh_core::element::{Runtime, create_root};

        let root = tempfile::TempDir::new().unwrap();
        let state = startup::open(root.path()).unwrap();
        let mut view = prompthub_native::publication::LibraryView::default();
        let (request, _) = view.request(&state.state).unwrap();
        let runtime = Runtime::default();
        let _entered = runtime.enter();
        let (owner, display) = create_root(|| {
            signal_with(
                Screen::Ready {
                    page: PromptPage {
                        items: Vec::new(),
                        total: 7,
                        offset: 0,
                        limit: 50,
                        has_more: false,
                    },
                    refreshed: false,
                },
                SignalEquals::Never,
            )
        });
        Screen::deliver_with(
            request,
            &state.state,
            display,
            Err(AppError::internal("superseded failure")),
            false,
            |_| panic!("failure must not call ready"),
            |_| false,
        );
        assert!(display.with_untracked(|screen| {
            matches!(screen, Screen::Ready { page, .. } if page.total == 7)
        }));
        owner.dispose();
    }
}
