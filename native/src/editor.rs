mod session;

use std::{cell::RefCell, rc::Rc};

use nsh_core::{
    Checked, LiveRegion,
    element::{Composition, after_render, key_label, modal, on_key_with},
    prelude::*,
};
use prompthub_core::{error::AppError, state::AuthorizationSnapshot};

use crate::{
    controls::{Panel, action, focus_ref, text_input},
    design::{Design, Palette},
    privacy,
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
    chat,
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
    unsupported,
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
    pub authorization: Signal<Option<AuthorizationSnapshot>>,
    panel: Panel,
    session: RefCell<Session>,
    finish: Rc<dyn Fn(bool)>,
}

impl Editor {
    pub fn new(panel: Panel, finish: Rc<dyn Fn(bool)>) -> Rc<Self> {
        Rc::new(Self {
            authorization: signal(panel.state.authorization_snapshot().ok()),
            panel,
            session: RefCell::new(Session::new()),
            finish,
        })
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
        let effect = batch(|| self.session.borrow_mut().act(action, &self.panel.state));
        self.apply(effect);
    }

    fn apply(self: &Rc<Self>, effect: Effect) {
        match effect {
            Effect::None => {}
            Effect::Finish(changed) => (self.finish)(changed),
            Effect::Quit => self.panel.host.approved(),
            Effect::Run(job) => {
                let editor = self.clone();
                let state = self.panel.state.clone();
                let ticket = job.ticket;
                // Dialog dismissal must never cancel an admitted write. The
                // window owns delivery; the blocking task owns core admission.
                let worker = blocking(move || job.run(&state));
                self.panel.owner.run(|| {
                    spawn(async move {
                        let result = worker.await.unwrap_or_else(|_| {
                            Err(AppError::internal("Prompt editor worker stopped"))
                        });
                        let effect = batch(|| {
                            editor.session.borrow_mut().complete(
                                ticket,
                                result,
                                &editor.panel.state,
                            )
                        });
                        editor.apply(effect);
                    });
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
                if !bindings.panel.host.active() {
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
            Screen::Unsupported => w.unsupported,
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
        let heading = if !changes {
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
        let screen = session.screen;
        let status = session.status;
        let existing = session.existing;
        let private = session.private;
        let chat = session.chat;
        let layer = session.layer;
        let title = session.title;
        let description = session.description;
        let system = session.system;
        let body = session.body;
        let inputs = [element_ref(), element_ref(), element_ref(), element_ref()];
        after_render(move || inputs[0].focus());
        let close = focus_ref();
        let duplicate = focus_ref();
        let focused = signal(None::<usize>);
        let frozen = move || matches!(status.get(), Status::Duplicating | Status::Deleting);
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
        let mut fields = view()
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
            .child(dynamic(move || {
                chat.get().then(|| text(w.chat).text_color(rgb(c.muted)))
            }));
        for (index, (id, label, value, height)) in [
            ("editor-title", w.title, title, 0.),
            ("editor-description", w.description, description, 60.),
            ("editor-system", w.system, system, 80.),
            ("editor-body", w.body, body, 180.),
        ]
        .into_iter()
        .enumerate()
        {
            let mut control = text_input(label, c)
                .value(value)
                .on_change(move |input: &str| {
                    // A late IME/blur event must not repopulate cleared fields
                    // or edit another prompt opened in the same window.
                    if screen.get_untracked() == Screen::Form(serial) {
                        value.set(input.to_owned());
                    }
                })
                .test_id(id)
                .element_ref(&inputs[index])
                .readonly(frozen)
                .on_composition_change(move |event: &Composition| composing.set(event.composing))
                .on_focus(move || focused.set(Some(index)))
                .on_blur(move || {
                    focused.set(None);
                    composing.set(false);
                });
            if index > 0 {
                control = control.multiline(true).h(px(height * design.scale));
            }
            fields = fields.child(
                view()
                    .flex_col()
                    .gap_2()
                    .child(text(label).font_weight(FontWeight::SEMIBOLD))
                    .child(control),
            );
        }
        // Multiline inputs otherwise insert Tab. Other controls use GPUI's
        // own wrap-around traversal within the most recently opened modal.
        effect(move || {
            if layer.get() == Layer::None
                && !composing.get()
                && let Some(index @ 1..=3) = focused.get()
            {
                on_key_with("shift+tab", modal_keys(), move |_| {
                    inputs[index - 1].focus()
                });
                on_key_with("tab", modal_keys(), move |_| {
                    if index < 3 {
                        inputs[index + 1].focus();
                    } else if existing.get_untracked() && !status.get_untracked().writing() {
                        duplicate.focus();
                    } else {
                        close.focus();
                    }
                });
            }
        });
        effect(move || {
            let target = match status.get() {
                Status::RequiredTitle => inputs[0],
                Status::RequiredBody => inputs[3],
                _ => return,
            };
            after_render(move || target.focus());
        });
        let editor = self.clone();
        let message = dynamic(move || {
            let status = status.get();
            let message = match status {
                Status::RequiredTitle if title.with(|s| s.trim().is_empty()) => w.title_required,
                Status::RequiredBody if body.with(|s| s.trim().is_empty()) => w.body_required,
                Status::Saving => w.saving,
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
            .child(scroll().min_h(px(0.)).flex_1().child(fields))
            .child(message)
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
