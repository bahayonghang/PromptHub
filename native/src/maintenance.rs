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
    state::{AccessPhase, AuthorizationSnapshot},
};
use prompthub_native::publication::LibraryView;

use crate::{
    controls::{FocusStop, Panel, action, focus_ref},
    design::Design,
    preferences::{group, index::Item, row},
    workbench::rail::Icon,
};
use work::{Job, Notice, Page, Section};

// Mounted tests can release real worker results in either order.
#[cfg(test)]
#[derive(Clone)]
pub(crate) struct HoldPreview(pub std::sync::mpsc::Sender<tokio::sync::oneshot::Sender<()>>);

#[cfg(test)]
#[derive(Clone)]
pub(crate) struct HoldBackupList(pub tokio::sync::watch::Receiver<bool>);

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

// Backup and directory reads are independent. Only the first valid preview
// in a round can acquire the dialog. Advancing *on presentation* also retires
// contenders that finish after Cancel, or during an overwrite inspection.
#[derive(Clone, Copy)]
struct Reviews {
    round: Stored<u64>,
    active: Signal<Option<Rc<Review>>>,
    dialog: ElementRef,
    transfer: Memo<bool>,
}

struct Review {
    session: Rc<Session>,
    preview: Arc<Preview>,
    access: AuthorizationSnapshot,
}

impl Reviews {
    fn retire_pending(self) {
        self.round.replace(self.round.get() + 1);
    }

    fn available(self) -> bool {
        !self.transfer.get() && self.active.with(Option::is_none)
    }

    fn dismiss(self) {
        if let Some(review) = self.active.get_untracked() {
            let session = &review.session;
            if let Some(stop) = session.origin.replace(None)
                && session.panel.host.accepts_dialog_input()
                && self.dialog.node().is_some()
            {
                stop.return_from(self.dialog);
            }
            self.active.set(None);
        }
    }
}

pub(crate) fn groups(panel: Panel, transfer: Memo<bool>) -> (View, View) {
    let reviews = Reviews {
        round: stored(0),
        active: signal_with(None, SignalEquals::Never),
        dialog: element_ref(),
        transfer,
    };
    let language = panel.language;
    let host = panel.host;
    let busy = panel.maintenance_busy;
    effect(move || {
        if busy.get() || transfer.get() {
            reviews.retire_pending();
        }
    });
    effect(move || {
        let access = host.authorization.get();
        if let Some(review) = reviews.active.get()
            && Some(review.access) != access
        {
            reviews.dismiss();
        }
    });
    let copy = move || prompthub_native::locale::LibraryText::for_tag(language.get());
    let backups = group(panel.design, move || copy().backup)
        .test_id("data-backups")
        .child(mount(panel.clone(), Section::Backup, reviews));
    let directory = group(panel.design, move || copy().data_path)
        .test_id("data-directory")
        .child(mount(panel, Section::Path, reviews))
        .child(dynamic(move || {
            let review = reviews.active.get()?;
            let words = Words::for_tag(language.get());
            Some(host.present(move || review.confirmation(words)))
        }));
    (backups, directory)
}

struct Session {
    panel: Panel,
    section: Section,
    owner: Owner,
    page: Signal<Page>,
    path: Signal<String>,
    path_revision: Stored<u64>,
    invalid_path: Signal<bool>,
    loading: Signal<bool>,
    reviews: Reviews,
    origin: Stored<Option<FocusStop>>,
    reads: RefCell<LibraryView>,
    #[cfg(test)]
    hold: Option<HoldPreview>,
    #[cfg(test)]
    list: Option<HoldBackupList>,
}

fn mount(panel: Panel, section: Section, reviews: Reviews) -> View {
    let session = Rc::new(Session {
        panel,
        section,
        owner: Owner::current(),
        page: signal_with(Page::Waiting, SignalEquals::Never),
        path: signal(String::new()),
        path_revision: stored(0),
        invalid_path: signal(false),
        loading: signal(false),
        reviews,
        origin: stored(None),
        reads: RefCell::default(),
        #[cfg(test)]
        hold: use_context(),
        #[cfg(test)]
        list: use_context(),
    });
    let on_open = session.clone();
    effect(move || {
        // Another group or an earlier visit can finish a handoff. Refresh the
        // old read-only status without rebuilding unrelated drafts on every save.
        if on_open.panel.maintenance_busy.get() || on_open.loading.get() {
            return;
        }
        let pending = on_open.panel.state.access_phase() == AccessPhase::PendingRestart;
        if on_open.page.with(|page| {
            matches!(page, Page::Waiting)
                || matches!(page, Page::Ready { status, .. } if pending && !status.restart_required)
        }) {
            on_open.run(Job::Load);
        }
    });
    let language = session.panel.language;
    let loading = session.loading;
    let invalid_path = session.invalid_path;
    view()
        .flex_col()
        .gap_2()
        .child(dynamic(move || {
            let words = Words::for_tag(language.get());
            session.page.with(|page| session.body(page, words))
        }))
        .child(dynamic(move || {
            loading
                .get()
                .then(|| announcement(Words::for_tag(language.get()).working))
        }))
        .child(dynamic(move || {
            invalid_path.get().then(|| {
                text(Words::for_tag(language.get()).invalid)
                    .test_id("path-error")
                    .role(AccessibilityRole::Status)
                    .accessibility_live_region(|| LiveRegion::Assertive)
            })
        }))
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
        let round = matches!(job, Job::Inspect(..) | Job::Backup(..) | Job::Recover(_))
            .then(|| self.reviews.round.get());
        let access = permit.authorization();
        let path_revision = matches!(job, Job::Inspect(..)).then(|| self.path_revision.get());
        self.invalid_path.set(false);
        let owner = if writes { self.panel.owner } else { self.owner };
        let section = self.section;
        let recovery = self.panel.data_recovery;
        let state = self.panel.state.clone();
        let session = self.clone();
        if writes {
            busy.set(true);
            self.page.set(Page::Working);
        } else if matches!(job, Job::Load) {
            self.page.set(Page::Working);
        } else {
            self.loading.set(true);
        }
        #[cfg(test)]
        let list = section == Section::Backup && matches!(job, Job::Load);
        let worker = blocking(move || job.run(section, &state, recovery));
        owner.run(|| {
            spawn(async move {
                let result = worker
                    .await
                    .unwrap_or_else(|_| Err(AppError::internal("Maintenance worker stopped")))
                    .unwrap_or_else(Page::Failed);
                #[cfg(test)]
                if list
                    && let Some(HoldBackupList(mut gate)) = session.list.clone()
                    && gate.wait_for(|ready| *ready).await.is_err()
                {
                    return;
                }
                #[cfg(test)]
                if matches!(result, Page::Review(_))
                    && let Some(hold) = &session.hold
                {
                    let (release, wait) = tokio::sync::oneshot::channel();
                    hold.0.send(release).unwrap();
                    wait.await.unwrap();
                }
                batch(|| {
                    if session.owner.is_live() {
                        session.loading.set(false);
                        let reviews = session.reviews;
                        if path_revision.is_some_and(|r| r != session.path_revision.get())
                            || round.is_some_and(|started| {
                                started != reviews.round.get()
                                    || !untracked(|| reviews.available())
                                    || busy.get_untracked()
                            })
                        {
                            return;
                        }
                        let committed = permit.publish(&session.panel.state, || match result {
                            Page::Review(preview) => {
                                reviews.retire_pending();
                                reviews.active.set(Some(Rc::new(Review {
                                    session: session.clone(),
                                    preview,
                                    access,
                                })));
                            }
                            Page::Failed(error)
                                if path_revision.is_some()
                                    && error.code == ErrorCode::Validation =>
                            {
                                session.invalid_path.set(true);
                            }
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
            });
        });
    }

    fn button(
        self: &Rc<Self>,
        caption: &'static str,
        label: impl Into<SharedString>,
        colors: Memo<Design>,
        target: Option<Item>,
        job: impl Fn() -> Job + 'static,
    ) -> View {
        let session = self.clone();
        let button = focus_ref();
        let busy = session.panel.maintenance_busy;
        let loading = session.loading;
        let transfer = session.reviews.transfer;
        let disabled = computed(move || busy.get() || loading.get() || transfer.get());
        if let Some(item) = target {
            item.remember(button, None);
            let language = session.panel.language;
            item.resolve(move |_| {
                if disabled.get() {
                    Err(Words::for_tag(language.get()).working)
                } else {
                    Ok(button)
                }
            });
        }
        action(caption, label, colors, move || {
            if disabled.get_untracked()
                || !untracked(|| session.panel.host.active() && session.reviews.available())
                || !session.panel.host.accepts_dialog_input()
            {
                return;
            }
            session
                .origin
                .replace(FocusStop::capture(session.owner, button));
            session.run(job());
        })
        .disabled(disabled)
        .element_ref(&button)
    }

    fn body(self: &Rc<Self>, page: &Page, w: &'static Words) -> View {
        let c = self.panel.design;
        let mut column = view()
            .flex_col()
            .gap(move || px(if c.get().compact { 8. } else { 12. }));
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
                unavailable_actions(self.section, message);
                return column;
            }
            let copy = prompthub_native::locale::LibraryText::for_tag(self.panel.language.get());
            let title = match self.section {
                Section::Backup => copy.backup,
                Section::Path => copy.data_path,
            };
            Item::await_report(section_items(self.section), title);
            return column.child(announcement(w.working));
        };
        if status.restart_required {
            unavailable_actions(self.section, w.restart);
            column = column.child(announcement(w.restart));
        }
        if self.section == Section::Path {
            column = column.child(location(w.active, status.active_path.clone(), c));
            if let Some(next) = &status.configured_path {
                column = column.child(location(w.next, next.clone(), c));
            }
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
                    .child(
                        self.button(w.create, w.create, c, Some(Item::Create), || Job::Create)
                            .test_id("backup-create"),
                    )
                    .child(
                        self.button(w.refresh, w.refresh, c, Some(Item::Refresh), || Job::Load)
                            .test_id("backup-refresh"),
                    );
                if backups.is_empty() {
                    Item::Restore.unavailable(w.empty);
                    Item::Delete.unavailable(w.empty);
                }
            }
            column = column.child(row(
                self.panel.design,
                Icon::Backup,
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
                    .border_color(move || rgb(c.get().colors.line))
                    .pt_3()
                    .child(
                        text(entry.created_at.clone())
                            .tabular_nums()
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(text(entry.id.clone()).text_color(move || rgb(c.get().colors.muted)));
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
                    Icon::DataFolder,
                    w.destination,
                    w.path_hint,
                    self.button(w.preview, w.preview, c, Some(Item::Preview), move || {
                        Job::Inspect(path.get_untracked().into(), false)
                    })
                    .test_id("path-preview"),
                )
                .child(
                    Item::Destination
                        .data_input(w.destination, c, Item::Destination.bind(element_ref()))
                        .value(path)
                        .on_change({
                            let revision = self.path_revision;
                            let invalid = self.invalid_path;
                            move |value: &str| {
                                revision.replace(revision.get() + 1);
                                invalid.set(false);
                                path.set(value.to_owned());
                            }
                        })
                        .test_id("path-destination")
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
                    .border_color(move || rgb(c.get().colors.line))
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
}

impl Review {
    fn submit(&self, job: Job) {
        let session = &self.session;
        let panel = &session.panel;
        if !panel.host.accepts_dialog_input()
            || !session.reviews.active.with_untracked(|current| {
                current
                    .as_deref()
                    .is_some_and(|review| std::ptr::eq(self, review))
            })
        {
            return;
        }
        if panel.state.authorization_snapshot().ok() != Some(self.access) {
            session.reviews.dismiss();
            return;
        }
        session.reviews.active.set(None);
        session.run(job);
    }

    fn confirmation(self: &Rc<Self>, w: &'static Words) -> Dialog {
        let preview = &self.preview;
        let c = self.session.panel.design;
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
        let reviews = self.session.reviews;
        let dialog = reviews.dialog;
        let host = self.session.panel.host;
        let round = reviews.round.get();
        let cancel = move || {
            if host.accepts_dialog_input() && reviews.round.get() == round {
                reviews.dismiss();
            }
        };
        let safe = focus_ref();
        after_render(move || safe.focus());
        let mut buttons = actions().justify_end().flex_none().child(
            action(w.cancel, w.cancel, c, cancel)
                .test_id("maintenance-cancel")
                .element_ref(&safe),
        );
        if preview.action() == Action::Switch {
            let target = preview.target().to_owned();
            let review = self.clone();
            buttons = buttons.child(
                action(w.review_overwrite, w.review_overwrite, c, move || {
                    review.submit(Job::Inspect(target.clone(), true))
                })
                .test_id("path-review-overwrite"),
            );
        }
        if preview.action() != Action::Current {
            let review = self.clone();
            buttons = buttons.child(
                action(caption, label.clone(), c, move || {
                    review.submit(Job::Confirm(review.preview.clone()))
                })
                .test_id("maintenance-apply"),
            );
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
            .text_color(move || rgb(c.get().colors.ink))
            .text_size(px(14.))
            .flex_col()
            .w_full()
            .max_w(move || px(600. * c.get().scale.max(1.)))
            .h_full()
            .max_h(move || px(400. * c.get().scale.max(1.)))
            .p_5()
            .gap_4()
            .child(details)
            .child(buttons);
        host.confirmation(panel, &self.session.panel, cancel)
    }
}

fn section_items(section: Section) -> &'static [Item] {
    match section {
        Section::Backup => &[Item::Create, Item::Refresh, Item::Restore, Item::Delete],
        Section::Path => &[Item::Destination, Item::Preview, Item::Scan],
    }
}

fn unavailable_actions(section: Section, reason: &'static str) {
    for item in section_items(section) {
        item.unavailable(reason);
    }
}

fn actions() -> View {
    view().flex_row().flex_wrap().gap_2()
}

fn location(label: &'static str, path: String, design: Memo<Design>) -> View {
    view()
        .flex_col()
        .gap_1()
        .child(text(label).text_color(move || {
            let c = design.get().colors;
            rgb(c.panel_caption(c.muted))
        }))
        .child(
            text(path)
                .font_weight(FontWeight::SEMIBOLD)
                .selectable(true),
        )
}

fn announcement(message: &'static str) -> Text {
    text(message).accessibility_live_region(|| LiveRegion::Polite)
}
