use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use nsh_core::{LiveRegion, element::after_render, prelude::*};
use prompthub_core::{
    commands::prompt::prompt_restore_at,
    error::{AppError, ErrorCode},
};

use super::Session;
use crate::{
    controls::{FocusMemory, FocusStop, Panel, action, focus_ref, track_focus},
    editor::TrashReceipt,
};

crate::catalog!(
    ToastWords,
    "toast",
    moved => valid_title,
    undo,
    close,
    restoring,
    restore_failed,
);

fn valid_title(template: &str) -> bool {
    template.matches("{title}").count() == 1 && template.matches(['{', '}']).count() == 2
}

impl ToastWords {
    fn moved_message(&self, title: &str) -> String {
        self.moved.replace("{title}", title)
    }
}

struct Entry {
    serial: u64,
    receipt: TrashReceipt,
}

pub(crate) struct UndoToast {
    entry: Signal<Option<Rc<Entry>>>,
    busy: Signal<bool>,
    failed: Signal<bool>,
    serial: Cell<u64>,
    timer: RefCell<Option<Spawned<()>>>,
    undo_button: ElementRef,
    close_button: ElementRef,
    undo_focused: Stored<bool>,
    close_focused: Stored<bool>,
    outside_focus: Stored<Option<FocusStop>>,
    outside_serial: Stored<u64>,
}

impl UndoToast {
    pub(crate) fn new() -> Self {
        let undo_button = focus_ref();
        let close_button = focus_ref();
        Self {
            entry: signal_with(None, SignalEquals::Never),
            busy: signal(false),
            failed: signal(false),
            serial: Cell::new(0),
            timer: RefCell::default(),
            undo_button,
            close_button,
            undo_focused: track_focus(undo_button),
            close_focused: track_focus(close_button),
            outside_focus: stored(None),
            outside_serial: stored(0),
        }
    }

    fn cancel_timer(&self) {
        if let Some(task) = self.timer.take() {
            task.cancel();
        }
    }

    fn is_current(&self, serial: u64) -> bool {
        self.entry
            .with_untracked(|entry| entry.as_ref().is_some_and(|item| item.serial == serial))
    }

    fn focused(&self) -> bool {
        self.undo_focused.get() || self.close_focused.get()
    }

    pub(crate) fn dismiss(&self) {
        self.cancel_timer();
        self.busy.set(false);
        self.failed.set(false);
        if self.entry.with_untracked(Option::is_some) {
            self.entry.set(None);
        }
    }

    fn schedule_timer(&self, serial: u64, panel: &Panel, session: Signal<Option<Rc<Session>>>) {
        self.cancel_timer();
        panel.owner.run(|| {
            self.timer
                .replace(Some(set_timeout(Duration::from_secs(8), move || {
                    if let Some(live) = session.get_untracked()
                        && live.toast.is_current(serial)
                        && !live.toast.busy.get_untracked()
                    {
                        live.toast.dismiss();
                    }
                })));
        });
    }

    fn attach_focus(&self, memory: FocusMemory) {
        let outside = self.outside_focus;
        let outside_serial = self.outside_serial;
        let undo = self.undo_button;
        let close = self.close_button;
        memory.on_focus(move || {
            if let Some(stop) = memory.0.get()
                && stop.mounted()
                && !stop.is(undo)
                && !stop.is(close)
            {
                outside.replace(Some(stop));
                outside_serial.replace(outside_serial.get().wrapping_add(1));
            }
        });
    }
}

impl Session {
    pub(super) fn show_trash_toast(&self, receipt: TrashReceipt) {
        let auth = receipt.authorization;
        let mut shown = false;
        let delivered = self.panel.state.publish_if_current(auth, || {
            self.duplicate.dismiss_notice();
            self.toast.cancel_timer();
            let next = self.toast.serial.get().wrapping_add(1);
            self.toast.serial.set(next);
            self.toast.busy.set(false);
            self.toast.failed.set(false);
            self.toast.entry.set(Some(Rc::new(Entry {
                serial: next,
                receipt,
            })));
            self.toast
                .schedule_timer(next, &self.panel, self.surface.session);
            shown = true;
        });
        if (!matches!(delivered, Ok(true)) || !shown) && self.page_authorization.get() == Some(auth)
        {
            self.revoke_page();
        }
    }

    fn close_trash_toast(&self) {
        if self.panel.host.covers_content() || self.toast.busy.get_untracked() {
            return;
        }
        let had_focus = self.toast.focused();
        let outside = self.toast.outside_focus.get();
        let visible = self.visible.get();
        let search = self.search_field;
        self.toast.dismiss();
        if had_focus && !self.modal_active() {
            after_render(move || match outside {
                Some(stop) if stop.mounted() => stop.restore(search),
                _ if visible => search.focus(),
                _ => {}
            });
        }
    }

    fn undo_trash_toast(self: &Rc<Self>, entry: Rc<Entry>) {
        if self.panel.host.covers_content()
            || !self.toast.is_current(entry.serial)
            || self.toast.busy.get_untracked()
        {
            return;
        }
        let auth = entry.receipt.authorization;
        if self.panel.state.authorization_snapshot().ok() != Some(auth) {
            self.toast.dismiss();
            if self.page_authorization.get() == Some(auth) {
                self.revoke_page();
            }
            return;
        }
        // Capture focus before disabling the buttons blurs the active control.
        let started_focused = self.toast.focused();
        let outside_serial = self.toast.outside_serial.get();
        self.toast.cancel_timer();
        self.toast.busy.set(true);
        self.toast.failed.set(false);
        let live = self.clone();
        let state = self.panel.state.clone();
        let id = entry.receipt.id.clone();
        let outside = self.toast.outside_focus.get();
        self.panel.submit(async move {
            let restore_id = id.clone();
            let result = blocking(move || prompt_restore_at(restore_id, auth, &state))
                .await
                .unwrap_or_else(|_| Err(AppError::internal("Trash undo worker stopped")));
            batch(|| {
                if !live.toast.is_current(entry.serial) {
                    return;
                }
                let mut restored = false;
                let mut revoked = false;
                let had_focus = live.toast.focused()
                    || (started_focused && live.toast.outside_serial.get() == outside_serial);
                let admitted = live.panel.state.publish_if_current(auth, || match result {
                    Ok(()) => {
                        live.toast.dismiss();
                        restored = true;
                    }
                    Err(error)
                        if matches!(error.code, ErrorCode::Unauthorized | ErrorCode::Locked) =>
                    {
                        revoked = true;
                    }
                    Err(_) => {
                        live.toast.busy.set(false);
                        live.toast.failed.set(true);
                    }
                });
                if !matches!(admitted, Ok(true)) || revoked {
                    if live.page_authorization.get() == Some(auth) {
                        live.revoke_page();
                    } else {
                        live.toast.dismiss();
                    }
                } else if restored {
                    live.context.counts.refresh(&live.panel);
                    if live.visible.get() {
                        live.reload_restored(id, had_focus && !live.modal_active());
                    } else if had_focus && !live.modal_active() {
                        let fallback = live.search_field;
                        if let Some(stop) = outside
                            && stop.mounted()
                        {
                            after_render(move || stop.restore(fallback));
                        }
                    }
                }
            });
        });
    }

    pub(crate) fn toast_overlay(self: &Rc<Self>) -> AnyElement {
        if let Some(memory) = use_context::<FocusMemory>() {
            self.toast.attach_focus(memory);
        }
        let live = self.clone();
        dynamic(move || {
            let entry = live.toast.entry.get()?;
            let words = ToastWords::for_tag(live.panel.language.get());
            let design = live.panel.design;
            let busy = live.toast.busy;
            let failed = live.toast.failed;
            let title = entry.receipt.title.clone();
            let message = computed(move || {
                SharedString::from(if busy.get() {
                    words.restoring.to_owned()
                } else if failed.get() {
                    words.restore_failed.to_owned()
                } else {
                    words.moved_message(&title)
                })
            });
            let undo_live = live.clone();
            let undo_entry = entry.clone();
            let close_live = live.clone();
            let undo_ref = live.toast.undo_button;
            let close_ref = live.toast.close_button;
            Some(
                crate::design::overlay(design)
                    .key(format!("undo-toast-{}", entry.serial))
                    .test_id("undo-toast")
                    .role(AccessibilityRole::Status)
                    .accessibility_live_region(|| LiveRegion::Polite)
                    .label(move || message.get())
                    .absolute()
                    .bottom(px(16.))
                    .right(px(16.))
                    .max_w(px(480.))
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .p_3()
                    .text_color(move || rgb(design.get().colors.ink))
                    .text_sm()
                    .child(
                        text(move || message.get())
                            .test_id("undo-toast-message")
                            .flex_1()
                            .min_w(px(0.))
                            .truncate(),
                    )
                    .child(
                        action(words.undo, words.undo, design, move || {
                            undo_live.undo_trash_toast(undo_entry.clone())
                        })
                        .test_id("undo-toast-action")
                        .element_ref(&undo_ref)
                        .disabled(busy),
                    )
                    .child(
                        action(words.close, words.close, design, move || {
                            close_live.close_trash_toast()
                        })
                        .test_id("undo-toast-close")
                        .element_ref(&close_ref)
                        .disabled(busy),
                    )
                    .into_element(),
            )
        })
        .into_element()
    }
}
