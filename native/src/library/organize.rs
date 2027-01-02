pub(super) mod folders;

use std::{collections::BTreeMap, rc::Rc, sync::Arc};

use nsh_core::{
    Checked, LiveRegion,
    element::{Composition, after_render, modal, on_key_with},
    prelude::*,
};
use prompthub_core::{
    commands::{
        folder::folder_change_at,
        prompt::{prompt_batch_at, prompt_tag_at},
    },
    error::{AppError, ErrorCode},
    models::Folder,
    services::{
        folder::{CreateFolderInput, FolderChange, UpdateFolderInput},
        prompt::{BatchChange, ClassificationBatchChange, ClassificationMutation},
    },
    state::{AppState, AuthorizationSnapshot},
};
use prompthub_native::routes::modal_keys;

use super::{Load, Origin, Session};
use crate::{
    classification_picker::{
        ClassificationDimension, ClassificationMode, LibraryCounts, PickerProps,
        classification_picker, commit_draft_input,
    },
    controls::{action, focus_ref, text_input, track_focus},
    design::Palette,
    workbench::rail::{Icon, tooltip},
};

crate::catalog!(
    Labels,
    "organize",
    multi_select,
    toggle_help,
    selected,
    hidden,
    scope_cleared,
    access_cleared,
    page,
    clear,
    delete,
    move_to_trash,
    delete_prompts,
    trash_note,
    cancel,
    failed,
    changed,
    unlock,
    saving,
    move_to,
    no_folder,
    add,
    tag_list,
    invalid,
    more,
    less,
    edit_tag,
    rename,
    tag_name,
    delete_tag,
    create_folder,
    edit_folder,
    folder_name,
    parent,
    root,
    up,
    down,
    save,
    set_classification,
    classification_title,
    batch_set_classification => valid_count,
    classification_invalid,
    delete_folder,
);

fn valid_count(template: &str) -> bool {
    template.matches("{count}").count() == 1 && template.matches(['{', '}']).count() == 2
}

impl Labels {
    fn count(&self, total: usize, off_page: usize) -> String {
        format!("{}: {total} · {}: {off_page}", self.selected, self.hidden)
    }

    pub(super) fn batch_classification_label(&self, count: usize) -> String {
        if count == 0 {
            self.set_classification.to_owned()
        } else {
            self.batch_set_classification
                .replace("{count}", &count.to_string())
        }
    }
}

type Selection = Arc<BTreeMap<String, i64>>;

#[derive(Clone, Copy, PartialEq)]
enum Notice {
    Scope,
    Access,
}

// A batch retains the first revision checked for each ID across pages.
pub(crate) struct Organization {
    pub batch: Signal<bool>,
    pub(super) expanded: Signal<bool>,
    pub(super) expand_button: ElementRef,
    selection: Signal<Selection>,
    notice: Signal<Option<Notice>>,
    toggle: ElementRef,
    pub(super) return_to_toggle: Stored<bool>,
    dialog: Signal<Option<Rc<Request>>>,
    busy: Signal<bool>,
    error: Signal<Option<ErrorCode>>,
}

#[derive(Clone)]
pub(super) enum Goal {
    Move,
    AddTags,
    SetClassification,
    Delete,
    Restore,
    PermanentDelete,
    Tag(String),
    DeleteTag(String),
    Folder(Option<String>),
    DeleteFolder(String),
}

pub(super) enum TargetScope {
    Batch {
        origin: Option<Origin>,
    },
    Single {
        id: String,
        title: SharedString,
        revision: i64,
        origin: Origin,
        classification: Option<(Vec<String>, Vec<String>)>,
    },
}

enum RequestScope {
    Batch { origin: Option<Origin> },
    Single { title: SharedString, origin: Origin },
}

struct Request {
    goal: Goal,
    scope: RequestScope,
    direct: bool,
    target: ElementRef,
    auth: Option<AuthorizationSnapshot>,
    selected: Selection,
    off_page: usize,
    tree: Arc<Vec<Folder>>,
    initial_classification: Option<(Vec<String>, Vec<String>)>,
    agent_counts: BTreeMap<String, u64>,
    model_counts: BTreeMap<String, u64>,
}

enum OwnedClassificationMutation {
    Add(Vec<String>),
    Replace(Vec<String>),
}

impl OwnedClassificationMutation {
    fn as_ref(&self) -> ClassificationMutation<'_> {
        match self {
            Self::Add(values) => ClassificationMutation::Add(values),
            Self::Replace(values) => ClassificationMutation::Replace(values),
        }
    }
}

enum Write {
    Move(Option<String>),
    AddTags(Vec<String>),
    SetClassification {
        agents: Option<OwnedClassificationMutation>,
        models: Option<OwnedClassificationMutation>,
    },
    Delete,
    Restore,
    PermanentDelete,
    Tag(String, Option<String>),
    Folder(Arc<Vec<Folder>>, FolderChange),
}

enum Committed {
    Batch,
    Tag(String, Option<String>),
    Folders(Vec<Folder>),
}

impl Write {
    fn run(
        self,
        ids: &Selection,
        auth: AuthorizationSnapshot,
        state: &AppState,
    ) -> Result<Committed, AppError> {
        let apply = |change| prompt_batch_at(ids, change, auth, state).map(|()| Committed::Batch);
        match self {
            Self::Move(folder) => apply(BatchChange::Move(folder.as_deref())),
            Self::AddTags(tags) => apply(BatchChange::AddTags(&tags)),
            Self::SetClassification { agents, models } => {
                apply(BatchChange::SetClassification(ClassificationBatchChange {
                    agents: agents.as_ref().map(OwnedClassificationMutation::as_ref),
                    models: models.as_ref().map(OwnedClassificationMutation::as_ref),
                }))
            }
            Self::Delete => apply(BatchChange::Trash),
            Self::Restore => apply(BatchChange::Restore),
            Self::PermanentDelete => apply(BatchChange::PermanentDelete),
            Self::Tag(old, new) => {
                prompt_tag_at(&old, new.as_deref(), auth, state)?;
                Ok(Committed::Tag(old, new))
            }
            Self::Folder(tree, change) => {
                folder_change_at(&tree, change, auth, state).map(Committed::Folders)
            }
        }
    }
}

impl Organization {
    pub fn new() -> Self {
        let toggle = focus_ref();
        Self {
            batch: signal(false),
            expanded: signal(false),
            expand_button: focus_ref(),
            selection: signal(Arc::default()),
            notice: signal(None),
            toggle,
            return_to_toggle: track_focus(toggle),
            dialog: signal_with(None, SignalEquals::Never),
            busy: signal(false),
            error: signal(None),
        }
    }

    pub fn open(&self) -> bool {
        self.dialog.with(Option::is_some)
    }

    pub(super) fn leave_batch(&self) {
        self.return_to_toggle.replace(false);
        self.batch.set(false);
        self.clear();
    }

    pub(super) fn dismiss(&self) {
        // Retire the request identity checked by the async completion.
        self.dialog.set(None);
        self.busy.set(false);
        self.error.set(None);
    }

    pub(super) fn has_selection(&self) -> bool {
        self.selection.with_untracked(|ids| !ids.is_empty())
    }

    pub(super) fn scope_changed(&self) {
        if self.has_selection() {
            self.dismiss();
            self.clear();
            self.notice.set(Some(Notice::Scope));
        }
    }

    pub(super) fn revoke(&self) {
        if self.batch.get_untracked() {
            let checked = self.has_selection();
            self.leave_batch();
            if checked {
                self.notice.set(Some(Notice::Access));
            }
        }
    }

    fn reviewing(&self, request: &Rc<Request>) -> bool {
        self.dialog
            .with_untracked(|r| r.as_ref().is_some_and(|r| Rc::ptr_eq(r, request)))
    }

    pub fn contains(&self, id: &str) -> bool {
        self.selection.with(|ids| ids.contains_key(id))
    }

    pub fn contains_untracked(&self, id: &str) -> bool {
        self.selection.with_untracked(|ids| ids.contains_key(id))
    }

    pub fn selected_count(&self) -> usize {
        self.selection.with_untracked(|ids| ids.len())
    }

    pub fn toggle(&self, id: &str, revision: i64) {
        self.notice.set(None);
        self.selection.update(|ids| {
            let ids = Arc::make_mut(ids);
            if ids.remove(id).is_none() {
                ids.insert(id.to_owned(), revision);
            }
        });
    }

    fn clear(&self) {
        self.notice.set(None);
        if self.has_selection() {
            self.selection.set(Arc::default());
        }
    }
}

impl Session {
    pub(crate) fn organization_words(&self) -> &'static Labels {
        Labels::for_tag(self.panel.language.get())
    }

    pub(super) fn batch_toggle(self: &Rc<Self>, colors: Palette) -> View {
        let w = self.organization_words();
        let live = self.clone();
        let mode = self.organize.batch;
        view()
            .element_ref(&self.organize.toggle)
            .test_id("batch-toggle")
            .accessible(true)
            .focusable(true)
            .role(AccessibilityRole::Checkbox)
            .label(w.multi_select)
            .tooltip(tooltip(w.multi_select, colors))
            .accessibility_state(move || AccessibilityState {
                checked: Some(if mode.get() {
                    Checked::True
                } else {
                    Checked::False
                }),
                ..Default::default()
            })
            .on_press(move || {
                if !live.modal_active() {
                    batch(|| {
                        let exiting = mode.get_untracked();
                        live.organize.clear();
                        mode.set(!exiting);
                        if exiting
                            && live
                                .surface
                                .display
                                .with_untracked(|s| s.results().is_none())
                        {
                            let search = live.search_field;
                            after_render(move || search.focus());
                        }
                    });
                }
            })
            .flex_none()
            .flex_row()
            .items_center()
            .justify_center()
            .gap_2()
            .px_2()
            .py_1()
            .min_h(px(36.))
            .rounded(px(6.))
            .map(|item| crate::controls::choice_feedback(item, colors))
            .hover(|s| s.checked(|s| s.bg(rgb(colors.rail))))
            .map(|item| {
                crate::workbench::rail::highlight_horizontal(
                    item,
                    computed(move || mode.get()),
                    colors,
                )
            })
            .child(
                view()
                    .size(px(24.))
                    .flex_none()
                    .border_1()
                    .border_color(rgb(colors.edge()))
                    .rounded(px(4.))
                    .items_center()
                    .justify_center()
                    .style_when(mode, |s| {
                        s.bg(rgb(colors.accent)).border_color(rgb(colors.accent))
                    })
                    .child(dynamic(move || {
                        mode.get().then(|| Icon::Check.draw(colors.on_accent()))
                    })),
            )
            .child(text(w.multi_select).text_sm().text_color(rgb(colors.ink)))
    }

    fn off_page(&self, ids: &BTreeMap<String, i64>) -> usize {
        if ids.is_empty() {
            return 0;
        }
        self.surface.display.with(|screen| {
            let shown = screen.results().map_or(0, |page| {
                page.items
                    .iter()
                    .filter(|p| ids.contains_key(&p.id))
                    .count()
            });
            ids.len() - shown
        })
    }

    fn select_page(&self) {
        if !self.organize.batch.get_untracked()
            || !self.visible.get()
            || self.panel.host.covers_content()
            || self.composing()
            || self.pending.get_untracked()
            || self.modal_active()
        {
            return;
        }
        let Some(auth) = self.page_authorization.get() else {
            return;
        };
        batch(|| {
            let admitted = self.panel.state.publish_if_current(auth, || {
                self.surface.display.with_untracked(|screen| {
                    let Some(page) = screen.results() else { return };
                    self.organize.notice.set(None);
                    self.organize.selection.update(|ids| {
                        let ids = Arc::make_mut(ids);
                        for row in &page.items {
                            if !ids.contains_key(row.id.as_str()) {
                                ids.insert(row.id.clone(), row.current_version);
                            }
                        }
                    });
                });
            });
            if !matches!(admitted, Ok(true)) {
                self.revoke_page();
            }
        });
    }

    pub(super) fn batch_toolbar(self: &Rc<Self>, colors: Palette) -> AnyElement {
        let live = self.clone();
        let notice = self.organize.notice;
        let batch_mode = self.organize.batch;
        let w = self.organization_words();
        view()
            .flex_col()
            .flex_none()
            .child(dynamic(move || {
                live.in_trash_reactive();
                batch_mode.get().then(|| live.batch_controls(colors))
            }))
            .child(dynamic(move || {
                if batch_mode.get() || notice.get() != Some(Notice::Access) {
                    return None;
                }
                Some(
                    view()
                        .test_id("batch-notice")
                        .accessible(true)
                        .label(w.access_cleared)
                        .accessibility_live_region(|| LiveRegion::Polite)
                        .px_3()
                        .py_1()
                        .child(text(w.access_cleared)),
                )
            }))
            .into_element()
    }

    fn batch_command(
        &self,
        label: &'static str,
        icon: Icon,
        colors: Palette,
        press: impl Fn() + 'static,
    ) -> View {
        self.batch_command_captioned(label, label, icon, colors, press)
    }

    fn batch_command_captioned(
        &self,
        caption: impl IntoReactive<SharedString>,
        label: &'static str,
        icon: Icon,
        colors: Palette,
        press: impl Fn() + 'static,
    ) -> View {
        // Keep all five commands visible without displacing the first row
        // when translated captions grow to several lines at larger scales.
        if self.panel.design.get().enlarged {
            icon.button(label, colors)
                .bg(rgb(colors.control()))
                .on_press(press)
        } else {
            action(caption, label, colors, press)
        }
    }

    fn batch_controls(self: &Rc<Self>, colors: Palette) -> View {
        let w = self.organization_words();
        let ids = self.organize.selection;
        let display = self.surface.display;
        let empty = computed(move || ids.with(|ids| ids.is_empty()));
        let composing = self.composing;
        let unavailable =
            computed(move || composing.get() || display.with(|screen| screen.results().is_none()));
        let counter = self.clone();
        let count = computed(move || ids.with(|ids| w.count(ids.len(), counter.off_page(ids))));
        let select = self.clone();
        let clear = self.clone();
        let mut bar = view()
            .flex_row()
            .flex_wrap()
            .gap_1()
            .px_3()
            .py_1()
            .items_center()
            .child(
                view()
                    .accessible(true)
                    .test_id("batch-count")
                    .label(move || count.get())
                    .accessibility_live_region(|| LiveRegion::Polite)
                    .style_when(self.panel.design.get().enlarged, |s| {
                        s.flex_1().min_w(px(0.))
                    })
                    .tooltip(tooltip(move || count.get(), colors))
                    .child(text(move || count.get()).tabular_nums().px_2().truncate()),
            )
            .child(
                self.batch_command(w.page, Icon::SelectPage, colors, move || {
                    select.select_page()
                })
                .test_id("batch-page")
                .disabled(unavailable)
                .disabled_style(|s| s.bg(rgb(colors.well()))),
            )
            .child(
                self.batch_command(w.clear, Icon::ClearSelection, colors, move || {
                    clear.organize.clear()
                })
                .test_id("batch-clear")
                .disabled(empty)
                .disabled_style(|s| s.bg(rgb(colors.well()))),
            );
        let in_trash = self.in_trash();
        if in_trash {
            let trash_words = self.trash_words();
            for (id, label, icon, goal) in [
                (
                    "batch-restore",
                    trash_words.restore,
                    Icon::Refresh,
                    Goal::Restore,
                ),
                (
                    "batch-delete-permanent",
                    trash_words.permanent_delete,
                    Icon::Delete,
                    Goal::PermanentDelete,
                ),
            ] {
                let target = focus_ref();
                let live = self.clone();
                bar = bar.child(
                    self.batch_command(label, icon, colors, move || {
                        live.begin_organization(goal.clone(), target)
                    })
                    .test_id(id)
                    .element_ref(&target)
                    .disabled(empty)
                    .disabled_style(|s| s.bg(rgb(colors.well()))),
                );
            }
        } else {
            let classify_label =
                computed(move || ids.with(|ids| w.batch_classification_label(ids.len())));
            for (id, label, icon, goal) in [
                ("batch-move", w.move_to, Icon::Move, Goal::Move),
                ("batch-add", w.add, Icon::AddTags, Goal::AddTags),
                (
                    "batch-classify",
                    w.set_classification,
                    Icon::Classify,
                    Goal::SetClassification,
                ),
                ("batch-delete", w.move_to_trash, Icon::Delete, Goal::Delete),
            ] {
                let target = focus_ref();
                let live = self.clone();
                let folders = self.context.folders.value;
                let needs_folders = matches!(goal, Goal::Move);
                let is_classify = matches!(goal, Goal::SetClassification);
                let saving = self.saving_favorite();
                let blocked = computed(move || {
                    empty.get()
                        || saving.get()
                        || (needs_folders && !folders.with(|f| matches!(f, Load::Ready(_))))
                });
                let mut button = if is_classify {
                    self.batch_command_captioned(
                        move || classify_label.get(),
                        label,
                        icon,
                        colors,
                        move || live.begin_organization(goal.clone(), target),
                    )
                } else {
                    self.batch_command(label, icon, colors, move || {
                        live.begin_organization(goal.clone(), target)
                    })
                }
                .test_id(id)
                .element_ref(&target)
                .disabled(blocked)
                .disabled_style(|s| s.bg(rgb(colors.well())));
                if is_classify {
                    button = button
                        .label(move || classify_label.get())
                        .tooltip(tooltip(move || classify_label.get(), colors));
                }
                bar = bar.child(button);
            }
        }
        let notice = self.organize.notice;
        let design = self.panel.design;
        let notice_row = view()
            .flex_none()
            .h(move || px(super::filters::line_height(design.get().scale, 24.)))
            .px_3()
            .justify_center()
            .child(dynamic(move || {
                (notice.get() == Some(Notice::Scope)).then(|| {
                    view()
                        .test_id("batch-notice")
                        .accessible(true)
                        .label(w.scope_cleared)
                        .tooltip(tooltip(w.scope_cleared, colors))
                        .accessibility_live_region(|| LiveRegion::Polite)
                        .min_w(px(0.))
                        .max_w_full()
                        .child(text(w.scope_cleared).text_sm().max_w_full().truncate())
                })
            }));
        view()
            .flex_col()
            .flex_shrink_0()
            .bg(rgb(colors.rail))
            .child(bar)
            .child(notice_row)
    }

    pub(super) fn manage_button(
        self: &Rc<Self>,
        goal: Goal,
        id: &str,
        label: String,
        colors: Palette,
    ) -> View {
        let target = focus_ref();
        let live = self.clone();
        let press = Rc::new(move || live.begin_organization(goal.clone(), target));
        let menu = press.clone();
        let key = press.clone();
        Icon::Manage
            .button(label, colors)
            .on_press(move || press())
            .on_context_menu(move |_: &ContextMenuEvent| menu())
            .capture_keys(super::filters::context_menu_keys())
            .on_key_down(move |event: &KeyEvent| {
                if super::filters::is_context_key(event) {
                    key();
                }
            })
            .element_ref(&target)
            .test_id(id)
    }

    fn confirm_removal(&self, request: &Request, goal: Goal) {
        if !self.panel.host.covers_content() && !self.organize.busy.get_untracked() {
            self.organize.error.set(None);
            self.organize.dialog.set(Some(Rc::new(Request {
                goal,
                scope: RequestScope::Batch { origin: None },
                direct: false,
                target: request.target,
                auth: request.auth,
                selected: request.selected.clone(),
                off_page: request.off_page,
                tree: request.tree.clone(),
                initial_classification: None,
                agent_counts: BTreeMap::new(),
                model_counts: BTreeMap::new(),
            })));
        }
    }

    pub(super) fn begin_organization(self: &Rc<Self>, goal: Goal, target: ElementRef) {
        self.begin_organization_for(goal, TargetScope::Batch { origin: None }, target);
    }

    pub(super) fn begin_organization_for(
        self: &Rc<Self>,
        goal: Goal,
        scope: TargetScope,
        target: ElementRef,
    ) {
        if let Some(request) = self.request_organization(goal, scope, target) {
            let direct_restore = request.direct && matches!(request.goal, Goal::Restore);
            let request = Rc::new(request);
            self.organize.dialog.set(Some(request.clone()));
            if direct_restore {
                self.submit_organization(request, Write::Restore);
            }
        }
    }

    fn request_organization(
        &self,
        goal: Goal,
        scope: TargetScope,
        target: ElementRef,
    ) -> Option<Request> {
        if self.panel.host.covers_content()
            || self.task_modal_active()
            || self.composing()
            || self.favorite_pending()
            || !self.visible.get()
        {
            return None;
        }
        let tree = self
            .context
            .folders
            .value
            .with_untracked(|folders| match folders {
                Load::Ready(folders) => Some(folders.clone()),
                _ if matches!(goal, Goal::Folder(_) | Goal::Move) => None,
                _ => Some(Arc::default()),
            })?;
        self.settle_search();
        let auth = self.panel.state.authorization_snapshot().ok();
        let (request_scope, selected, off_page, initial_classification) = match scope {
            TargetScope::Single {
                id,
                title,
                revision,
                origin,
                classification,
            } => {
                if self.pending.get_untracked() || self.published_in_trash() {
                    return None;
                }
                if auth.is_none() || auth != self.page_authorization.get() {
                    self.revoke_page();
                    return None;
                }
                let mut single = BTreeMap::new();
                single.insert(id, revision);
                (
                    RequestScope::Single { title, origin },
                    Arc::new(single),
                    0,
                    classification,
                )
            }
            TargetScope::Batch { origin } => {
                let selected = self.organize.selection.get_untracked();
                let is_batch = matches!(
                    goal,
                    Goal::Move
                        | Goal::AddTags
                        | Goal::SetClassification
                        | Goal::Delete
                        | Goal::Restore
                        | Goal::PermanentDelete
                );
                let off_page = if is_batch {
                    if matches!(
                        goal,
                        Goal::Move | Goal::AddTags | Goal::SetClassification | Goal::Delete
                    ) && self.published_in_trash()
                    {
                        return None;
                    }
                    if matches!(goal, Goal::Restore | Goal::PermanentDelete)
                        && !self.published_in_trash()
                    {
                        return None;
                    }
                    if selected.is_empty()
                        || !self.organize.batch.get_untracked()
                        || self.pending.get_untracked()
                    {
                        return None;
                    }
                    if auth.is_none() || auth != self.page_authorization.get() {
                        self.revoke_page();
                        return None;
                    }
                    self.off_page(&selected)
                } else {
                    0
                };
                (RequestScope::Batch { origin }, selected, off_page, None)
            }
        };
        let (agent_counts, model_counts) = if matches!(goal, Goal::SetClassification) {
            self.context
                .counts
                .value
                .with_untracked(|counts| match counts {
                    Load::Ready(counts) => (counts.agents.clone(), counts.models.clone()),
                    _ => (BTreeMap::new(), BTreeMap::new()),
                })
        } else {
            (BTreeMap::new(), BTreeMap::new())
        };
        let direct = matches!(goal, Goal::Restore) && auth.is_some();
        self.organize
            .error
            .set(auth.is_none().then_some(ErrorCode::Unauthorized));
        Some(Request {
            goal,
            scope: request_scope,
            direct,
            target,
            auth,
            selected,
            off_page,
            tree,
            initial_classification,
            agent_counts,
            model_counts,
        })
    }

    fn cancel_organization(&self) {
        if self.panel.host.covers_content() || self.organize.busy.get_untracked() {
            return;
        }
        if let Some(request) = self.organize.dialog.get_untracked() {
            self.organize.dialog.set(None);
            match &request.scope {
                RequestScope::Single { origin, .. }
                | RequestScope::Batch {
                    origin: Some(origin),
                } => self.restore_origin(origin.clone()),
                RequestScope::Batch { origin: None } => self.restore_target(request.target),
            }
        }
    }

    fn submit_organization(self: &Rc<Self>, request: Rc<Request>, write: Write) {
        let Some(auth) = request.auth else { return };
        self.settle_search();
        if self.panel.host.covers_content()
            || self.composing()
            || self.organize.busy.get_untracked()
            || !self.organize.reviewing(&request)
        {
            return;
        }
        if self.panel.state.authorization_snapshot().ok() != Some(auth) {
            self.revoke_page();
            return;
        }
        self.organize.busy.set(true);
        self.organize.error.set(None);
        let live = self.clone();
        let state = self.panel.state.clone();
        let selected = request.selected.clone();
        self.panel.submit(async move {
            let result = blocking(move || write.run(&selected, auth, &state))
                .await
                .unwrap_or_else(|_| Err(AppError::internal("Organization worker stopped")));
            batch(|| {
                if !live.organize.reviewing(&request) {
                    return;
                }
                live.organize.busy.set(false);
                let mut focus = None;
                let mut single_origin = None;
                let mut strict_origin = None;
                let mut batch_toolbar = None;
                let is_classification = matches!(request.goal, Goal::SetClassification);
                let delivered = live.panel.state.publish_if_current(auth, || match result {
                    Err(error) => live.organize.error.set(Some(error.code)),
                    Ok(write) => {
                        live.organize.dialog.set(None);
                        live.context_open.set(false);
                        match &request.scope {
                            RequestScope::Single { origin, .. } => {
                                if is_classification {
                                    strict_origin = Some(origin.clone());
                                } else {
                                    single_origin = Some(origin.clone());
                                }
                            }
                            RequestScope::Batch { origin } => {
                                if is_classification {
                                    live.reconcile_organization(write);
                                    if let Some(origin) = origin {
                                        strict_origin = Some(origin.clone());
                                    } else {
                                        live.organize.return_to_toggle.replace(true);
                                        batch_toolbar = Some(live.organize.toggle);
                                    }
                                } else {
                                    focus = Some(match write {
                                        Committed::Batch => {
                                            // The read can finish before the platform reports
                                            // focus. A blur or a new query cancels this handoff.
                                            live.organize.return_to_toggle.replace(true);
                                            live.organize.toggle
                                        }
                                        _ => live.search_field,
                                    });
                                    live.reconcile_organization(write);
                                }
                            }
                        }
                    }
                });
                if !matches!(delivered, Ok(true)) {
                    live.revoke_page();
                } else if let Some(origin) = strict_origin {
                    live.reload_strict_origin(origin);
                    live.context.counts.refresh(&live.panel);
                } else if let Some(fallback) = batch_toolbar {
                    live.reload_batch_toolbar(fallback);
                    live.context.counts.refresh(&live.panel);
                } else if let Some(origin) = single_origin {
                    live.reload(false, Some(origin));
                    live.context.counts.refresh(&live.panel);
                } else if let Some(target) = focus {
                    live.reload(false, None);
                    // Preserve the viewport without letting the reloaded list steal
                    // focus back to a previously selected row from `target`.
                    live.resume.replace(Some(super::Resume {
                        index: None,
                        viewport: live.viewport.get(),
                    }));
                    live.context.counts.refresh(&live.panel);
                    after_render(move || target.focus());
                }
            });
        });
    }

    fn reconcile_organization(&self, write: Committed) {
        match write {
            Committed::Folders(folders) => {
                let mut search = self.search.borrow_mut();
                if let Some(id) = search.view.active_folder()
                    && !folders.iter().any(|f| f.id == id)
                {
                    search.view.folder(None);
                    self.organize.scope_changed();
                    self.query_changed.set(());
                    self.scope_changed.set(());
                }
                self.context.folders.replace(Arc::new(folders));
            }
            Committed::Tag(old, new) => {
                let mut search = self.search.borrow_mut();
                let query = search.view.edit_query();
                if let Some(tags) = &mut query.tags
                    && new.as_ref() != Some(&old)
                    && let Some(index) = tags.iter().position(|t| t == &old)
                {
                    tags.remove(index);
                    if let Some(name) = new
                        && !tags.contains(&name)
                    {
                        tags.insert(index, name);
                    }
                    if tags.is_empty() {
                        query.tags = None;
                    }
                    self.organize.scope_changed();
                    self.query_changed.set(());
                    self.scope_changed.set(());
                }
            }
            Committed::Batch => self.organize.clear(),
        }
    }

    pub(crate) fn organization_dialog(self: &Rc<Self>) -> AnyElement {
        let live = self.clone();
        dynamic(move || {
            live.organize.dialog.get().map(|request| {
                if request.direct && live.organize.busy.get() {
                    let message = if matches!(request.goal, Goal::Restore) {
                        live.trash_words().restoring
                    } else {
                        live.organization_words().saving
                    };
                    text(message)
                        .accessibility_live_region(|| LiveRegion::Polite)
                        .into_element()
                } else {
                    live.form(request).into_element()
                }
            })
        })
        .into_element()
    }

    fn destinations(
        &self,
        request: &Request,
        value: Signal<Option<String>>,
        root: &'static str,
    ) -> View {
        let design = self.panel.design;
        let host = self.panel.host;
        let busy = self.organize.busy;
        let option = |id: Option<String>, label: &str| {
            let test_id = format!("organize-destination-{}", id.as_deref().unwrap_or("none"));
            let match_id = id.clone();
            let active = computed(move || value.with(|v| *v == match_id));
            view()
                .test_id(&test_id)
                .element_ref(&focus_ref())
                .accessible(true)
                .role(AccessibilityRole::Button)
                .label(label.to_owned())
                .accessibility_state(move || AccessibilityState {
                    selected: active.get(),
                    ..Default::default()
                })
                .focusable(true)
                .disabled(busy)
                .on_press(move || {
                    if !host.covers_content() {
                        value.set(id.clone());
                    }
                })
                .px_2()
                .py_2()
                .style_when(active, |s| s.bg(move || rgb(design.get().colors.rail)))
                .focus_visible(|s| {
                    s.outline(px(2.))
                        .outline_color(move || rgb(design.get().colors.accent))
                })
                .child(text(label.to_owned()).style_when(active, |s| s.underline()))
        };
        let mut choices = vec![option(None, root)];
        folders::hierarchy(
            &request.tree,
            request.folder().map(|f| f.id.as_str()),
            |folder, _, path| {
                choices.push(option(Some(folder.id.clone()), path));
            },
        );
        view().flex_col().gap_1().children(choices)
    }

    fn form(self: &Rc<Self>, request: Rc<Request>) -> Dialog {
        let colors = self.panel.design;
        let w = self.organization_words();
        let busy = self.organize.busy;
        let error = self.organize.error;
        let close = self.clone();
        let cancel = self.clone();
        let escape = self.clone();
        let save = self.clone();
        let dismiss = focus_ref();
        let input = element_ref();
        crate::controls::remember_focus(input);
        let host = self.panel.host;
        let composing = signal(false);
        let value = signal(match &request.goal {
            Goal::Tag(name) => name.clone(),
            _ => request.folder().map(|f| f.name.clone()).unwrap_or_default(),
        });
        let destination = signal(request.folder().and_then(|f| f.parent_id.clone()));
        let trash_words = self.trash_words();
        let (title, confirm) = match &request.goal {
            Goal::Folder(None) => (w.create_folder, w.save),
            Goal::Folder(Some(_)) => (w.edit_folder, w.save),
            Goal::DeleteFolder(_) => (w.delete_folder, w.delete),
            Goal::Tag(_) => (w.edit_tag, w.rename),
            Goal::DeleteTag(_) => (w.delete_tag, w.delete),
            Goal::Delete => (w.delete_prompts, w.move_to_trash),
            Goal::Restore => (trash_words.restore, trash_words.restore),
            Goal::PermanentDelete => (
                trash_words.confirm_batch_delete_title,
                trash_words.permanent_delete,
            ),
            Goal::Move => (w.move_to, w.move_to),
            Goal::AddTags => (w.add, w.add),
            Goal::SetClassification => (w.classification_title, w.save),
        };
        let is_classification = matches!(request.goal, Goal::SetClassification);
        let is_batch_scope = matches!(request.scope, RequestScope::Batch { .. });
        let (initial_agents, initial_models) =
            request.initial_classification.clone().unwrap_or_default();
        let selected_agents = signal(ClassificationDimension::Agent.normalize(&initial_agents));
        let selected_models = signal(ClassificationDimension::Model.normalize(&initial_models));
        let agent_draft = signal(String::new());
        let model_draft = signal(String::new());
        let agent_mode =
            (is_classification && is_batch_scope).then(|| signal(ClassificationMode::Add));
        let model_mode =
            (is_classification && is_batch_scope).then(|| signal(ClassificationMode::Add));
        let agent_input = element_ref();
        let model_input = element_ref();
        if is_classification {
            crate::controls::remember_focus(agent_input);
            crate::controls::remember_focus(model_input);
        }
        let high_friction = matches!(request.goal, Goal::PermanentDelete);
        let mut fields = view().flex_col().gap_2().p_1();
        let mut remove = None;
        let label = match &request.goal {
            Goal::Folder(_) => Some(w.folder_name),
            Goal::DeleteFolder(_) => {
                if let Some(folder) = request.folder() {
                    fields = fields.child(text(folder.name.clone()));
                }
                None
            }
            Goal::Tag(name) => {
                remove = Some(Goal::DeleteTag(name.clone()));
                Some(w.tag_name)
            }
            Goal::DeleteTag(name) => {
                fields = fields.child(text(name.clone()));
                None
            }
            goal => {
                match &request.scope {
                    RequestScope::Single { title, .. } => {
                        fields = fields.child(
                            text(title.clone())
                                .test_id("organize-target-title")
                                .font_weight(FontWeight::SEMIBOLD),
                        );
                    }
                    RequestScope::Batch { .. } => {
                        fields = fields.child(
                            text(w.count(request.selected.len(), request.off_page))
                                .test_id("organize-count")
                                .tabular_nums(),
                        );
                    }
                }
                if matches!(goal, Goal::Delete) {
                    fields = fields.child(text(w.trash_note).test_id("organize-note"));
                }
                if matches!(goal, Goal::PermanentDelete) {
                    fields = fields.child(
                        text(trash_words.batch_delete_warning(request.selected.len()))
                            .test_id("organize-warning")
                            .tabular_nums(),
                    );
                }
                if matches!(goal, Goal::Move) {
                    fields = fields.child(self.destinations(&request, destination, w.no_folder));
                }
                if matches!(goal, Goal::SetClassification) {
                    let clear_validation = Rc::new(move || {
                        if error.get_untracked() == Some(ErrorCode::Validation) {
                            error.set(None);
                        }
                    });
                    let disabled = computed(move || busy.get());
                    fields = fields
                        .child(classification_picker(PickerProps {
                            dimension: ClassificationDimension::Agent,
                            id_prefix: "organize-agent",
                            design: colors,
                            language: self.panel.language,
                            selected: selected_agents,
                            draft_input: agent_draft,
                            mode: agent_mode,
                            library_counts: Some(LibraryCounts::Static(
                                request.agent_counts.clone(),
                            )),
                            disabled,
                            composing,
                            input_ref: agent_input,
                            on_change: Some(clear_validation.clone()),
                        }))
                        .child(classification_picker(PickerProps {
                            dimension: ClassificationDimension::Model,
                            id_prefix: "organize-model",
                            design: colors,
                            language: self.panel.language,
                            selected: selected_models,
                            draft_input: model_draft,
                            mode: model_mode,
                            library_counts: Some(LibraryCounts::Static(
                                request.model_counts.clone(),
                            )),
                            disabled,
                            composing,
                            input_ref: model_input,
                            on_change: Some(clear_validation),
                        }));
                }
                matches!(goal, Goal::AddTags).then_some(w.tag_list)
            }
        };
        let initial = if is_classification {
            agent_input
        } else if let Some(label) = label {
            fields = fields.child(text(label)).child(
                text_input(label, colors)
                    .test_id("organize-input")
                    .element_ref(&input)
                    .value(value)
                    .readonly(busy)
                    .on_change(move |raw: &str| value.set(raw.to_owned()))
                    .on_composition_change(move |event: &Composition| {
                        composing.set(event.composing)
                    })
                    .on_blur(move || composing.set(false)),
            );
            input
        } else {
            dismiss
        };
        if matches!(request.goal, Goal::Folder(_)) {
            if let Some(folder) = request.folder() {
                remove = Some(Goal::DeleteFolder(folder.id.clone()));
                fields = fields.child(self.reorder_controls(&request, folder, value, destination));
            }
            fields = fields
                .child(text(w.parent).font_weight(FontWeight::SEMIBOLD))
                .child(self.destinations(&request, destination, w.root));
        }
        let remove = remove.map(|goal| {
            let live = self.clone();
            let request = request.clone();
            action(w.delete, w.delete, colors, move || {
                if !composing.get_untracked() {
                    live.confirm_removal(&request, goal.clone());
                }
            })
            .test_id("organize-delete")
            .disabled(busy)
        });
        after_render(move || initial.focus());
        effect(move || {
            if escape.panel.host.active() && !composing.get() {
                let escape = escape.clone();
                on_key_with("escape", modal_keys(), move |_| {
                    escape.cancel_organization()
                });
            }
        });
        let submit = move || {
            if composing.get_untracked() || busy.get_untracked() {
                return;
            }
            let write = match &request.goal {
                Goal::Folder(_) => {
                    request.folder_change(value.get_untracked(), destination.get_untracked())
                }
                Goal::DeleteFolder(id) => {
                    Write::Folder(request.tree.clone(), FolderChange::Delete(id.clone()))
                }
                Goal::Tag(name) => Write::Tag(
                    name.clone(),
                    Some(value.with_untracked(|s| s.trim().to_owned())),
                ),
                Goal::DeleteTag(name) => Write::Tag(name.clone(), None),
                Goal::Move => Write::Move(destination.get_untracked()),
                Goal::Delete => Write::Delete,
                Goal::Restore => Write::Restore,
                Goal::PermanentDelete => Write::PermanentDelete,
                Goal::AddTags => {
                    let tags: Vec<_> = value.with_untracked(|text| {
                        text.split([',', '，'])
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned)
                            .collect()
                    });
                    if tags.is_empty() {
                        error.set(Some(ErrorCode::Validation));
                        input.focus();
                        return;
                    }
                    Write::AddTags(tags)
                }
                Goal::SetClassification => {
                    commit_draft_input(
                        ClassificationDimension::Agent,
                        selected_agents,
                        agent_draft,
                        composing,
                    );
                    commit_draft_input(
                        ClassificationDimension::Model,
                        selected_models,
                        model_draft,
                        composing,
                    );
                    let agents = selected_agents.get_untracked();
                    let models = selected_models.get_untracked();
                    match request.scope {
                        RequestScope::Single { .. } => Write::SetClassification {
                            agents: Some(OwnedClassificationMutation::Replace(agents)),
                            models: Some(OwnedClassificationMutation::Replace(models)),
                        },
                        RequestScope::Batch { .. } => {
                            let agent_change = match agent_mode.map(|m| m.get_untracked()) {
                                Some(ClassificationMode::Replace) => {
                                    Some(OwnedClassificationMutation::Replace(agents))
                                }
                                _ if !agents.is_empty() => {
                                    Some(OwnedClassificationMutation::Add(agents))
                                }
                                _ => None,
                            };
                            let model_change = match model_mode.map(|m| m.get_untracked()) {
                                Some(ClassificationMode::Replace) => {
                                    Some(OwnedClassificationMutation::Replace(models))
                                }
                                _ if !models.is_empty() => {
                                    Some(OwnedClassificationMutation::Add(models))
                                }
                                _ => None,
                            };
                            if agent_change.is_none() && model_change.is_none() {
                                error.set(Some(ErrorCode::Validation));
                                agent_input.focus();
                                return;
                            }
                            Write::SetClassification {
                                agents: agent_change,
                                models: model_change,
                            }
                        }
                    }
                }
            };
            save.submit_organization(request.clone(), write);
        };
        let panel = crate::design::overlay(colors)
            .test_id("organize-dialog")
            .role(if high_friction {
                AccessibilityRole::AlertDialog
            } else {
                AccessibilityRole::Dialog
            })
            .label(title)
            .text_color(move || rgb(colors.get().colors.ink))
            .text_sm()
            .flex_col()
            .w_full()
            .max_w(px(if is_classification { 580. } else { 520. }))
            .max_h(px(if is_classification { 640. } else { 520. }))
            .p_5()
            .gap_3()
            .child(text(title).font_weight(FontWeight::SEMIBOLD).text_base())
            .child(
                scroll()
                    .test_id("organize-fields")
                    .min_h(px(0.))
                    .flex_shrink_1()
                    .child(fields),
            )
            .child(dynamic(move || {
                let message = if busy.get() {
                    w.saving
                } else {
                    match error.get()? {
                        ErrorCode::Unauthorized | ErrorCode::Locked => w.unlock,
                        ErrorCode::Validation => {
                            if is_classification {
                                w.classification_invalid
                            } else {
                                w.invalid
                            }
                        }
                        ErrorCode::NotFound | ErrorCode::Conflict => w.changed,
                        _ => w.failed,
                    }
                };
                Some(
                    text(message)
                        .test_id("organize-status")
                        .accessibility_live_region(|| LiveRegion::Polite),
                )
            }))
            .child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .justify_end()
                    .gap_2()
                    .child(remove)
                    .child(
                        action(w.cancel, w.cancel, colors, move || {
                            cancel.cancel_organization()
                        })
                        .test_id("organize-cancel")
                        .element_ref(&dismiss)
                        .disabled(busy),
                    )
                    .child(
                        action(confirm, confirm, colors, submit)
                            .test_id("organize-confirm")
                            .disabled(busy),
                    ),
            );
        modal()
            .animation(ModalAnimation::None)
            .close_on_escape(false)
            .close_on_backdrop_press(false)
            .on_cancel(move || {
                if !composing.get_untracked() {
                    close.cancel_organization();
                }
            })
            .child(self.panel.blocking(panel, move || host.active()).p_5())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batch_classification_label_formats_zero_and_count_in_all_locales() {
        for tag in prompthub_native::locale::LANGUAGES {
            let words = Labels::for_tag(tag);
            assert_eq!(
                words.batch_classification_label(0),
                words.set_classification
            );
            let rendered = words.batch_classification_label(4);
            assert!(rendered.contains('4'), "{tag}: {rendered}");
            assert!(!rendered.contains("{count}"), "{tag}: {rendered}");
        }
    }
}
