mod feedback;
#[cfg(any(target_os = "macos", target_os = "linux", test))]
mod unix;
#[cfg(windows)]
mod windows;
pub(crate) mod work;

use std::{cell::RefCell, rc::Rc, sync::Arc, time::Duration};

use nsh_core::{
    LiveRegion,
    element::{Composition, after_render, modal, on_key_with},
    prelude::*,
};
use prompthub_core::{
    commands::{prompt_copy::Source, security::security_lock},
    error::AppError,
    models::Variable,
    state::{AppState, AuthorizationSnapshot},
};
use prompthub_native::{
    publication::{LibraryView, Read},
    routes::modal_keys,
};

use crate::{
    controls::{FocusStop, Panel, action, field, focus_ref, primary, remember_focus},
    design::Palette,
};
use feedback::{Feedback, Outcome, Words};
use work::{Payload, Receipt, Request, Step, Values};

pub(crate) fn copy_label(language: &str) -> &'static str {
    Words::for_tag(language).copy
}

#[cfg(test)]
pub(crate) struct Clipboard(pub Arc<dyn Fn(String) -> Result<(), AppError> + Send + Sync>);

struct Attempt {
    id: SharedString,
    origin: FocusStop,
    request: Arc<Request>,
    lock: Option<Rc<dyn Fn()>>,
}

struct Form {
    attempt: Rc<Attempt>,
    fields: Vec<Variable>,
    values: RefCell<Values>,
}

/// One window-owned copy group, independent of selection, search and save feedback.
pub struct CopyFlow {
    panel: Panel,
    reads: RefCell<LibraryView>,
    current: RefCell<Option<Rc<Attempt>>>,
    busy: Signal<Option<SharedString>>,
    form: Signal<Option<Rc<Form>>>,
    feedback: Feedback,
    #[cfg(test)]
    clipboard: Option<Arc<Clipboard>>,
}

impl CopyFlow {
    pub fn new(panel: Panel) -> Rc<Self> {
        let flow = Rc::new(Self {
            panel,
            reads: RefCell::default(),
            current: RefCell::default(),
            busy: signal(None),
            form: signal_with(None, SignalEquals::Never),
            feedback: Feedback::default(),
            #[cfg(test)]
            clipboard: engine_context(),
        });
        let weak = Rc::downgrade(&flow);
        cleanup(move || {
            if let Some(flow) = weak.upgrade() {
                flow.cancel_request();
            }
        });
        flow
    }

    pub fn active(&self) -> bool {
        self.busy.with(Option::is_some)
    }

    pub fn count(&self, id: &str, initial: i64) -> i64 {
        self.feedback.count(id, initial)
    }

    fn cancel_request(&self) {
        self.reads.borrow_mut().invalidate();
        if let Some(attempt) = self.current.take() {
            attempt.request.cancel();
        }
    }

    pub fn revoke(&self) {
        self.cancel_request();
        batch(|| {
            self.form.set(None);
            self.busy.set(None);
            self.feedback.revoke();
        });
    }

    pub fn button(
        self: &Rc<Self>,
        id: SharedString,
        title: SharedString,
        locked: bool,
        colors: Palette,
    ) -> View {
        let words = Words::for_tag(self.panel.language.get());
        let label: SharedString = if locked {
            words.locked.into()
        } else {
            format!("{}: {title}", words.copy).into()
        };
        let busy = self.busy;
        let feedback = self.feedback;
        let target = id.clone();
        let caption = move || -> SharedString {
            if busy.with(|current| current.as_ref() == Some(&target)) {
                return words.waiting.into();
            }
            feedback.caption(target.as_str(), words).into()
        };
        let test_id = format!("prompt-copy-{id}");
        let origin = focus_ref();
        let flow = self.clone();
        action(caption, label, colors, move || {
            flow.start(id.clone(), locked, origin)
        })
        .test_id(&test_id)
        .element_ref(&origin)
        .flex_none()
        .w(px(24. + 72. * self.panel.design.get().scale))
        .border(px(0.))
        .disabled(locked)
        .disabled_style(|s| s.bg(rgb(colors.rail)))
    }

    pub fn start(self: &Rc<Self>, id: SharedString, locked: bool, origin: ElementRef) {
        if !locked {
            self.start_with(Source::Saved(id.to_string()), Values::new(), origin);
        }
    }

    pub fn start_with(self: &Rc<Self>, source: Source, values: Values, origin: ElementRef) {
        self.begin(source, values, origin, None, None);
    }

    pub fn editor_caption(&self, id: &str) -> &'static str {
        let words = Words::for_tag(self.panel.language.get());
        if self.active() {
            words.waiting
        } else {
            self.feedback.caption(id, words)
        }
    }

    pub fn message(&self, id: &str) -> Option<String> {
        self.feedback
            .message_for(id, Words::for_tag(self.panel.language.get()))
    }

    pub fn begin(
        self: &Rc<Self>,
        source: Source,
        values: Values,
        origin: ElementRef,
        expected: Option<AuthorizationSnapshot>,
        lock: Option<Rc<dyn Fn()>>,
    ) {
        if self.busy.with_untracked(Option::is_some) || !untracked(|| self.panel.host.active()) {
            return;
        }
        let Some(origin) = FocusStop::capture(self.panel.owner, origin) else {
            return;
        };
        let id = match &source {
            Source::Saved(id) => SharedString::from(id.clone()),
            Source::Draft(_) => SharedString::from(""),
        };
        let Ok((permit, _)) = self.reads.borrow_mut().request(&self.panel.state) else {
            return self.expire(self.feedback.replace(id, Outcome::Failed));
        };
        if expected.is_some_and(|access| access != permit.authorization()) {
            return self.revoke();
        }
        let request = Request::new(permit.authorization(), source);
        let attempt = Rc::new(Attempt {
            id,
            origin,
            request: Arc::new(request),
            lock,
        });
        self.current.replace(Some(attempt.clone()));
        batch(|| {
            self.feedback.clear();
            self.busy.set(Some(attempt.id.clone()));
        });
        self.run(attempt, values, permit);
    }

    fn owns(&self, attempt: &Rc<Attempt>) -> bool {
        self.current
            .borrow()
            .as_ref()
            .is_some_and(|current| Rc::ptr_eq(current, attempt))
    }

    fn run(self: &Rc<Self>, attempt: Rc<Attempt>, values: Values, permit: Read) {
        let flow = self.clone();
        let state = self.panel.state.clone();
        let request = attempt.request.clone();
        self.panel.submit(async move {
            let result = blocking(move || request.resolve(&state, values)).await;
            if !flow.owns(&attempt) {
                return;
            }
            if !attempt.origin.mounted() {
                flow.cancel_request();
                flow.busy.set(None);
                return;
            }
            let outcome = match result {
                Ok(Ok(Step::Fill(fields, values))) => {
                    flow.publish(&attempt, permit, || {
                        flow.form.set(Some(Rc::new(Form {
                            attempt: attempt.clone(),
                            fields,
                            values: RefCell::new(values),
                        })))
                    });
                    return;
                }
                Ok(Ok(Step::Ready(payload))) => {
                    let state = flow.panel.state.clone();
                    #[cfg(test)]
                    let clipboard = flow.clipboard.clone();
                    match blocking(move || {
                        #[cfg(test)]
                        if let Some(target) = clipboard {
                            return payload.write(
                                &state,
                                |text| Ok(text.to_owned()),
                                |text| (target.0)(text),
                            );
                        }
                        write(&state, *payload)
                    })
                    .await
                    {
                        Ok(Ok(receipt)) => Outcome::Copied(receipt),
                        _ => Outcome::Denied,
                    }
                }
                _ => Outcome::Failed,
            };
            let mut dismiss = None;
            flow.publish(&attempt, permit, || {
                flow.current.take();
                flow.busy.set(None);
                dismiss = Some(flow.feedback.replace(attempt.id.clone(), outcome));
            });
            if let Some(dismiss) = dismiss {
                flow.expire(dismiss);
            }
        });
    }

    fn publish(&self, attempt: &Rc<Attempt>, permit: Read, commit: impl FnOnce()) {
        if !self.owns(attempt) {
            return;
        }
        batch(|| {
            if !matches!(permit.publish(&self.panel.state, commit), Ok(true)) {
                self.revoke();
            }
        });
    }

    fn expire(&self, dismiss: impl FnOnce() + 'static) {
        self.panel.owner.run(|| {
            set_timeout(Duration::from_secs(5), dismiss);
        });
    }

    pub fn overlay(self: &Rc<Self>) -> AnyElement {
        let flow = self.clone();
        dynamic(move || {
            let words = Words::for_tag(flow.panel.language.get());
            let design = flow.panel.design;
            if let Some(form) = flow.form.get() {
                let flow = flow.clone();
                return Some(
                    flow.panel
                        .host
                        .present(move || flow.dialog(form.clone(), words)),
                );
            }
            flow.feedback.message(words).map(|message| {
                crate::design::overlay(design)
                    .test_id("prompt-copy-feedback")
                    .role(AccessibilityRole::Status)
                    .pointer_events(PointerEvents::None)
                    .absolute()
                    .bottom(px(16.))
                    .right(px(16.))
                    .max_w(px(400.))
                    .text_color(move || rgb(design.get().colors.ink))
                    .p_3()
                    .child(text(message).accessibility_live_region(|| LiveRegion::Polite))
                    .into_element()
            })
        })
        .into_element()
    }

    fn dialog(self: &Rc<Self>, form: Rc<Form>, words: &'static Words) -> Dialog {
        let design = self.panel.design;
        let origin = form.attempt.origin;
        let panel = element_ref();
        let composing = signal(false);
        let cancel = {
            let flow = self.clone();
            let form = form.clone();
            move || {
                if !flow.showing(&form) || composing.get_untracked() {
                    return;
                }
                origin.return_from(panel);
                flow.cancel_request();
                flow.form.set(None);
                flow.busy.set(None);
            }
        };
        let dismiss = cancel.clone();
        let host = self.panel.host;
        effect(move || {
            if host.active() && !composing.get() {
                let escape = dismiss.clone();
                on_key_with("escape", modal_keys(), move |_| escape());
            }
        });
        let error = signal(None::<&'static str>);
        let mut buttons = view().flex_row().flex_wrap().justify_end().gap_2();
        if form.attempt.request.authorization.is_unlocked() {
            let privacy = crate::privacy::Words::for_tag(self.panel.language.get());
            let flow = self.clone();
            let current = form.clone();
            buttons = buttons.child(
                action(privacy.lock, privacy.lock, design, move || {
                    if flow.showing(&current) {
                        if let Some(lock) = &current.attempt.lock {
                            flow.revoke();
                            lock();
                        } else if security_lock(&flow.panel.state).is_ok() {
                            flow.revoke();
                        } else {
                            error.set(Some(privacy.failed));
                        }
                    }
                })
                .test_id("copy-lock"),
            );
        }
        let mut inputs = Vec::with_capacity(form.fields.len());
        let mut fields = scroll().min_h(px(0.)).flex_1();
        for (index, variable) in form.fields.iter().enumerate() {
            let label = variable
                .label
                .as_deref()
                .filter(|name| !name.trim().is_empty())
                .unwrap_or(&variable.name)
                .to_owned();
            let value = signal(String::new());
            let target = element_ref();
            if index == 0 {
                after_render(move || target.focus());
            }
            let active = signal(false);
            remember_focus(target);
            let mut input = field(label.clone(), value, design)
                .on_composition_change(move |event: &Composition| composing.set(event.composing))
                .on_focus(move || active.set(true))
                .on_blur(move || {
                    active.set(false);
                    composing.set(false);
                })
                .test_id(&format!("copy-value-{index}"))
                .element_ref(&target);
            if variable.r#type == "textarea" {
                input = input.multiline(true).h(px(88.));
                effect(move || {
                    if active.get() && host.active() && !composing.get() {
                        on_key_with("tab", modal_keys(), move |_| target.focus_past(None, true));
                        on_key_with("shift+tab", modal_keys(), move |_| {
                            target.focus_past(None, false)
                        });
                    }
                });
            } else if variable.r#type == "number" {
                input = input.keyboard_type(KeyboardType::Numeric);
            }
            let mut row = view()
                .flex_col()
                .mb_3()
                .gap_1()
                .child(text(label))
                .child(input);
            if variable.r#type == "select"
                && let Some(options) = &variable.options
            {
                let mut choices = view().flex_row().flex_wrap().gap_2();
                for (choice, option) in options.iter().enumerate() {
                    let item = option.clone();
                    choices = choices.child(
                        action(option.clone(), option.clone(), design, move || {
                            if untracked(|| host.active()) && !composing.get_untracked() {
                                value.set(item.clone());
                            }
                        })
                        .test_id(&format!("copy-choice-{index}-{choice}")),
                    );
                }
                row = row.child(choices);
            }
            fields = fields.child(row);
            inputs.push((value, target));
        }
        let flow = self.clone();
        let submit = move || {
            if !flow.showing(&form) || composing.get_untracked() {
                return;
            }
            for (value, target) in &inputs {
                if value.with_untracked(|text| text.trim().is_empty()) {
                    error.set(Some(words.required));
                    target.focus();
                    return;
                }
            }
            let read = flow.reads.borrow_mut().request(&flow.panel.state);
            let Ok((permit, _)) = read else {
                return flow.revoke();
            };
            if permit.authorization() != form.attempt.request.authorization {
                return flow.revoke();
            }
            let mut values = form.values.take();
            for (variable, (value, _)) in form.fields.iter().zip(&inputs) {
                values.insert(variable.name.clone(), value.get_untracked());
            }
            origin.return_from(panel);
            flow.form.set(None);
            flow.run(form.attempt.clone(), values, permit);
        };
        let panel = crate::design::overlay(design)
            .element_ref(&panel)
            .test_id("prompt-copy-fill")
            .role(AccessibilityRole::Dialog)
            .label(words.fill)
            .w_full()
            .max_w(move || px(520. * design.get().scale.max(1.)))
            .h_full()
            .max_h(move || px(420. * design.get().scale.max(1.)))
            .flex_col()
            .p_5()
            .gap_4()
            .text_color(move || rgb(design.get().colors.ink))
            .child(
                text(words.fill)
                    .role(AccessibilityRole::Header)
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD),
            )
            .child(fields)
            .child(dynamic(move || {
                error.get().map(|message| {
                    text(message).accessibility_live_region(|| LiveRegion::Assertive)
                })
            }))
            .child(
                buttons
                    .child(
                        action(words.cancel, words.cancel, design, cancel.clone())
                            .test_id("copy-cancel"),
                    )
                    .child(
                        primary(words.confirm, words.confirm, design, submit)
                            .test_id("copy-confirm"),
                    ),
            );
        modal()
            .animation(ModalAnimation::None)
            .close_on_escape(false)
            .close_on_backdrop_press(false)
            .on_cancel(cancel)
            .child(crate::design::backdrop(design).p_5().child(panel))
    }

    fn showing(&self, form: &Rc<Form>) -> bool {
        untracked(|| self.panel.host.active())
            && self
                .form
                .with_untracked(|current| current.as_ref().is_some_and(|now| Rc::ptr_eq(now, form)))
    }
}

#[cfg(windows)]
fn write(state: &AppState, payload: Payload) -> Result<Receipt, AppError> {
    payload.write(state, windows::stage, windows::transfer)
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn write(state: &AppState, payload: Payload) -> Result<Receipt, AppError> {
    let unavailable = |_| AppError::io("clipboard unavailable");
    payload.write_owned(
        state,
        |text| unix::Writer::stage(text).map_err(unavailable),
        |writer| writer.transfer(Duration::from_secs(1)).map_err(unavailable),
    )
}
