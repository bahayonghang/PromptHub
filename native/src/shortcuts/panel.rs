use std::rc::Rc;

use nsh_core::{
    Checked, LiveRegion,
    element::{Composition, after_render},
    platform::Os,
    prelude::*,
};
use prompthub_core::services::window::{MAX_SHORTCUTS, ShortcutMode};

use super::{Action, Bindings, Feedback, Plan, plan::Binding, words::Words};
use crate::{
    controls::{Panel, action, field, focus_ref, remember_focus},
    design::Palette,
    preferences::{index::Item, row},
    workbench::rail::Icon,
};

#[derive(Clone, Copy)]
struct Draft {
    editing: Signal<Option<usize>>,
    action: Signal<Action>,
    mode: Signal<ShortcutMode>,
    keys: Signal<String>,
    target: ElementRef,
    submit_button: ElementRef,
}

impl Draft {
    fn reset(self) {
        // A save can complete after the user has left this section.
        self.editing.try_set(None);
        self.keys.try_set(String::new());
    }

    fn clear(self) {
        self.reset();
        after_render(move || self.submit_button.focus());
    }

    fn edit(self, index: usize, row: Binding) {
        batch(|| {
            self.action.set(row.action);
            self.mode.set(row.mode);
            self.keys.set(row.stroke.to_string());
            self.editing.set(Some(index));
        });
        after_render(move || self.target.focus());
    }

    fn submit(self, bindings: &Rc<Bindings>, owner: Owner) {
        let next = self.keys.with_untracked(|raw| {
            Binding::parse(self.action.get_untracked(), self.mode.get_untracked(), raw)
        });
        let plan = next.and_then(|row| {
            let mut rows = bindings.active.get_untracked().bindings().to_vec();
            if let Some(index) = self.editing.get_untracked() {
                rows[index] = row;
            } else {
                rows.push(row);
            }
            Plan::new(rows)
        });
        bindings.apply(owner, plan, move || self.clear());
    }
}

pub fn section(
    panel: Panel,
    bindings: Rc<Bindings>,
    focused: Signal<bool>,
    composing: Signal<bool>,
    cancel: Signal<()>,
) -> AnyElement {
    let draft = Draft {
        editing: signal(None),
        action: signal(Action::Show),
        mode: signal(ShortcutMode::Local),
        keys: signal(String::new()),
        target: element_ref(),
        submit_button: focus_ref(),
    };
    remember_focus(draft.target);
    draft.target.on_focus_in(move || focused.set(true));
    draft.target.on_focus_out(move || focused.set(false));
    let active = bindings.active;
    let last = bindings.last;
    let feedback = bindings.feedback;
    let busy = computed(move || feedback.get() == Feedback::Applying);
    // Escape moves focus back to prompt lookup, unlike the inline Cancel button.
    effect(move || {
        cancel.get();
        if !busy.get_untracked()
            && (draft.editing.get_untracked().is_some()
                || !draft.keys.with_untracked(String::is_empty))
        {
            draft.reset();
            feedback.set(Feedback::Idle);
        }
    });
    let full = computed(move || active.with(|plan| plan.bindings().len() >= MAX_SHORTCUTS));
    let owner = panel.owner;
    dynamic(move || {
        let w = Words::for_tag(panel.language.get());
        let colors = panel.design.get().colors;
        let submit = bindings.clone();
        let list = bindings.clone();
        let t = crate::preferences::index::CopyText::for_tag(panel.language.get());
        let group =
            |title, hint, controls| row(panel.design, Icon::Keyboard, title, hint, controls);
        view()
            .flex_col()
            .flex_none()
            .gap_3()
            .child(group(
                w.action,
                t.action_hint,
                choices(
                    (Item::Action, w.action),
                    draft.action,
                    [Action::Show, Action::NewPrompt, Action::Dashboard],
                    move |value| w.name(value),
                    colors,
                    busy,
                ),
            ))
            .child(group(
                w.scope,
                w.hint,
                choices(
                    (Item::Scope, w.scope),
                    draft.mode,
                    [ShortcutMode::Local, ShortcutMode::Global],
                    move |value| w.mode(value),
                    colors,
                    busy,
                ),
            ))
            .child(group(
                w.accelerator,
                t.key_hint,
                flow()
                    .child(
                        field(w.accelerator, draft.keys, colors)
                            .test_id("shortcut-keys")
                            .element_ref(&Item::Keys.bind(draft.target))
                            .on_composition_change(move |event: &Composition| {
                                composing.set(event.composing)
                            })
                            .on_blur(move || composing.set(false))
                            .placeholder(if cfg!(target_os = "macos") {
                                "Cmd+Shift+K".to_owned()
                            } else {
                                "Ctrl+Shift+K".to_owned()
                            })
                            .placeholder_color(rgb(colors.muted))
                            .w(px(216.))
                            .max_w_full()
                            .disabled(move || busy.get()),
                    )
                    .child(dynamic(move || {
                        let editing = draft.editing.get().is_some();
                        let caption = if editing { w.save } else { w.add };
                        let submit = submit.clone();
                        let button = action(caption, caption, colors, move || {
                            if !composing.get_untracked() {
                                draft.submit(&submit, owner);
                            }
                        })
                        .element_ref(&draft.submit_button)
                        .disabled(move || busy.get() || (!editing && full.get()));
                        if !editing {
                            return flow().child(button);
                        }
                        flow().child(button).child(
                            action(w.cancel, w.cancel, colors, move || {
                                draft.clear();
                                feedback.set(Feedback::Idle);
                            })
                            .disabled(move || busy.get()),
                        )
                    })),
            ))
            .child(dynamic(move || {
                let message = match feedback.get() {
                    Feedback::Idle => return None,
                    Feedback::Applying => w.pending.to_owned(),
                    Feedback::Applied => w.applied.to_owned(),
                    Feedback::Failed(code) => w.failure(code),
                };
                Some(status(message))
            }))
            .child(dynamic(move || {
                (full.get() && draft.editing.get().is_none()).then(|| status(w.limit.to_owned()))
            }))
            .child(dynamic(move || {
                last.get()
                    .map(|command| status(format!("{}: {}", w.triggered, w.name(command))))
            }))
            .child(dynamic(move || {
                let plan = active.get();
                let count = plan.bindings().len();
                let title = format!("{}: {count}/{MAX_SHORTCUTS}", w.active);
                let mut rows = view().flex_col().gap_2().child(
                    view()
                        .element_ref(&Item::Active.target())
                        .accessible(true)
                        .label(title.clone())
                        .role(AccessibilityRole::Header)
                        .focusable(true)
                        .focus_visible(|s| s.outline(px(2.)).outline_color(rgb(colors.focus())))
                        .child(text(title).font_weight(FontWeight::SEMIBOLD).tabular_nums()),
                );
                for (index, &row) in plan.bindings().iter().enumerate() {
                    let name = format!(
                        "{} · {} · {}",
                        row.stroke.label(
                            if cfg!(target_os = "macos") {
                                Os::MacOs
                            } else {
                                Os::Windows
                            },
                            false,
                        ),
                        w.name(row.action),
                        w.mode(row.mode)
                    );
                    let remove = list.clone();
                    let disabled = move || busy.get() || draft.editing.get().is_some();
                    rows = rows.child(
                        flow()
                            .child(text(name.clone()))
                            .child(
                                action(w.edit, format!("{}: {name}", w.edit), colors, move || {
                                    feedback.set(Feedback::Idle);
                                    draft.edit(index, row);
                                })
                                .disabled(disabled),
                            )
                            .child(
                                action(
                                    w.remove,
                                    format!("{}: {name}", w.remove),
                                    colors,
                                    move || {
                                        let mut rows = active.get_untracked().bindings().to_vec();
                                        rows.remove(index);
                                        remove.apply(owner, Plan::new(rows), move || {
                                            after_render(move || draft.submit_button.focus());
                                        });
                                    },
                                )
                                .disabled(disabled),
                            ),
                    );
                }
                rows
            }))
    })
    .into_element()
}

fn flow() -> View {
    view().flex_row().flex_wrap().items_center().gap_2()
}

fn status(message: String) -> impl IntoElement {
    text(message)
        .role(AccessibilityRole::Status)
        .accessibility_live_region(|| LiveRegion::Polite)
}

fn choices<T: Copy + Eq + 'static>(
    (item, title): (Item, &'static str),
    selected: Signal<T>,
    values: impl IntoIterator<Item = T>,
    label: impl Fn(T) -> &'static str + 'static,
    colors: Palette,
    busy: Memo<bool>,
) -> View {
    let mut targets = Vec::new();
    let controls = flow().children(values.into_iter().map(|value| {
        let target = focus_ref();
        targets.push((value, target));
        let name = label(value);
        let chosen = move || selected.get() == value;
        action(name, format!("{title}: {name}"), colors, move || {
            selected.set(value)
        })
        .element_ref(&target)
        .disabled(move || busy.get())
        .accessibility_state(move || AccessibilityState {
            pressed: Some(if chosen() {
                Checked::True
            } else {
                Checked::False
            }),
            disabled: busy.get(),
            ..Default::default()
        })
        .map(|button| crate::workbench::rail::marked(button, chosen, colors))
    }));
    item.resolve(move |hit| {
        Ok(targets
            .iter()
            .find(|(v, _)| label(*v) == hit.detail)
            .or_else(|| targets.iter().find(|(v, _)| selected.get() == *v))
            .expect("active shortcut choice")
            .1)
    });
    controls
}
