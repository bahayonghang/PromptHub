#[cfg(test)]
mod tests;

use std::rc::Rc;

use nsh_core::{
    LiveRegion,
    element::{Composition, after_render},
    prelude::*,
};
use prompthub_core::{
    commands::security::*,
    error::ErrorCode,
    state::{AppState, AuthorizationSnapshot},
};

use crate::{
    controls::{Panel, action, field, focus_ref},
    design::Design,
    preferences::{index::Item, row as setting_row},
    workbench::rail::Icon,
};

crate::catalog!(
    Words,
    "privacy",
    public,
    public_warning,
    lock_changes,
    unlock_hint,
    metadata,
    setup,
    unlock,
    lock,
    change,
    unset,
    locked,
    unlocked,
    current,
    new_password,
    confirm,
    length,
    mismatch,
    required,
    incorrect,
    conflict,
    failed,
    working,
    changed,
    retry,
);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Setup,
    Unlock,
    Change,
}

// No Debug, serialization, raw error strings or password-bearing saved settings.
enum Command {
    Setup(String),
    Unlock(String),
    Change(String, String),
    Lock,
}

impl Command {
    fn run(self, state: &AppState) -> Result<(), ErrorCode> {
        match self {
            Self::Setup(password) => security_set_master_password(password, state),
            Self::Unlock(password) => security_unlock(password, state),
            Self::Change(current, new) => security_change_master_password(current, new, state),
            Self::Lock => security_lock(state),
        }
        .map_err(|error| error.code)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Waiting,
    Failed,
    Ready(Mode, AuthorizationSnapshot),
}

struct Security {
    panel: Panel,
    composing: Signal<bool>,
    page: Signal<Page>,
    retry: Signal<()>,
    feedback: Signal<Option<Result<(), ErrorCode>>>,
}

pub fn section(
    panel: Panel,
    authorization: Signal<Option<AuthorizationSnapshot>>,
    composing: Signal<bool>,
) -> AnyElement {
    let session = Rc::new(Security {
        panel,
        composing,
        page: signal(Page::Waiting),
        retry: signal_with((), SignalEquals::Never),
        feedback: signal(None),
    });
    let load = session.clone();
    effect(move || {
        load.retry.get();
        let Some(access) = authorization.get() else {
            return load.page.set(Page::Failed);
        };
        let page = load.page;
        page.set(Page::Waiting);
        if load.panel.saving.get() || load.panel.maintenance_busy.get() {
            return;
        }
        let state = load.panel.state.clone();
        // The effect owns the read, not any admitted password change. A new
        // generation or a route change disposes its delivery and input owners.
        spawn(async move {
            let worker = state.clone();
            let Ok(Ok(status)) = blocking(move || security_status(&worker)).await else {
                return page.set(Page::Failed);
            };
            let mode = if !status.has_master_password {
                Mode::Setup
            } else if status.is_locked {
                Mode::Unlock
            } else {
                Mode::Change
            };
            batch(|| {
                if state
                    .publish_if_current(access, || page.set(Page::Ready(mode, access)))
                    .is_err()
                {
                    page.set(Page::Failed);
                }
            });
        });
    });
    dynamic(move || {
        let w = Words::for_tag(session.panel.language.get());
        let c = session.panel.design;
        let mut body = view().flex_col().gap_3().p_1().max_w(px(528.)).flex_none();
        if !session.panel.host.active() {
            return body;
        }
        match session.page.get() {
            Page::Waiting => body.child(notice(w.working)),
            Page::Failed => {
                for item in [
                    Item::Setup,
                    Item::Change,
                    Item::Unlock,
                    Item::Lock,
                    Item::Current,
                    Item::Password,
                    Item::Confirm,
                ] {
                    item.unavailable(w.failed);
                }
                let retry = session.retry;
                body.child(notice(w.failed)).child(
                    action(w.retry, w.retry, c, move || retry.set(())).test_id("security-retry"),
                )
            }
            Page::Ready(mode, access) => {
                let status = match mode {
                    Mode::Setup => w.unset,
                    Mode::Unlock => w.locked,
                    Mode::Change => w.unlocked,
                };
                let mut row = view().flex_row().items_center().flex_wrap().gap_3();
                let lock = focus_ref();
                if mode == Mode::Change {
                    Item::Lock.bind(lock);
                    let session = session.clone();
                    row = row.child(
                        action(w.lock, w.lock, c, move || {
                            session.run(access, Command::Lock)
                        })
                        .test_id("security-lock")
                        .element_ref(&lock),
                    );
                }
                body = body.child(
                    setting_row(
                        session.panel.design,
                        Icon::Destination(prompthub_native::routes::Location::Security),
                        status,
                        w.metadata,
                        row,
                    )
                    .test_id("security-status")
                    .accessibility_live_region(|| LiveRegion::Polite),
                );
                let feedback = session.feedback.get();
                if mode == Mode::Change && !matches!(feedback, Some(Err(_))) && !Item::locating() {
                    after_render(move || lock.focus());
                }
                body.child(session.form(mode, access, w, c, feedback))
            }
        }
    })
    .into_element()
}

fn notice(message: &'static str) -> Text {
    text(message)
        .test_id("security-feedback")
        .accessibility_live_region(|| LiveRegion::Polite)
}

impl Security {
    fn run(&self, access: AuthorizationSnapshot, command: Command) {
        let saving = self.panel.saving;
        if saving.get_untracked() || self.panel.maintenance_busy.get_untracked() {
            return;
        }
        let state = self.panel.state.clone();
        let feedback = self.feedback;
        let changing = matches!(command, Command::Change(..));
        // Remove all input nodes, including native undo/IME state, before the
        // worker starts. Closing the section does not cancel an admitted change.
        batch(|| {
            saving.set(true);
            feedback.set(None);
        });
        self.panel.owner.run(|| {
            spawn(async move {
                let result = blocking(move || {
                    if state.authorization_snapshot().ok() != Some(access) {
                        return Err(ErrorCode::Conflict);
                    }
                    command.run(&state)
                })
                .await
                .unwrap_or(Err(ErrorCode::Internal));
                batch(|| {
                    if result.is_err() || changing {
                        feedback.try_set(Some(result));
                    }
                    saving.set(false);
                });
            });
        });
    }

    fn form(
        self: &Rc<Self>,
        mode: Mode,
        access: AuthorizationSnapshot,
        w: &'static Words,
        c: Memo<Design>,
        feedback: Option<Result<(), ErrorCode>>,
    ) -> View {
        let composing = self.composing;
        cleanup(move || {
            composing.try_set(false);
        });
        let current = signal(String::new());
        let password = signal(String::new());
        let confirmation = signal(String::new());
        let targets = [element_ref(), element_ref(), element_ref()];
        // Reuse one live region so a new validation error replaces the last
        // service response without moving the password fields on retry.
        let message = signal(feedback.map(|result| match result {
            Err(ErrorCode::Unauthorized) => w.incorrect,
            Err(ErrorCode::Conflict) => w.conflict,
            Err(ErrorCode::Validation) => w.length,
            Err(_) => w.failed,
            Ok(()) => w.changed,
        }));
        let (submit_item, caption, id, first, last) = match mode {
            Mode::Setup => {
                Item::Current.unavailable(w.unset);
                Item::Unlock.unavailable(w.unset);
                (Item::Setup, w.setup, "security-setup", 1, 2)
            }
            Mode::Unlock => {
                Item::Setup.unavailable(w.locked);
                Item::Password.unavailable(w.locked);
                Item::Confirm.unavailable(w.locked);
                (Item::Unlock, w.unlock, "security-unlock", 0, 0)
            }
            Mode::Change => (Item::Change, w.change, "security-change", 0, 2),
        };
        if (mode != Mode::Change || matches!(feedback, Some(Err(_)))) && !Item::locating() {
            after_render(move || targets[first].focus());
        }
        let session = self.clone();
        let submit = move || {
            if composing.get_untracked() {
                return;
            }
            let invalid = |index: usize, reason| {
                message.set(Some(reason));
                targets[index].focus();
            };
            if first == 0 && current.with_untracked(String::is_empty) {
                return invalid(0, w.required);
            }
            if mode != Mode::Unlock {
                if !password.with_untracked(|p| (8..=128).contains(&p.chars().count())) {
                    return invalid(1, w.length);
                }
                if !confirmation.with_untracked(|confirm| password.with_untracked(|p| p == confirm))
                {
                    return invalid(2, w.mismatch);
                }
            }
            let command = match mode {
                Mode::Setup => Command::Setup(password.get_untracked()),
                Mode::Unlock => Command::Unlock(current.get_untracked()),
                Mode::Change => Command::Change(current.get_untracked(), password.get_untracked()),
            };
            session.run(access, command);
        };
        let mut form = view().flex_col().gap_3();
        for (index, (label, value, field_id)) in [
            (w.current, current, "security-current"),
            (w.new_password, password, "security-new"),
            (w.confirm, confirmation, "security-confirm"),
        ]
        .into_iter()
        .enumerate()
        .take(last + 1)
        .skip(first)
        {
            let submit = submit.clone();
            let mut group = view().flex_col().gap_1().child(text(label));
            if index == 1 {
                group = group.child(text(w.length).text_color(move || rgb(c.get().colors.muted)));
            }
            form = form.child(
                group.child(
                    field(label, value, c)
                        .masked(true)
                        .test_id(field_id)
                        .element_ref(
                            &[Item::Current, Item::Password, Item::Confirm][index]
                                .bind(targets[index]),
                        )
                        .on_composition_change(move |event: &Composition| {
                            composing.set(event.composing)
                        })
                        .on_blur(move || composing.set(false))
                        .on_submit(move |_: &str| {
                            if !composing.get_untracked() {
                                if index == last {
                                    submit();
                                } else {
                                    targets[index + 1].focus();
                                }
                            }
                        }),
                ),
            );
        }
        form.child(dynamic(move || message.get().map(notice)))
            .child(
                view().flex_row().child(
                    action(caption, caption, c, submit)
                        .element_ref(&submit_item.target())
                        .test_id(id)
                        .disabled(composing),
                ),
            )
    }
}
