mod work;

use std::{cell::RefCell, rc::Rc, sync::Arc};

use nsh_core::{
    LiveRegion,
    element::{Owner, after_render},
    keymap::{Key, Keystroke},
    prelude::*,
};
use prompthub_core::{
    commands::data_path::maintenance::{Action, Preview},
    error::{AppError, ErrorCode},
    state::AccessPhase,
};
use prompthub_native::publication::LibraryView;

use crate::{
    controls::{FocusStop, Panel, action, field, focus_ref},
    design::{Design, Palette},
    preferences::{index::Item, row},
    workbench::rail::Icon,
};
use work::{Job, Notice, Page, Section};

crate::catalog!(
    Words,
    "maintenance",
    active,
    next,
    restart,
    path_hint,
    destination,
    preview,
    scan,
    no_sources,
    preview_recovery,
    unavailable,
    backup_hint,
    create,
    refresh,
    empty,
    created,
    deleted,
    restore,
    delete,
    cancel,
    current,
    migrate,
    switch_to,
    review_overwrite,
    overwrite,
    recover,
    copy_note,
    switch_note,
    overwrite_note,
    replace_note,
    delete_note,
    markers,
    working,
    failed,
    closed,
    invalid,
);

pub fn backup(panel: Panel) -> AnyElement {
    mount(panel, Section::Backup)
}

pub fn data_path(panel: Panel) -> AnyElement {
    mount(panel, Section::Path)
}

struct Session {
    panel: Panel,
    section: Section,
    owner: Owner,
    page: Signal<Page>,
    path: Signal<String>,
    loading: Signal<bool>,
    review: Signal<Option<Arc<Preview>>>,
    origin: Stored<Option<FocusStop>>,
    reads: RefCell<LibraryView>,
}

fn mount(panel: Panel, section: Section) -> AnyElement {
    let session = Rc::new(Session {
        panel,
        section,
        owner: Owner::current(),
        page: signal_with(Page::Waiting, SignalEquals::Never),
        path: signal(String::new()),
        loading: signal(false),
        review: signal_with(None, SignalEquals::Never),
        origin: stored(None),
        reads: RefCell::default(),
    });
    let on_open = session.clone();
    effect(move || {
        // A fresh section can open while the previous one is still draining.
        // Only read its status once the accepted work has finished.
        if !on_open.panel.maintenance_busy.get()
            && on_open
                .page
                .with_untracked(|page| matches!(page, Page::Waiting))
        {
            on_open.run(Job::Load);
        }
    });
    view()
        .flex_col()
        .child(dynamic(move || {
            let design = session.panel.design.get();
            let words = Words::for_tag(session.panel.language.get());
            let rows = session.clone();
            let dialog = session.clone();
            let loading = session.loading;
            view()
                .flex_col()
                .gap_2()
                .text_size(px(14.))
                .child(dynamic(move || {
                    rows.page.with(|page| rows.body(page, words, design))
                }))
                .child(dynamic(move || {
                    loading.get().then(|| announcement(words.working))
                }))
                .child(dynamic(move || {
                    let preview = dialog.review.get()?;
                    let dialog = dialog.clone();
                    Some(
                        dialog
                            .panel
                            .host
                            .present(move || dialog.confirmation(preview.clone(), words, design)),
                    )
                }))
        }))
        .into_element()
}

impl Session {
    fn run(self: &Rc<Self>, job: Job) {
        let busy = self.panel.maintenance_busy;
        if busy.get_untracked() || self.loading.get_untracked() {
            return;
        }
        let (permit, _) = match self.reads.borrow_mut().request(&self.panel.state) {
            Ok(request) => request,
            Err(error) => return self.page.set(Page::Failed(error)),
        };
        let writes = job.writes();
        let inspected = matches!(job, Job::Inspect(..)).then(|| self.path.get_untracked());
        let owner = if writes { self.panel.owner } else { self.owner };
        let section = self.section;
        let recovery = self.panel.data_recovery;
        let state = self.panel.state.clone();
        let session = self.clone();
        self.review.set(None);
        if writes {
            busy.set(true);
            self.page.set(Page::Working);
        } else if matches!(job, Job::Load) {
            self.page.set(Page::Working);
        } else {
            self.loading.set(true);
        }
        let worker = blocking(move || job.run(section, &state, recovery));
        owner.run(|| {
            spawn(async move {
                let result = worker
                    .await
                    .unwrap_or_else(|_| Err(AppError::internal("Maintenance worker stopped")))
                    .unwrap_or_else(Page::Failed);
                batch(|| {
                    if session.owner.is_live() {
                        session.loading.set(false);
                        if inspected.as_ref().is_some_and(|path| {
                            session.path.with_untracked(|current| current != path)
                        }) {
                            return;
                        }
                        let committed = permit.publish(&session.panel.state, || match result {
                            Page::Review(preview) => session.review.set(Some(preview)),
                            page => session.page.set(page),
                        });
                        match committed {
                            Ok(true) => {}
                            Ok(false) => session.page.set(Page::Waiting),
                            Err(error) => session.page.set(Page::Failed(error)),
                        }
                    }
                    if writes {
                        busy.set(false);
                    }
                });
                if !writes
                    && session.owner.is_live()
                    && session
                        .page
                        .with_untracked(|page| matches!(page, Page::Waiting))
                {
                    session.run(Job::Load);
                }
            });
        });
    }

    fn button(
        self: &Rc<Self>,
        caption: &'static str,
        label: impl Into<SharedString>,
        colors: Palette,
        target: Option<Item>,
        job: impl Fn() -> Job + 'static,
    ) -> View {
        let session = self.clone();
        let button = target.map_or_else(focus_ref, Item::target);
        action(caption, label, colors, move || {
            if !session.panel.host.accepts_dialog_input()
                || session.loading.get_untracked()
                || session.panel.maintenance_busy.get_untracked()
            {
                return;
            }
            // Reviewing an overwrite replaces the first dialog, not its caller.
            if session.review.with_untracked(Option::is_none) {
                session
                    .origin
                    .replace(FocusStop::capture(session.owner, button));
            }
            session.run(job());
        })
        .element_ref(&button)
    }

    fn body(self: &Rc<Self>, page: &Page, w: &'static Words, design: Design) -> View {
        let c = design.colors;
        let mut column = view()
            .flex_col()
            .gap(px(if design.compact { 8. } else { 12. }));
        let Page::Ready {
            status,
            backups,
            sources,
            notice,
        } = page
        else {
            if let Page::Failed(error) = page {
                let closed = self.panel.state.access_phase() == AccessPhase::FailedClosed;
                let message = if closed {
                    w.closed
                } else {
                    match error.code {
                        ErrorCode::CapabilityUnavailable => w.unavailable,
                        ErrorCode::Validation => w.invalid,
                        _ => w.failed,
                    }
                };
                column = column
                    .child(text(message).accessibility_live_region(|| LiveRegion::Assertive))
                    .child(text(format!("{}: {}", error.code_str(), error.message)));
                if !closed {
                    column = column.child(self.button(w.refresh, w.refresh, c, None, || Job::Load));
                }
                for item in [
                    Item::Create,
                    Item::Refresh,
                    Item::Restore,
                    Item::Delete,
                    Item::Destination,
                    Item::Preview,
                    Item::Scan,
                ] {
                    item.unavailable(message);
                }
                return column;
            }
            return column.child(announcement(w.working));
        };
        if status.restart_required {
            for item in [
                Item::Create,
                Item::Refresh,
                Item::Restore,
                Item::Delete,
                Item::Destination,
                Item::Preview,
                Item::Scan,
            ] {
                item.unavailable(w.restart);
            }
            column = column.child(announcement(w.restart));
        }
        column = column.child(location(w.active, status.active_path.clone(), c));
        if let Some(next) = &status.configured_path {
            column = column.child(location(w.next, next.clone(), c));
        }
        if let Some(notice) = notice {
            column = column.child(announcement(match notice {
                Notice::Created => w.created,
                Notice::Deleted => w.deleted,
            }));
        }
        if self.section == Section::Backup {
            let mut controls = actions();
            if !status.restart_required {
                controls = controls
                    .child(self.button(w.create, w.create, c, Some(Item::Create), || Job::Create))
                    .child(self.button(w.refresh, w.refresh, c, Some(Item::Refresh), || Job::Load));
                if backups.is_empty() {
                    Item::Restore.unavailable(w.empty);
                    Item::Delete.unavailable(w.empty);
                }
            }
            column = column.child(row(
                self.panel.design,
                Icon::Destination(prompthub_native::routes::Location::Backup),
                w.create,
                w.backup_hint,
                controls,
            ));
            if backups.is_empty() {
                column = column.child(text(w.empty));
            }
            for (index, entry) in backups.iter().enumerate() {
                let mut row = view()
                    .flex_col()
                    .gap_2()
                    .border_t(px(1.))
                    .border_color(rgb(c.line))
                    .pt_3()
                    .child(
                        text(entry.created_at.clone())
                            .tabular_nums()
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(text(entry.id.clone()).text_color(rgb(c.muted)));
                if !status.restart_required {
                    let mut buttons = actions();
                    for (caption, kind, item) in [
                        (w.restore, Action::Restore, Item::Restore),
                        (w.delete, Action::Delete, Item::Delete),
                    ] {
                        let id = entry.id.clone();
                        buttons = buttons.child(self.button(
                            caption,
                            format!("{caption}: {id}"),
                            c,
                            (index == 0).then_some(item),
                            move || Job::Backup(id.clone(), kind),
                        ));
                    }
                    row = row.child(buttons);
                }
                column = column.child(row);
            }
        } else if !status.restart_required {
            let path = self.path;
            column = column.child(
                row(
                    self.panel.design,
                    Icon::Destination(prompthub_native::routes::Location::DataPath),
                    w.destination,
                    w.path_hint,
                    self.button(w.preview, w.preview, c, Some(Item::Preview), move || {
                        Job::Inspect(path.get_untracked().into(), false)
                    }),
                )
                .child(
                    field(w.destination, path, c)
                        .element_ref(&Item::Destination.bind(element_ref()))
                        .mt_2(),
                ),
            );
            if !self.panel.data_recovery {
                Item::Scan.unavailable(w.unavailable);
                return column.child(text(w.unavailable));
            }
            column = column.child(
                view()
                    .border_t(px(1.))
                    .border_color(rgb(c.line))
                    .pt_3()
                    .child(
                        self.button(w.scan, w.scan, c, Some(Item::Scan), || Job::Scan)
                            .self_start(),
                    ),
            );
            if let Some(sources) = sources {
                if sources.is_empty() {
                    column = column.child(announcement(w.no_sources));
                }
                for source in sources {
                    let path = source.path.clone();
                    column = column.child(text(path.clone())).child(
                        self.button(
                            w.preview_recovery,
                            format!("{}: {path}", w.preview_recovery),
                            c,
                            None,
                            move || Job::Recover(path.clone().into()),
                        )
                        .self_start(),
                    );
                }
            }
        }
        column
    }

    fn confirmation(
        self: &Rc<Self>,
        preview: Arc<Preview>,
        w: &'static Words,
        design: Design,
    ) -> Dialog {
        let c = design.colors;
        let (caption, note) = match preview.action() {
            Action::Current => (w.current, None),
            Action::Migrate => (w.migrate, Some(w.copy_note)),
            Action::Switch => (w.switch_to, Some(w.switch_note)),
            Action::Overwrite => (w.overwrite, Some(w.overwrite_note)),
            Action::Recover => (w.recover, Some(w.replace_note)),
            Action::Restore => (w.restore, Some(w.replace_note)),
            Action::Delete => (w.delete, Some(w.delete_note)),
        };
        let target = preview.target().display().to_string();
        let label = format!("{caption}: {target}");
        let body = element_ref();
        let mut details = scroll()
            .element_ref(&body)
            .flex_1()
            .min_h(px(0.))
            .child(
                text(caption)
                    .role(AccessibilityRole::Header)
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(text(target).mt_2());
        if let Some(note) = note {
            details = details.child(text(note).mt_3());
        }
        if !matches!(preview.action(), Action::Current | Action::Delete) {
            details =
                details.child(location(w.active, preview.active().display().to_string(), c).mt_3());
        }
        if !preview.markers().is_empty() {
            let markers = preview
                .markers()
                .iter()
                .map(|m| m.name.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            details = details.child(text(format!("{}: {markers}", w.markers)).mt_3());
        }
        let review = self.review;
        let origin = self.origin;
        let dialog = element_ref();
        let host = self.panel.host;
        let cancel = move || {
            if host.accepts_dialog_input() {
                if let Some(stop) = origin.replace(None) {
                    stop.return_from(dialog);
                }
                review.set(None);
            }
        };
        let safe = focus_ref();
        after_render(move || safe.focus());
        let mut buttons = actions()
            .justify_end()
            .flex_none()
            .child(action(w.cancel, w.cancel, c, cancel).element_ref(&safe));
        if preview.action() == Action::Switch {
            let target = preview.target().to_owned();
            buttons = buttons.child(self.button(
                w.review_overwrite,
                w.review_overwrite,
                c,
                None,
                move || Job::Inspect(target.clone(), true),
            ));
        }
        if preview.action() != Action::Current {
            buttons = buttons.child(self.button(caption, label.clone(), c, None, move || {
                Job::Confirm(preview.clone())
            }));
        }
        let panel = crate::design::overlay(c)
            .element_ref(&dialog)
            .test_id("maintenance-confirmation")
            .role(AccessibilityRole::AlertDialog)
            .label(label)
            .capture_keys(KeyCapture::keys(
                [Key::PageUp, Key::PageDown, Key::Home, Key::End]
                    .into_iter()
                    .map(|key| Keystroke {
                        key,
                        modifiers: Default::default(),
                    }),
            ))
            .on_key_down(move |event: &KeyEvent| {
                if !event.default_prevented || event.is_composing {
                    return;
                }
                match event.key.as_str() {
                    "PageUp" => body.scroll_by(point(px(0.), px(-120.))),
                    "PageDown" => body.scroll_by(point(px(0.), px(120.))),
                    "Home" => body.scroll_to(point(px(0.), px(0.)), false),
                    "End" => body.scroll_to_end(false),
                    _ => {}
                }
            })
            .text_color(rgb(c.ink))
            .text_size(px(14.))
            .flex_col()
            .w_full()
            .max_w(px(600. * design.scale.max(1.)))
            .h_full()
            .max_h(px(400. * design.scale.max(1.)))
            .p_5()
            .gap_4()
            .child(details)
            .child(buttons);
        host.confirmation(panel, c, cancel)
    }
}

fn actions() -> View {
    view().flex_row().flex_wrap().gap_2()
}

fn location(label: &'static str, path: String, colors: Palette) -> View {
    view()
        .flex_col()
        .gap_1()
        .child(text(label).text_color(rgb(colors.muted)))
        .child(text(path).font_weight(FontWeight::SEMIBOLD))
}

fn announcement(message: &'static str) -> Text {
    text(message).accessibility_live_region(|| LiveRegion::Polite)
}
