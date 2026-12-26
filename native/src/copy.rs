mod feedback;
#[cfg(windows)]
mod windows;
mod work;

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
    state::AppState,
};
use prompthub_native::{
    publication::{LibraryView, Read},
    routes::modal_keys,
};

use crate::{
    controls::{Panel, action, field, focus_ref},
    design::Palette,
};
use feedback::{Feedback, Outcome, Words};
use work::{Payload, Receipt, Request, Step, Values};

struct Attempt {
    id: SharedString,
    origin: ElementRef,
    request: Arc<Request>,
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
        if self.busy.with_untracked(Option::is_some) {
            return;
        }
        let id = match &source {
            Source::Saved(id) => SharedString::from(id.clone()),
            Source::Draft(_) => SharedString::from(""),
        };
        let Ok((permit, _)) = self.reads.borrow_mut().request(&self.panel.state) else {
            return self.expire(self.feedback.replace(id, Outcome::Failed));
        };
        let request = Request::new(permit.authorization(), source);
        let attempt = Rc::new(Attempt {
            id,
            origin,
            request: Arc::new(request),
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
        self.panel.owner.run(|| {
            spawn(async move {
                let result = blocking(move || request.resolve(&state, values)).await;
                if !flow.owns(&attempt) {
                    return;
                }
                if attempt.origin.node().is_none() {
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
                        match blocking(move || write(&state, *payload)).await {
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
            let colors = flow.panel.design.get().colors;
            if let Some(form) = flow.form.get() {
                return Some(flow.dialog(form, words, colors).into_element());
            }
            flow.feedback.message(words).map(|message| {
                view()
                    .test_id("prompt-copy-feedback")
                    .absolute()
                    .bottom(px(16.))
                    .right(px(16.))
                    .max_w(px(400.))
                    .bg(rgb(colors.sheet))
                    .text_color(rgb(colors.ink))
                    .border_1()
                    .border_color(rgb(colors.muted))
                    .rounded(px(6.))
                    .p_3()
                    .child(text(message).accessibility_live_region(|| LiveRegion::Polite))
                    .into_element()
            })
        })
        .into_element()
    }

    fn dialog(self: &Rc<Self>, form: Rc<Form>, words: &'static Words, colors: Palette) -> Dialog {
        let origin = form.attempt.origin;
        let cancel = {
            let flow = self.clone();
            let form = form.clone();
            move || {
                if !flow.showing(&form) {
                    return;
                }
                flow.cancel_request();
                flow.form.set(None);
                flow.busy.set(None);
                after_render(move || origin.focus());
            }
        };
        let composing = signal(false);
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
                action(privacy.lock, privacy.lock, colors, move || {
                    if flow.showing(&current) {
                        if security_lock(&flow.panel.state).is_ok() {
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
            fields = fields.child(
                view()
                    .flex_col()
                    .mb_3()
                    .gap_1()
                    .child(text(label.clone()))
                    .child(
                        field(label, value, colors)
                            .on_composition_change(move |event: &Composition| {
                                composing.set(event.composing)
                            })
                            .on_blur(move || composing.set(false))
                            .multiline(variable.r#type == "textarea")
                            .keyboard_type(if variable.r#type == "number" {
                                KeyboardType::Numeric
                            } else {
                                KeyboardType::Default
                            })
                            .test_id(&format!("copy-value-{index}"))
                            .element_ref(&target),
                    ),
            );
            inputs.push((value, target));
        }
        let flow = self.clone();
        let submit = move || {
            if !flow.showing(&form) {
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
            flow.form.set(None);
            after_render(move || origin.focus());
            flow.run(form.attempt.clone(), values, permit);
        };
        let panel = view()
            .test_id("prompt-copy-fill")
            .role(AccessibilityRole::Dialog)
            .label(words.fill)
            .w_full()
            .max_w(px(520.))
            .h_full()
            .max_h(px(420.))
            .flex_col()
            .p_5()
            .gap_4()
            .bg(rgb(colors.sheet))
            .text_color(rgb(colors.ink))
            .border_1()
            .border_color(rgb(colors.muted))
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
                    .child(action(words.cancel, words.cancel, colors, cancel.clone()))
                    .child(action(words.confirm, words.confirm, colors, submit)),
            );
        modal()
            .animation(ModalAnimation::None)
            .close_on_escape(false)
            .on_cancel(cancel)
            .child(
                view()
                    .size_full()
                    .items_center()
                    .justify_center()
                    .p_6()
                    .child(panel),
            )
    }

    fn showing(&self, form: &Rc<Form>) -> bool {
        self.form
            .with_untracked(|current| current.as_ref().is_some_and(|now| Rc::ptr_eq(now, form)))
    }
}

#[cfg(windows)]
fn write(state: &AppState, payload: Payload) -> Result<Receipt, AppError> {
    payload.write(state, windows::stage, windows::transfer)
}

#[cfg(not(windows))]
fn write(state: &AppState, payload: Payload) -> Result<Receipt, AppError> {
    payload.write(
        state,
        |_| Ok(()),
        |_| {
            Err(AppError::capability_unavailable(
                "no checked clipboard writer",
            ))
        },
    )
}
