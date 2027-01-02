mod form;
mod mode;
mod session;
pub(crate) mod words;

use std::{cell::RefCell, rc::Rc};

use nsh_core::{
    Checked, LiveRegion,
    element::{after_render, key_label, modal, on_key_with},
    prelude::*,
};
use prompthub_core::{error::AppError, models::PromptCounts, state::AuthorizationSnapshot};

use crate::{
    controls::{
        FocusMemory, FocusStop, Panel, action, dialog_button, focus_ref, primary, quiet,
        switch_track, text_input,
    },
    copy::CopyFlow,
    design::{Design, overlay},
    privacy,
    window::Exit,
};
use prompthub_native::routes::modal_keys;
use session::{Action, Effect, Intent, Layer, Screen, Session, Status, shortcuts};
pub use session::{Finish, TrashReceipt};

crate::catalog!(
    Words,
    "editor",
    new,
    edit,
    title,
    title_placeholder,
    description,
    system,
    add_system,
    body,
    group_authoring,
    group_organization,
    private,
    save,
    close,
    duplicate,
    duplicate_prompt,
    duplicate_title,
    duplicate_default => valid_duplicate_default,
    duplicate_confirm,
    duplicated,
    delete,
    delete_confirm,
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
    frost_failed,
    duplicating,
    duplicate_failed,
    deleting,
    delete_failed,
);

fn valid_duplicate_default(template: &str) -> bool {
    template.matches("{title}").count() == 1 && template.matches(['{', '}']).count() == 2
}

pub(crate) fn duplicate_default_title(language: &str, title: &str) -> String {
    Words::for_tag(language)
        .duplicate_default
        .replace("{title}", title)
}

pub struct Editor {
    pub copy: Rc<CopyFlow>,
    copy_origin: ElementRef,
    decision_origin: Stored<Option<(FocusStop, ElementRef)>>,
    strip_close: RefCell<Option<Rc<dyn Fn() -> bool>>>,
    counts: Rc<dyn Fn() -> Option<PromptCounts>>,
    mode: mode::Preference,
    pub authorization: Signal<Option<AuthorizationSnapshot>>,
    panel: Panel,
    session: RefCell<Session>,
    finish: Rc<dyn Fn(Finish)>,
}

impl Editor {
    pub fn new(
        panel: Panel,
        counts: Rc<dyn Fn() -> Option<PromptCounts>>,
        finish: Rc<dyn Fn(Finish)>,
    ) -> Rc<Self> {
        let authorization = panel.host.authorization;
        authorization.set(panel.state.authorization_snapshot().ok());
        let editor = Rc::new(Self {
            mode: mode::Preference::new(),
            copy: CopyFlow::new(panel.clone()),
            copy_origin: focus_ref(),
            decision_origin: stored(None),
            strip_close: RefCell::new(None),
            counts,
            authorization,
            panel,
            session: RefCell::new(Session::new()),
            finish,
        });
        editor.load_mode();
        editor
    }

    pub(crate) fn initial_counts(&self) -> Option<PromptCounts> {
        (self.counts)()
    }

    pub(crate) fn register_strip_close(&self, handler: Option<Rc<dyn Fn() -> bool>>) {
        *self.strip_close.borrow_mut() = handler;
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
        // A queued release may arrive after a window decision opened.
        if self.panel.host.covers_content()
            && !matches!(action, Action::Go(Intent::Quit | Intent::Restart(..)))
        {
            return;
        }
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
        if matches!(action, Action::Escape) {
            if self.session.borrow().layer.get_untracked() == Layer::None {
                let close = self.strip_close.borrow().clone();
                if close.is_some_and(|handler| handler()) {
                    return;
                }
            } else if let Some((origin, panel)) = self.decision_origin.replace(None) {
                origin.return_from(panel);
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
            Effect::Finish(finish) => (self.finish)(finish),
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

    pub fn overlay(self: &Rc<Self>) -> AnyElement {
        let editor = self.clone();
        let screen = self.session.borrow().screen;
        let layer = self.session.borrow().layer;
        let status = self.session.borrow().status;
        dynamic(move || {
            let current = screen.get();
            if current == Screen::Closed {
                editor.register_strip_close(None);
                return None;
            }
            if !matches!(current, Screen::Form(_)) {
                editor.register_strip_close(None);
            }
            if current == Screen::Locked {
                let close = stored(editor.clone());
                let session = editor.session.borrow();
                let item = session.locked.as_deref().expect("locked prompt metadata");
                return Some(view().child(crate::prompt_list::locked_info(
                    &editor.panel,
                    item,
                    move || close.with(|editor| editor.request_close()),
                )));
            }
            let words = editor.words();
            let composing = signal(false);
            let host = editor.panel.host;
            let copy = editor.copy.clone();
            let exposed = computed(move || {
                !host.covers_content() && layer.get() == Layer::None && !copy.prompting()
            });
            let panel = match current {
                Screen::Form(_) if !editor.mode.ready.get() => {
                    editor.notice(words, Screen::Loading)
                }
                // Appearance belongs to style bindings, not the owner of the
                // active tab, local drafts, IME session and keyboard bindings.
                Screen::Form(serial) => {
                    untracked(|| editor.form(words, composing, serial, exposed))
                        .key(format!("form-{serial}"))
                }
                _ => editor.notice(words, current),
            };
            let confirm = editor.clone();
            let bindings = editor.clone();
            // NSH window bindings, unlike raw capture rules, also reach
            // focused inputs. The effect's owner drops old bindings on rerun.
            effect(move || {
                if !bindings.panel.host.active() || bindings.copy.active() {
                    return;
                }
                if !composing.get() && layer.get() == Layer::None && !status.get().writing() {
                    crate::workbench::bind_editor_commands();
                }
                for (key, action) in shortcuts(composing.get(), layer.get()) {
                    bindings.bind(key, action);
                }
            });
            let top = move || host.active() && exposed.get();
            let backdrop = match current {
                // Discard every protected sample, including a late frame from the old form.
                Screen::Revoked => {
                    crate::design::panel_backdrop(editor.panel.design, top, || None).child(panel)
                }
                _ => editor.panel.blocking(panel, top),
            };
            Some(
                view()
                    .child(editor.dialog(backdrop, move || {
                        exposed.get_untracked() && !composing.get_untracked()
                    }))
                    .child(dynamic(move || {
                        let layer = layer.get();
                        (layer != Layer::None)
                            .then(|| confirm.confirmation(words, layer, composing))
                    })),
            )
        })
        .into_element()
    }

    fn bind(self: &Rc<Self>, key: &str, action: Action) {
        let editor = self.clone();
        on_key_with(key, modal_keys(), move |_| editor.act(action.clone()));
    }

    fn button(self: &Rc<Self>, caption: &'static str, intent: Action) -> View {
        let editor = self.clone();
        let design = self.panel.design;
        let commit = matches!(
            intent,
            Action::Save | Action::Retry | Action::ConfirmRestore
        );
        let dismiss = matches!(intent, Action::Escape | Action::Go(Intent::Close));
        let press = move || editor.act(intent.clone());
        if commit {
            primary(caption, caption, design, press)
        } else if dismiss {
            dialog_button(caption, design, false, press)
        } else {
            action(caption, caption, design, press)
        }
    }

    fn dialog(self: &Rc<Self>, backdrop: View, dismissible: impl Fn() -> bool + 'static) -> Dialog {
        let editor = self.clone();
        modal()
            .animation(ModalAnimation::None)
            .close_on_escape(false)
            .close_on_backdrop_press(false)
            .on_cancel(move || {
                if dismissible() {
                    editor.act(Action::Escape);
                }
            })
            .child(backdrop.p_4())
    }

    fn notice(self: &Rc<Self>, w: &'static Words, screen: Screen) -> View {
        let message = match screen {
            Screen::Loading => w.loading,
            Screen::Failed => w.failed,
            Screen::Revoked => w.revoked,
            Screen::Closed | Screen::Locked | Screen::Form(_) => unreachable!(),
        };
        let mut buttons = actions();
        if screen == Screen::Failed {
            buttons = buttons.child(self.button(w.retry, Action::Retry));
        }
        if screen == Screen::Loading && self.authorization.get().is_some_and(|a| a.is_unlocked()) {
            let words = privacy::Words::for_tag(self.panel.language.get());
            buttons = buttons.child(
                self.button(words.lock, Action::Go(Intent::Lock))
                    .test_id("editor-lock"),
            );
        }
        let close = focus_ref();
        after_render(move || close.focus());
        sheet(self.panel.design)
            .test_id("editor-notice")
            .max_w(px(480.))
            .label(message)
            .child(announce(message))
            .child(
                buttons.child(
                    self.button(w.close, Action::Go(Intent::Close))
                        .element_ref(&close)
                        .test_id("editor-notice-close"),
                ),
            )
    }

    fn confirmation(
        self: &Rc<Self>,
        w: &'static Words,
        layer: Layer,
        composing: Signal<bool>,
    ) -> Dialog {
        let changes = layer == Layer::Changes;
        let discard_trash = layer == Layer::Delete;
        let history = form::history::HistoryWords::for_tag(self.panel.language.get());
        let heading = match layer {
            Layer::Restore(..) => history.confirm,
            Layer::Duplicate => w.duplicate_prompt,
            Layer::Delete => w.delete_prompt,
            Layer::Changes if self.session.borrow().locking() => {
                privacy::Words::for_tag(self.panel.language.get()).lock_changes
            }
            Layer::Changes | Layer::None => w.changes,
        };
        let dialog = element_ref();
        self.decision_origin.replace(
            use_context::<FocusMemory>()
                .and_then(|focus| focus.0.get())
                .map(|origin| (origin, dialog)),
        );
        let safe = focus_ref();
        let mut initial = safe;
        let mut buttons = actions().child(
            self.button(
                if changes || discard_trash {
                    w.keep
                } else {
                    w.cancel
                },
                Action::Escape,
            )
            .element_ref(&safe)
            .test_id("editor-cancel"),
        );
        let design = self.panel.design;
        let mut details = view()
            .flex_col()
            .flex_none()
            .gap_3()
            .child(heading_text(heading));
        if changes {
            buttons = buttons
                .child(
                    self.button(w.discard, Action::Discard)
                        .test_id("editor-discard"),
                )
                .child(
                    self.button(w.save, Action::Save)
                        .hint(key_label("mod+s"))
                        .test_id("editor-confirm-save"),
                );
        } else if layer == Layer::Duplicate {
            let (seed, duplicate_error) = {
                let session = self.session.borrow();
                (
                    duplicate_default_title(self.panel.language.get(), session.saved_title()),
                    session.duplicate_error,
                )
            };
            let draft_title = signal(seed);
            let input = element_ref();
            initial = input;
            let confirm = self.clone();
            let submit = Rc::new(move || {
                if !composing.get_untracked() {
                    let raw = draft_title.get_untracked();
                    confirm.act(Action::ConfirmDuplicate(raw));
                    if confirm.session.borrow().duplicate_error.get_untracked() {
                        input.focus();
                    } else if confirm.session.borrow().layer.get_untracked() == Layer::None {
                        confirm.decision_origin.replace(None);
                    }
                }
            });
            let enter = submit.clone();
            let click = submit.clone();
            details = details
                .child(text(w.duplicate_title).font_weight(FontWeight::SEMIBOLD))
                .child(
                    text_input(w.duplicate_title, design)
                        .test_id("editor-duplicate-input")
                        .element_ref(&input)
                        .value(draft_title)
                        .on_change(move |raw: &str| {
                            draft_title.set(raw.to_owned());
                            if duplicate_error.get_untracked() && !raw.trim().is_empty() {
                                duplicate_error.set(false);
                            }
                        })
                        .on_composition_change(move |event: &Composition| {
                            composing.set(event.composing)
                        })
                        .on_blur(move || composing.set(false))
                        .on_submit(move |_: &str| enter()),
                )
                .child(dynamic(move || {
                    duplicate_error.get().then(|| {
                        announce(w.title_required)
                            .test_id("editor-duplicate-error")
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                }));
            buttons = buttons.child(
                dialog_button(w.duplicate_confirm, design, true, move || click())
                    .test_id("editor-confirm-duplicate"),
            );
        } else if let Layer::Restore(version, private, _) = layer {
            let privacy = privacy::Words::for_tag(self.panel.language.get());
            let visibility = if private { w.private } else { privacy.public };
            details = details
                .child(text(format!("v{version} · {visibility}")).font_weight(FontWeight::SEMIBOLD))
                .child(text(history.notice));
            if self.session.borrow().private.get_untracked() && !private {
                details =
                    details.child(text(privacy.public_warning).font_weight(FontWeight::SEMIBOLD));
            }
            buttons = buttons.child(
                self.button(history.restore, Action::ConfirmRestore)
                    .test_id("history-confirm"),
            );
        } else {
            details = details.child(text(w.delete_note));
            buttons = buttons.child(
                self.button(w.delete_confirm, Action::ConfirmDelete)
                    .test_id("editor-confirm-delete"),
            );
        }
        after_render(move || initial.focus());
        let panel = sheet(design)
            .role(AccessibilityRole::AlertDialog)
            .label(heading)
            .test_id("editor-confirm")
            .element_ref(&dialog)
            .max_w(move || px(560. * design.get().scale.max(1.)))
            .max_h_full()
            .child(scroll().min_h(px(0.)).flex_shrink_1().child(details))
            .child(buttons.flex_none());
        let host = self.panel.host;
        self.dialog(
            self.panel.blocking(panel, move || host.active()),
            move || !composing.get_untracked(),
        )
    }

    fn form(
        self: &Rc<Self>,
        w: &'static Words,
        composing: Signal<bool>,
        serial: u64,
        exposed: Memo<bool>,
    ) -> View {
        let design = self.panel.design;
        let words = privacy::Words::for_tag(self.panel.language.get());
        let authorization = self.authorization;
        let unlocked = move || authorization.get().is_some_and(|a| a.is_unlocked());
        let session = self.session.borrow();
        let status = session.status;
        let existing = session.existing;
        let version = session.version;
        let record = session.record;
        let private = session.private;
        let title = session.title;
        let draft = session.draft;
        let chat = session.chat;
        let language = self.panel.language.get();
        let labels = words::Labels::for_tag(language);
        let list_words = crate::prompt_list::ListText::for_tag(language);
        let badges = crate::classification_badges::BadgeWords::for_tag(language);
        let classification = crate::classification_picker::ClassificationWords::for_tag(language);
        let form = form::Form::new(
            &session,
            design,
            self.panel.language,
            composing,
            serial,
            w,
            labels,
            badges,
            classification,
            self.initial_counts(),
            exposed,
        );
        drop(session);
        let writing = move || status.get().writing();
        let name = move || if existing.get() { w.edit } else { w.new };
        let editor = self.clone();
        let lock = self.clone();
        let meta_copy = self.copy.clone();
        let header_meta = dynamic(move || {
            if !existing.get() {
                return None;
            }
            let rec = record.get()?;
            let usage = meta_copy.count(&rec.id, rec.usage);
            let ver = version.get();
            Some(
                text(format!("v{ver} · {}: {usage}", list_words.uses))
                    .test_id("editor-header-meta")
                    .tabular_nums()
                    .text_xs()
                    .flex_none()
                    .label(format!(
                        "{}: {ver} · {}: {usage}",
                        list_words.revision, list_words.uses
                    ))
                    .text_color(move || {
                        let c = design.get().colors;
                        rgb(c.panel_caption(c.muted))
                    }),
            )
        });
        let private_switch = quiet(
            move || {
                SharedString::from(if private.get() {
                    w.private
                } else {
                    words.public
                })
            },
            w.private,
            design,
            move || editor.act(Action::TogglePrivate),
        )
        .test_id("editor-private")
        .flex_row()
        .gap_2()
        .child(dynamic(move || switch_track(design, private.get())))
        .role(AccessibilityRole::Switch)
        .hint(move || {
            SharedString::from(if !unlocked() {
                words.unlock_hint
            } else if private.get() {
                words.metadata
            } else {
                ""
            })
        })
        .tooltip(crate::workbench::rail::tooltip(
            move || {
                SharedString::from(if !unlocked() {
                    words.unlock_hint
                } else if private.get() {
                    words.metadata
                } else {
                    w.private
                })
            },
            design,
        ))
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
        .disabled_style(|s| s.bg(move || rgb(design.get().colors.well())));
        let header_controls = view()
            .flex_row()
            .flex_wrap()
            .flex_none()
            .items_center()
            .gap_2()
            .child(header_meta)
            .child(private_switch)
            .child(dynamic(move || {
                unlocked().then(|| {
                    form.header_navigation(
                        lock.clone(),
                        "editor-lock",
                        words.lock,
                        crate::workbench::rail::Icon::Locked,
                        Intent::Lock,
                    )
                })
            }));
        let header = view()
            .test_id("editor-header")
            .flex_row()
            .flex_wrap()
            .flex_none()
            .items_center()
            .gap_2()
            .px_1()
            .pb_3()
            .border_b_1()
            .border_color(move || rgb(design.get().colors.line))
            .child(form.title_input(title))
            .child(header_controls);
        let editor = self.clone();
        let utilities = dynamic(move || {
            existing.get().then(|| {
                view()
                    .test_id("editor-utilities")
                    .flex_col()
                    .flex_none()
                    .gap_1()
                    .pt_2()
                    .px_1()
                    .pb_1()
                    .border_t_1()
                    .border_color(move || rgb(design.get().colors.line))
                    .child(
                        form.rail_utility(
                            editor.clone(),
                            "editor-duplicate",
                            w.duplicate,
                            crate::workbench::rail::Icon::Copy,
                            false,
                            Intent::Duplicate,
                        )
                        .disabled(writing),
                    )
                    .child(
                        form.rail_utility(
                            editor.clone(),
                            "editor-delete",
                            w.delete,
                            crate::workbench::rail::Icon::Delete,
                            true,
                            Intent::Delete,
                        )
                        .disabled(writing),
                    )
            })
        });
        let editor = self.clone();
        // Keep the live region stable while typing more into a dirty draft.
        let save_feedback = computed(move || {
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
                Status::ClassificationConflict => labels.classification_conflict,
                Status::Saving | Status::Snapshotting | Status::Restoring => w.saving,
                Status::SaveFailed => w.save_failed,
                Status::LockFailed => words.failed,
                Status::Duplicating => w.duplicating,
                Status::DuplicateFailed => w.duplicate_failed,
                Status::Deleting => w.deleting,
                Status::DeleteFailed => w.delete_failed,
                _ if editor.session.borrow().publishing() => words.public_warning,
                _ if editor.session.borrow().dirty() => return Some((w.unsaved, Tone::Muted)),
                Status::Saved => return Some((w.saved, Tone::Saved)),
                Status::Duplicated => return Some((w.duplicated, Tone::Saved)),
                _ => return None,
            };
            Some((
                message,
                if status.writing() {
                    Tone::Working
                } else {
                    Tone::Important
                },
            ))
        });
        let message = dynamic(move || {
            save_feedback.get().map(|(message, tone)| {
                announce(message)
                    .max_w_full()
                    .font_weight(if tone == Tone::Muted {
                        FontWeight::NORMAL
                    } else {
                        FontWeight::SEMIBOLD
                    })
                    .text_color(move || {
                        let c = design.get().colors;
                        rgb(match tone {
                            Tone::Muted => c.panel_caption(c.muted),
                            Tone::Saved | Tone::Working => c.panel_caption(c.accent),
                            Tone::Important => c.ink,
                        })
                    })
            })
        });
        let save = self.clone();
        let copy = self.clone();
        let start = self.clone();
        let feedback = self.clone();
        let commands = actions()
            .child(
                quiet(
                    move || {
                        let _ = existing.get();
                        SharedString::from(
                            copy.copy
                                .editor_caption(copy.session.borrow().id().unwrap_or_default()),
                        )
                    },
                    crate::copy::copy_label(self.panel.language.get()),
                    design,
                    move || {
                        if !composing.get_untracked() {
                            start.act(Action::Copy);
                        }
                    },
                )
                .test_id("editor-copy")
                .min_w(px(56.))
                .hint(key_label("mod+enter"))
                .element_ref(&self.copy_origin)
                .disabled(writing),
            )
            .child(
                form.navigation(self.clone(), "editor-close", w.close, Intent::Close)
                    .min_w(px(56.)),
            )
            .child(
                dialog_button(w.save, design, true, move || {
                    if exposed.get_untracked() && !composing.get_untracked() {
                        save.act(Action::Save);
                    }
                })
                .hint(key_label("mod+s"))
                .test_id("editor-save")
                .min_w(px(56.))
                .disabled(writing),
            );
        let footer = actions()
            .flex_none()
            .px_1()
            .pt_3()
            .border_t_1()
            .border_color(move || rgb(design.get().colors.line))
            .child(view().flex_auto().min_w(px(0.)).max_w_full().child(message))
            .child(commands);
        sheet(design)
            .test_id("prompt-editor")
            .label(move || SharedString::from(name()))
            .max_w(px(1120.))
            .h_full()
            .max_h(px(860.))
            .child(header)
            .child(form.fields(self.clone(), utilities.into_element()))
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

#[derive(Clone, Copy, PartialEq)]
enum Tone {
    Muted,
    Working,
    Saved,
    Important,
}

fn sheet(design: Memo<Design>) -> View {
    overlay(design)
        .role(AccessibilityRole::Dialog)
        .w_full()
        .p_4()
        .gap_3()
        .flex_col()
        .text_color(move || rgb(design.get().colors.ink))
        .text_size(px(14.))
}

fn actions() -> View {
    view()
        .max_w_full()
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
    text(message)
        .role(AccessibilityRole::Status)
        .accessibility_live_region(|| LiveRegion::Polite)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_default_template_validation_and_formatting() {
        assert!(valid_duplicate_default("{title} (Copy)"));
        assert!(!valid_duplicate_default("Copy"));
        assert!(!valid_duplicate_default("{title} {title}"));
        assert!(!valid_duplicate_default("{title} {other}"));
        assert_eq!(
            duplicate_default_title("en", "A {title}"),
            "A {title} (Copy)"
        );
        assert_eq!(duplicate_default_title("zh", "测试"), "测试（副本）");
        assert_eq!(duplicate_default_title("zh-TW", "測試"), "測試（副本）");
        assert_eq!(duplicate_default_title("ja", "テスト"), "テスト（コピー）");
        assert_eq!(duplicate_default_title("de", "Probe"), "Probe (Kopie)");
        assert_eq!(duplicate_default_title("es", "Prueba"), "Prueba (Copia)");
        assert_eq!(duplicate_default_title("fr", "Essai"), "Essai (Copie)");
    }
}
