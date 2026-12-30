use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use nsh_core::{
    LiveRegion,
    element::{Composition, after_render, modal, on_key_with},
    prelude::*,
};
use prompthub_core::{
    commands::prompt::prompt_duplicate_at,
    error::{AppError, ErrorCode},
    state::AuthorizationSnapshot,
};
use prompthub_native::routes::modal_keys;

use super::super::{Origin, Session};
use crate::{
    controls::{FocusMemory, FocusStop, Panel, action, dialog_button, focus_ref, track_focus},
    editor::{self, duplicate_default_title},
    return_point::Invoker,
};

struct DuplicateRequest {
    id: String,
    seed_title: String,
    auth: AuthorizationSnapshot,
    origin: Origin,
}

#[derive(Clone)]
pub(crate) enum NoticeKind {
    DuplicateCreated {
        id: String,
        title: String,
        auth: AuthorizationSnapshot,
        out_of_view: bool,
    },
    TrashFailed,
    TrashActionFailed,
}

struct NoticeEntry {
    serial: u64,
    kind: NoticeKind,
}

pub(crate) struct DuplicateState {
    dialog: Signal<Option<Rc<DuplicateRequest>>>,
    busy: Signal<bool>,
    error: Signal<Option<ErrorCode>>,
    notice: Signal<Option<Rc<NoticeEntry>>>,
    notice_serial: Cell<u64>,
    notice_timer: RefCell<Option<Spawned<()>>>,
    open_button: ElementRef,
    close_button: ElementRef,
    open_focused: Stored<bool>,
    close_focused: Stored<bool>,
    outside_focus: Stored<Option<FocusStop>>,
}

impl DuplicateState {
    pub(crate) fn new() -> Self {
        let open_button = focus_ref();
        let close_button = focus_ref();
        Self {
            dialog: signal_with(None, SignalEquals::Never),
            busy: signal(false),
            error: signal(None),
            notice: signal_with(None, SignalEquals::Never),
            notice_serial: Cell::new(0),
            notice_timer: RefCell::default(),
            open_button,
            close_button,
            open_focused: track_focus(open_button),
            close_focused: track_focus(close_button),
            outside_focus: stored(None),
        }
    }

    pub(crate) fn open(&self) -> bool {
        self.dialog.with(Option::is_some)
    }

    fn reviewing(&self, request: &Rc<DuplicateRequest>) -> bool {
        self.dialog
            .with_untracked(|current| current.as_ref().is_some_and(|r| Rc::ptr_eq(r, request)))
    }

    pub(crate) fn dismiss_dialog(&self) {
        self.dialog.set(None);
        self.busy.set(false);
        self.error.set(None);
    }

    fn cancel_timer(&self) {
        if let Some(task) = self.notice_timer.take() {
            task.cancel();
        }
    }

    fn is_current_notice(&self, serial: u64) -> bool {
        self.notice
            .with_untracked(|entry| entry.as_ref().is_some_and(|item| item.serial == serial))
    }

    fn notice_focused(&self) -> bool {
        self.open_focused.get() || self.close_focused.get()
    }

    pub(crate) fn dismiss_notice(&self) {
        self.cancel_timer();
        if self.notice.with_untracked(Option::is_some) {
            self.notice.set(None);
        }
    }

    pub(crate) fn present_notice(
        &self,
        kind: NoticeKind,
        panel: &Panel,
        session: Signal<Option<Rc<Session>>>,
    ) {
        self.cancel_timer();
        let next = self.notice_serial.get().wrapping_add(1);
        self.notice_serial.set(next);
        let timeout = match &kind {
            NoticeKind::DuplicateCreated {
                out_of_view: false, ..
            } => Duration::from_secs(5),
            _ => Duration::from_secs(8),
        };
        self.notice
            .set(Some(Rc::new(NoticeEntry { serial: next, kind })));
        panel.owner.run(|| {
            self.notice_timer
                .replace(Some(set_timeout(timeout, move || {
                    if let Some(live) = session.get_untracked()
                        && live.duplicate.is_current_notice(next)
                    {
                        live.duplicate.dismiss_notice();
                    }
                })));
        });
    }

    fn attach_focus(&self, memory: FocusMemory) {
        let outside = self.outside_focus;
        let open = self.open_button;
        let close = self.close_button;
        memory.on_focus(move || {
            if let Some(stop) = memory.0.get()
                && stop.mounted()
                && !stop.is(open)
                && !stop.is(close)
            {
                outside.replace(Some(stop));
            }
        });
    }
}

impl Session {
    pub(in crate::library) fn show_duplicate_notice(
        &self,
        id: String,
        title: String,
        auth: AuthorizationSnapshot,
        out_of_view: bool,
    ) {
        let mut shown = false;
        let delivered = self.panel.state.publish_if_current(auth, || {
            self.toast.dismiss();
            self.duplicate.present_notice(
                NoticeKind::DuplicateCreated {
                    id,
                    title,
                    auth,
                    out_of_view,
                },
                &self.panel,
                self.surface.session,
            );
            shown = true;
        });
        if (!matches!(delivered, Ok(true)) || !shown) && self.page_authorization.get() == Some(auth)
        {
            self.revoke_page();
        }
    }

    pub(in crate::library) fn present_duplicate_notice_unlocked(
        &self,
        id: String,
        title: String,
        auth: AuthorizationSnapshot,
        out_of_view: bool,
    ) {
        self.toast.dismiss();
        self.duplicate.present_notice(
            NoticeKind::DuplicateCreated {
                id,
                title,
                auth,
                out_of_view,
            },
            &self.panel,
            self.surface.session,
        );
    }

    pub(super) fn show_trash_error_notice(&self, auth: AuthorizationSnapshot) {
        self.show_error_notice(auth, NoticeKind::TrashFailed);
    }

    pub(in crate::library) fn show_trash_action_error_notice(&self, auth: AuthorizationSnapshot) {
        self.show_error_notice(auth, NoticeKind::TrashActionFailed);
    }

    fn show_error_notice(&self, auth: AuthorizationSnapshot, kind: NoticeKind) {
        let delivered = self.panel.state.publish_if_current(auth, || {
            self.toast.dismiss();
            self.duplicate
                .present_notice(kind, &self.panel, self.surface.session);
        });
        if !matches!(delivered, Ok(true)) && self.page_authorization.get() == Some(auth) {
            self.revoke_page();
        }
    }

    pub(super) fn open_duplicate_dialog(
        &self,
        id: String,
        source_title: String,
        auth: AuthorizationSnapshot,
        origin: Origin,
    ) {
        if !self.visible.get()
            || self.panel.host.covers_content()
            || !untracked(|| self.panel.host.active())
            || self.composing()
            || self.pending.get_untracked()
            || self.modal_active()
        {
            return;
        }
        if self.panel.state.authorization_snapshot().ok() != Some(auth) {
            self.revoke_page();
            return;
        }
        let seed_title = duplicate_default_title(self.panel.language.get(), &source_title);
        self.duplicate.busy.set(false);
        self.duplicate.error.set(None);
        self.duplicate.dialog.set(Some(Rc::new(DuplicateRequest {
            id,
            seed_title,
            auth,
            origin,
        })));
    }

    fn cancel_duplicate_dialog(&self) {
        if self.panel.host.covers_content() || self.duplicate.busy.get_untracked() {
            return;
        }
        let current = self.duplicate.dialog.get_untracked();
        if let Some(request) = current {
            self.duplicate.dialog.set(None);
            self.duplicate.error.set(None);
            self.restore_origin(request.origin.clone());
        }
    }

    fn submit_duplicate(
        self: &Rc<Self>,
        request: Rc<DuplicateRequest>,
        raw_title: String,
        input: ElementRef,
    ) {
        if self.panel.host.covers_content()
            || !untracked(|| self.panel.host.active())
            || self.composing()
            || self.duplicate.busy.get_untracked()
            || !self.duplicate.reviewing(&request)
        {
            return;
        }
        let trimmed = raw_title.trim().to_owned();
        if trimmed.is_empty() {
            self.duplicate.error.set(Some(ErrorCode::Validation));
            input.focus();
            return;
        }
        let auth = request.auth;
        if self.panel.state.authorization_snapshot().ok() != Some(auth) {
            self.revoke_page();
            return;
        }
        self.duplicate.busy.set(true);
        self.duplicate.error.set(None);
        let live = self.clone();
        let state = self.panel.state.clone();
        let id = request.id.clone();
        self.panel.submit(async move {
            let result = blocking(move || prompt_duplicate_at(id, Some(trimmed), auth, &state))
                .await
                .unwrap_or_else(|_| Err(AppError::internal("Duplicate worker stopped")));
            batch(|| {
                if !live.duplicate.reviewing(&request) {
                    return;
                }
                live.duplicate.busy.set(false);
                let mut created = None;
                let mut revoked = false;
                let delivered = live.panel.state.publish_if_current(auth, || match result {
                    Ok(prompt) => created = Some((prompt.id, prompt.title)),
                    Err(error)
                        if matches!(error.code, ErrorCode::Unauthorized | ErrorCode::Locked) =>
                    {
                        revoked = true;
                    }
                    Err(error) => live.duplicate.error.set(Some(error.code)),
                });
                if !matches!(delivered, Ok(true)) || revoked {
                    if live.page_authorization.get() == Some(auth) {
                        live.revoke_page();
                    }
                } else if let Some((new_id, new_title)) = created {
                    let origin = request.origin.clone();
                    live.duplicate.dismiss_dialog();
                    live.context.counts.refresh(&live.panel);
                    if !live.visible.get() || live.search.borrow().composing {
                        live.show_duplicate_notice(new_id, new_title, auth, true);
                    } else {
                        live.reload_duplicated(new_id, new_title, auth, origin);
                    }
                }
            });
        });
    }

    fn close_duplicate_notice(&self) {
        if self.panel.host.covers_content() {
            return;
        }
        let had_focus = self.duplicate.notice_focused();
        let outside = self.duplicate.outside_focus.get();
        let visible = self.visible.get();
        let search = self.search_field;
        self.duplicate.dismiss_notice();
        if had_focus && !self.modal_active() {
            after_render(move || match outside {
                Some(stop) if stop.mounted() => stop.restore(search),
                _ if visible => search.focus(),
                _ => {}
            });
        }
    }

    fn open_duplicate_from_notice(self: &Rc<Self>, id: String, auth: AuthorizationSnapshot) {
        if self.panel.host.covers_content() || self.modal_active() || self.composing() {
            return;
        }
        if self.panel.state.authorization_snapshot().ok() != Some(auth) {
            self.revoke_page();
            return;
        }
        let fallback = self.search_field;
        let origin_target = self
            .duplicate
            .outside_focus
            .get()
            .filter(|stop| stop.mounted())
            .map(Invoker::Mounted)
            .unwrap_or(Invoker::Control(fallback));
        self.duplicate.dismiss_notice();
        self.origin.replace(Some(Origin {
            target: Some(origin_target),
            row: None,
            viewport: self.viewport.get(),
        }));
        self.editor.open(id);
    }

    pub(crate) fn duplicate_dialog(self: &Rc<Self>) -> AnyElement {
        let live = self.clone();
        dynamic(move || {
            let request = live.duplicate.dialog.get()?;
            let design = live.panel.design;
            let host = live.panel.host;
            let w = editor::Words::for_tag(live.panel.language.get());
            let busy = live.duplicate.busy;
            let error = live.duplicate.error;
            let draft_title = signal(request.seed_title.clone());
            let composing = signal(false);
            let input = element_ref();
            crate::controls::remember_focus(input);

            let submit_live = live.clone();
            let submit_request = request.clone();
            let submit = Rc::new(move || {
                if !composing.get_untracked() && !busy.get_untracked() {
                    submit_live.submit_duplicate(
                        submit_request.clone(),
                        draft_title.get_untracked(),
                        input,
                    );
                }
            });
            let enter = submit.clone();
            let click = submit.clone();
            let cancel_live = live.clone();
            let escape_live = live.clone();
            let close_live = live.clone();

            effect(move || {
                if host.active() && !composing.get() {
                    let escape = escape_live.clone();
                    on_key_with("escape", modal_keys(), move |_| {
                        escape.cancel_duplicate_dialog();
                    });
                }
            });
            after_render(move || input.focus());

            let panel = crate::design::overlay(design)
                .test_id("duplicate-dialog")
                .role(AccessibilityRole::Dialog)
                .label(w.duplicate_prompt)
                .text_color(move || rgb(design.get().colors.ink))
                .text_size(px(14.))
                .flex_col()
                .w_full()
                .max_w(move || px(520. * design.get().scale.max(1.)))
                .p_5()
                .gap_3()
                .child(
                    text(w.duplicate_prompt)
                        .role(AccessibilityRole::Header)
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(text(w.duplicate_title).font_weight(FontWeight::SEMIBOLD))
                .child(
                    crate::controls::text_input(w.duplicate_title, design)
                        .test_id("duplicate-input")
                        .element_ref(&input)
                        .value(draft_title)
                        .readonly(busy)
                        .on_change(move |raw: &str| {
                            draft_title.set(raw.to_owned());
                            if error.get_untracked() == Some(ErrorCode::Validation)
                                && !raw.trim().is_empty()
                            {
                                error.set(None);
                            }
                        })
                        .on_composition_change(move |event: &Composition| {
                            composing.set(event.composing)
                        })
                        .on_blur(move || composing.set(false))
                        .on_submit(move |_: &str| enter()),
                )
                .child(dynamic(move || {
                    let message = if busy.get() {
                        w.duplicating
                    } else {
                        match error.get()? {
                            ErrorCode::Validation => w.title_required,
                            ErrorCode::Unauthorized | ErrorCode::Locked => w.revoked,
                            _ => w.duplicate_failed,
                        }
                    };
                    Some(
                        text(message)
                            .test_id("duplicate-error")
                            .role(AccessibilityRole::Status)
                            .accessibility_live_region(|| LiveRegion::Polite)
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                }))
                .child(
                    view()
                        .flex_row()
                        .flex_wrap()
                        .justify_end()
                        .gap_2()
                        .child(
                            action(w.cancel, w.cancel, design, move || {
                                cancel_live.cancel_duplicate_dialog()
                            })
                            .test_id("duplicate-cancel")
                            .disabled(busy),
                        )
                        .child(
                            dialog_button(w.duplicate_confirm, design, true, move || click())
                                .test_id("duplicate-confirm")
                                .disabled(busy),
                        ),
                );

            Some(
                modal()
                    .animation(ModalAnimation::None)
                    .close_on_escape(false)
                    .close_on_backdrop_press(false)
                    .on_cancel(move || {
                        if !composing.get_untracked() {
                            close_live.cancel_duplicate_dialog();
                        }
                    })
                    .child(live.panel.blocking(panel, move || host.active()).p_5())
                    .into_element(),
            )
        })
        .into_element()
    }

    pub(crate) fn duplicate_notice_overlay(self: &Rc<Self>) -> AnyElement {
        if let Some(memory) = use_context::<FocusMemory>() {
            self.duplicate.attach_focus(memory);
        }
        let live = self.clone();
        dynamic(move || {
            let entry = live.duplicate.notice.get()?;
            let words = live.context_menu_words();
            let design = live.panel.design;
            let (test_id, message, open_target) = match &entry.kind {
                NoticeKind::DuplicateCreated {
                    id,
                    title,
                    auth,
                    out_of_view: true,
                } => (
                    "duplicate-notice-toast",
                    words.out_of_view_message(title),
                    Some((id.clone(), *auth)),
                ),
                NoticeKind::DuplicateCreated {
                    title,
                    out_of_view: false,
                    ..
                } => ("duplicate-notice-toast", words.created_message(title), None),
                NoticeKind::TrashFailed => (
                    "prompt-action-error-toast",
                    words.trash_failed.to_owned(),
                    None,
                ),
                NoticeKind::TrashActionFailed => (
                    "prompt-action-error-toast",
                    live.trash_words().failed.to_owned(),
                    None,
                ),
            };
            let message = SharedString::from(message);
            let close_live = live.clone();
            let open_ref = live.duplicate.open_button;
            let close_ref = live.duplicate.close_button;
            let open_button = open_target.map(|(id, auth)| {
                let open_live = live.clone();
                action(
                    words.open_duplicate,
                    words.open_duplicate,
                    design,
                    move || open_live.open_duplicate_from_notice(id.clone(), auth),
                )
                .test_id("duplicate-notice-open")
                .element_ref(&open_ref)
            });
            Some(
                crate::design::overlay(design)
                    .key(format!("notice-toast-{}", entry.serial))
                    .test_id(test_id)
                    .role(AccessibilityRole::Status)
                    .accessibility_live_region(|| LiveRegion::Polite)
                    .label(message.clone())
                    .absolute()
                    .bottom(px(16.))
                    .right(px(16.))
                    .max_w(px(520.))
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .p_3()
                    .text_color(move || rgb(design.get().colors.ink))
                    .text_sm()
                    .child(
                        text(message)
                            .test_id(if test_id == "duplicate-notice-toast" {
                                "duplicate-notice-message"
                            } else {
                                "prompt-action-error-message"
                            })
                            .flex_1()
                            .min_w(px(0.))
                            .truncate(),
                    )
                    .child(open_button)
                    .child(
                        action(words.close_notice, words.close_notice, design, move || {
                            close_live.close_duplicate_notice()
                        })
                        .test_id("duplicate-notice-close")
                        .element_ref(&close_ref),
                    )
                    .into_element(),
            )
        })
        .into_element()
    }
}
