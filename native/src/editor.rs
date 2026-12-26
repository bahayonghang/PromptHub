mod form;
mod mode;
mod session;
mod words;

use std::{cell::RefCell, rc::Rc};

use nsh_core::{
    Checked, LiveRegion,
    element::{after_render, key_label, modal, on_key_with},
    prelude::*,
};
use prompthub_core::{error::AppError, state::AuthorizationSnapshot};

use crate::{
    controls::{Panel, action, focus_ref},
    copy::CopyFlow,
    design::{Design, Palette},
    privacy,
    window::Exit,
};
use prompthub_native::routes::modal_keys;
use session::{Action, Effect, Intent, Layer, Screen, Session, Status, shortcuts};

crate::catalog!(
    Words,
    "editor",
    new,
    edit,
    title,
    description,
    system,
    body,
    private,
    save,
    close,
    duplicate,
    delete,
    cancel,
    retry,
    changes,
    keep,
    discard,
    delete_prompt,
    delete_note,
    loading,
    failed,
    revoked,
    title_required,
    body_required,
    saving,
    saved,
    unsaved,
    save_failed,
    duplicating,
    duplicate_failed,
    deleting,
    delete_failed,
);

pub struct Editor {
    pub copy: Rc<CopyFlow>,
    copy_origin: ElementRef,
    mode: mode::Preference,
    pub authorization: Signal<Option<AuthorizationSnapshot>>,
    panel: Panel,
    session: RefCell<Session>,
    finish: Rc<dyn Fn(bool)>,
}

impl Editor {
    pub fn new(panel: Panel, finish: Rc<dyn Fn(bool)>) -> Rc<Self> {
        let editor = Rc::new(Self {
            mode: mode::Preference::new(),
            copy: CopyFlow::new(panel.clone()),
            copy_origin: focus_ref(),
            authorization: signal(panel.state.authorization_snapshot().ok()),
            panel,
            session: RefCell::new(Session::new()),
            finish,
        });
        editor.load_mode();
        editor
    }

    pub fn open(self: &Rc<Self>, id: String) {
        self.act(Action::Go(Intent::Open(id)));
    }

    pub fn create(self: &Rc<Self>, folder: Option<String>) {
        self.act(Action::Go(Intent::New(folder)));
    }

    pub fn active(&self) -> bool {
        self.session.borrow().screen.get() != Screen::Closed
    }

    pub(crate) fn request_close(self: &Rc<Self>) {
        self.act(Action::Go(Intent::Close));
    }

    pub(crate) fn deciding_close(&self) -> bool {
        let session = self.session.borrow();
        session.layer.get() == Layer::Changes || session.status.get() == Status::Saving
    }

    pub fn request_quit(self: &Rc<Self>) {
        self.act(Action::Go(Intent::Quit));
    }

    pub(crate) fn request_restart(self: &Rc<Self>, access: AuthorizationSnapshot, exit_epoch: u64) {
        self.act(Action::Go(Intent::Restart(access, exit_epoch)));
    }

    pub fn revoke(self: &Rc<Self>) {
        batch(|| {
            self.authorization
                .set(self.panel.state.authorization_snapshot().ok());
            self.session.borrow_mut().revoke(&self.panel.state);
        });
    }

    pub fn new_label(&self) -> &'static str {
        self.words().new
    }

    pub fn edit_label(&self) -> &'static str {
        self.words().edit
    }

    fn words(&self) -> &'static Words {
        Words::for_tag(self.panel.language.get())
    }

    fn act(self: &Rc<Self>, action: Action) {
        // A key command can arrive before the window's authorization watcher.
        // Never carry preview overrides into the next privacy generation.
        if self.authorization.get_untracked() != self.panel.state.authorization_snapshot().ok() {
            self.revoke();
        }
        if self.copy.active() {
            if matches!(action, Action::Go(Intent::Quit | Intent::Restart(..))) {
                self.copy.revoke();
            } else {
                return;
            }
        }
        let effect = batch(|| {
            let result = self.session.borrow_mut().act(action, &self.panel.state);
            // Lock may have been executed synchronously, including via Discard.
            // Drop the mounted history of a public prompt in this same batch.
            if self.authorization.get_untracked() != self.panel.state.authorization_snapshot().ok()
            {
                self.revoke();
            }
            result
        });
        self.apply(effect);
    }

    fn apply(self: &Rc<Self>, effect: Effect) {
        match effect {
            Effect::None => {}
            Effect::Finish(changed) => (self.finish)(changed),
            Effect::Quit => self.panel.host.approved(Exit::Quit),
            Effect::Restart(epoch) => self.panel.host.approved(Exit::Restart(epoch)),
            Effect::Copy(source, access) => {
                let editor = Rc::downgrade(self);
                let values = self.session.borrow().values.get_untracked();
                self.copy.begin(
                    source,
                    values,
                    self.copy_origin,
                    Some(access),
                    Some(Rc::new(move || {
                        if let Some(editor) = editor.upgrade() {
                            editor.act(Action::Go(Intent::Lock));
                        }
                    })),
                );
            }
            Effect::Run(job) => {
                let editor = self.clone();
                let state = self.panel.state.clone();
                let ticket = job.ticket;
                // Dialog dismissal must never cancel an admitted write. The
                // window owns delivery; the blocking task owns core admission.
                let worker = blocking(move || job.run(&state));
                self.panel.submit(async move {
                    let result = worker.await.unwrap_or_else(|_| {
                        Err(AppError::internal("Prompt editor worker stopped"))
                    });
                    let effect = batch(|| {
                        editor
                            .session
                            .borrow_mut()
                            .complete(ticket, result, &editor.panel.state)
                    });
                    editor.apply(effect);
                });
            }
        }
    }

    pub fn overlay(self: &Rc<Self>, palette: Signal<bool>) -> AnyElement {
        let editor = self.clone();
        let screen = self.session.borrow().screen;
        let layer = self.session.borrow().layer;
        let status = self.session.borrow().status;
        dynamic(move || {
            let current = screen.get();
            if current == Screen::Closed {
                return None;
            }
            let words = editor.words();
            let design = editor.panel.design.get();
            let composing = signal(false);
            let panel = match current {
                Screen::Form(_) if !editor.mode.ready.get() => {
                    editor.notice(words, design.colors, Screen::Loading)
                }
                Screen::Form(serial) => editor
                    .form(words, design, composing, serial)
                    .key(format!("form-{serial}")),
                _ => editor.notice(words, design.colors, current),
            };
            let confirm = editor.clone();
            let bindings = editor.clone();
            // NSH window bindings, unlike raw capture rules, also reach
            // focused inputs. The effect's owner drops old bindings on rerun.
            effect(move || {
                if !bindings.panel.host.active() || bindings.copy.active() {
                    return;
                }
                if palette.get() {
                    if layer.get() != Layer::None {
                        palette.set(false);
                    }
                    return;
                }
                if !composing.get() && layer.get() == Layer::None && !status.get().writing() {
                    on_key_with("mod+k", modal_keys(), move |_| palette.set(true));
                }
                for (key, action) in shortcuts(composing.get(), layer.get()) {
                    bindings.bind(key, action);
                }
            });
            Some(view().child(editor.dialog(panel)).child(dynamic(move || {
                let layer = layer.get();
                (layer != Layer::None).then(|| confirm.confirmation(words, design.colors, layer))
            })))
        })
        .into_element()
    }

    fn bind(self: &Rc<Self>, key: &str, action: Action) {
        let editor = self.clone();
        on_key_with(key, modal_keys(), move |_| editor.act(action.clone()));
    }

    fn button(self: &Rc<Self>, caption: &'static str, c: Palette, intent: Action) -> View {
        let editor = self.clone();
        action(caption, caption, c, move || editor.act(intent.clone()))
    }

    fn dialog(self: &Rc<Self>, panel: View) -> Dialog {
        let editor = self.clone();
        modal()
            .animation(ModalAnimation::None)
            .close_on_escape(false)
            .close_on_backdrop_press(false)
            .on_cancel(move || editor.act(Action::Escape))
            .child(
                view()
                    .size_full()
                    .items_center()
                    .justify_center()
                    .p_5()
                    .child(panel),
            )
    }

    fn notice(self: &Rc<Self>, w: &'static Words, c: Palette, screen: Screen) -> View {
        let message = match screen {
            Screen::Loading => w.loading,
            Screen::Failed => w.failed,
            Screen::Revoked => w.revoked,
            Screen::Closed | Screen::Form(_) => unreachable!(),
        };
        let mut buttons = actions();
        if screen == Screen::Failed {
            buttons = buttons.child(self.button(w.retry, c, Action::Retry));
        }
        if screen == Screen::Loading && self.authorization.get().is_some_and(|a| a.is_unlocked()) {
            let words = privacy::Words::for_tag(self.panel.language.get());
            buttons = buttons.child(
                self.button(words.lock, c, Action::Go(Intent::Lock))
                    .test_id("editor-lock"),
            );
        }
        let close = focus_ref();
        after_render(move || close.focus());
        sheet(c)
            .test_id("editor-notice")
            .max_w(px(480.))
            .label(message)
            .child(announce(message))
            .child(
                buttons.child(
                    self.button(w.close, c, Action::Go(Intent::Close))
                        .element_ref(&close)
                        .test_id("editor-notice-close"),
                ),
            )
    }

    fn confirmation(self: &Rc<Self>, w: &'static Words, c: Palette, layer: Layer) -> Dialog {
        let changes = layer == Layer::Changes;
        let history = form::history::HistoryWords::for_tag(self.panel.language.get());
        let heading = if matches!(layer, Layer::Restore(..)) {
            history.confirm
        } else if !changes {
            w.delete_prompt
        } else if self.session.borrow().locking() {
            privacy::Words::for_tag(self.panel.language.get()).lock_changes
        } else {
            w.changes
        };
        let safe = focus_ref();
        after_render(move || safe.focus());
        let mut buttons = actions().child(
            self.button(if changes { w.keep } else { w.cancel }, c, Action::Escape)
                .element_ref(&safe)
                .test_id("editor-cancel"),
        );
        let mut panel = sheet(c)
            .label(heading)
            .test_id("editor-confirm")
            .max_w(px(560.))
            .child(heading_text(heading));
        if changes {
            buttons = buttons
                .child(
                    self.button(w.discard, c, Action::Discard)
                        .test_id("editor-discard"),
                )
                .child(
                    self.button(w.save, c, Action::Save)
                        .bg(rgb(c.rail))
                        .test_id("editor-confirm-save"),
                );
        } else if let Layer::Restore(version, private, _) = layer {
            let privacy = privacy::Words::for_tag(self.panel.language.get());
            let visibility = if private { w.private } else { privacy.public };
            panel = panel
                .child(text(format!("v{version} · {visibility}")))
                .child(text(history.notice));
            if self.session.borrow().private.get_untracked() && !private {
                panel = panel.child(text(privacy.public_warning));
            }
            buttons = buttons.child(
                self.button(history.restore, c, Action::ConfirmRestore)
                    .test_id("history-confirm"),
            );
        } else {
            panel = panel.child(text(w.delete_note));
            buttons = buttons.child(
                self.button(w.delete, c, Action::ConfirmDelete)
                    .test_id("editor-confirm-delete"),
            );
        }
        self.dialog(panel.child(buttons))
    }

    fn form(
        self: &Rc<Self>,
        w: &'static Words,
        design: Design,
        composing: Signal<bool>,
        serial: u64,
    ) -> View {
        let c = design.colors;
        let words = privacy::Words::for_tag(self.panel.language.get());
        let authorization = self.authorization;
        let unlocked = move || authorization.get().is_some_and(|a| a.is_unlocked());
        let session = self.session.borrow();
        let status = session.status;
        let existing = session.existing;
        let private = session.private;
        let title = session.title;
        let draft = session.draft;
        let chat = session.chat;
        let close = focus_ref();
        let duplicate = focus_ref();
        let labels = words::Labels::for_tag(self.panel.language.get());
        let form = form::Form::new(&session, design, composing, serial, w, labels);
        drop(session);
        let frozen = move || status.get().frozen();
        let writing = move || status.get().writing();
        let name = move || if existing.get() { w.edit } else { w.new };
        let editor = self.clone();
        let lock = self.clone();
        let header = view()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(dynamic(move || heading_text(name())))
            .child(view().flex_1())
            .child(
                action(
                    move || {
                        SharedString::from(if private.get() {
                            w.private
                        } else {
                            words.public
                        })
                    },
                    w.private,
                    c,
                    move || editor.act(Action::TogglePrivate),
                )
                .test_id("editor-private")
                .role(AccessibilityRole::Switch)
                .accessibility_state(move || AccessibilityState {
                    checked: Some(if private.get() {
                        Checked::True
                    } else {
                        Checked::False
                    }),
                    disabled: !unlocked() || writing(),
                    ..Default::default()
                })
                .disabled(move || !unlocked() || writing())
                .disabled_style(|s| s.bg(rgb(c.rail))),
            )
            .child(dynamic(move || {
                unlocked().then(|| {
                    lock.button(words.lock, c, Action::Go(Intent::Lock))
                        .test_id("editor-lock")
                        .disabled(frozen)
                })
            }));
        let fields = view()
            .flex_col()
            .p_1()
            .gap(px(if design.compact { 8. } else { 12. }))
            .child(dynamic(move || {
                let note = if !unlocked() {
                    words.unlock_hint
                } else if private.get() {
                    words.metadata
                } else {
                    return None;
                };
                Some(text(note).text_color(rgb(c.muted)))
            }))
            .child(form.fields(self.clone()));
        let editor = self.clone();
        let message = dynamic(move || {
            let status = status.get();
            let message = match status {
                Status::RequiredTitle if title.with(|s| s.trim().is_empty()) => w.title_required,
                Status::RequiredBody if !draft.valid_body() => {
                    if chat.get() {
                        labels.chat_required
                    } else {
                        w.body_required
                    }
                }
                Status::RequiredVariable if !draft.valid_variables() => labels.variable_error,
                Status::ModeConflict => labels.mode_conflict,
                Status::TagConflict => labels.tag_conflict,
                Status::Saving | Status::Snapshotting | Status::Restoring => w.saving,
                Status::SaveFailed => w.save_failed,
                Status::LockFailed => words.failed,
                Status::Duplicating => w.duplicating,
                Status::DuplicateFailed => w.duplicate_failed,
                Status::Deleting => w.deleting,
                Status::DeleteFailed => w.delete_failed,
                _ if editor.session.borrow().publishing() => words.public_warning,
                _ if editor.session.borrow().dirty() => w.unsaved,
                Status::Saved => w.saved,
                _ => return None,
            };
            Some(announce(message))
        });
        let editor = self.clone();
        let copy = self.clone();
        let start = self.clone();
        let feedback = self.clone();
        let footer = actions()
            .child(dynamic(move || {
                existing.get().then(|| {
                    actions()
                        .child(
                            editor
                                .button(w.duplicate, c, Action::Go(Intent::Duplicate))
                                .test_id("editor-duplicate")
                                .disabled(writing)
                                .element_ref(&duplicate),
                        )
                        .child(
                            editor
                                .button(w.delete, c, Action::Go(Intent::Delete))
                                .test_id("editor-delete")
                                .disabled(writing),
                        )
                })
            }))
            .child(view().flex_1())
            .child(
                action(
                    move || {
                        let _ = existing.get();
                        SharedString::from(
                            copy.copy
                                .editor_caption(copy.session.borrow().id().unwrap_or_default()),
                        )
                    },
                    crate::copy::copy_label(self.panel.language.get()),
                    c,
                    move || start.act(Action::Copy),
                )
                .test_id("editor-copy")
                .hint(key_label("mod+enter"))
                .element_ref(&self.copy_origin)
                .disabled(writing),
            )
            .child(
                self.button(w.close, c, Action::Go(Intent::Close))
                    .element_ref(&close)
                    .test_id("editor-close")
                    .disabled(frozen),
            )
            .child(
                self.button(w.save, c, Action::Save)
                    .hint(key_label("mod+s"))
                    .test_id("editor-save")
                    .disabled(writing)
                    .bg(rgb(c.rail)),
            );
        sheet(c)
            .test_id("prompt-editor")
            .label(move || SharedString::from(name()))
            .max_w(px(800.))
            .h_full()
            .max_h(px(800.))
            .child(header)
            .child(
                scroll()
                    .test_id("editor-scroll")
                    .element_ref(&form.scroll)
                    .on_scroll(move |event: &ScrollEvent| {
                        form.offset.replace(event.offset.y.0);
                    })
                    .min_h(px(0.))
                    .flex_1()
                    .child(fields),
            )
            .child(message)
            .child(dynamic(move || {
                existing.get();
                let session = feedback.session.borrow();
                feedback
                    .copy
                    .message(session.id().unwrap_or_default())
                    .map(|note| text(note).accessibility_live_region(|| LiveRegion::Polite))
            }))
            .child(footer)
    }
}

fn sheet(c: Palette) -> View {
    view()
        .role(AccessibilityRole::Dialog)
        .w_full()
        .p_5()
        .gap_3()
        .flex_col()
        .bg(rgb(c.sheet))
        .text_color(rgb(c.ink))
        .text_size(px(14.))
        .border_1()
        .border_color(rgb(c.muted))
}

fn actions() -> View {
    view()
        .flex_row()
        .items_center()
        .flex_wrap()
        .gap_2()
        .justify_end()
}

fn heading_text(label: &'static str) -> Text {
    text(label)
        .role(AccessibilityRole::Header)
        .text_base()
        .font_weight(FontWeight::SEMIBOLD)
}

fn announce(message: &'static str) -> Text {
    text(message).accessibility_live_region(|| LiveRegion::Polite)
}
