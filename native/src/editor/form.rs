pub(super) mod history;
mod metadata;
mod playground;
mod references;
mod variables;

use super::{
    Action, Editor, Intent, Layer, Screen, Session, Status, Words, session::Draft, words::Labels,
};
use crate::{
    controls::{action, choice_feedback, dialog_button, focus_ref, text_input},
    design::Design,
};
use nsh_core::{
    Checked,
    element::{Composition, after_render, on_key_with},
    keymap::{Key, Keystroke},
    prelude::*,
};
use prompthub_core::{error::AppError, models::PromptMessage, state::AppState};
use prompthub_native::routes::modal_keys;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Definition,
    Variables,
    Metadata,
    Playground,
    Media,
    References,
    Preview,
    History,
}

#[derive(Clone, Copy)]
pub(super) struct Form {
    draft: Draft,
    status: Signal<Status>,
    layer: Signal<Layer>,
    exposed: Memo<bool>,
    chat: Signal<bool>,
    focus_message: Stored<Option<usize>>,
    composing: Signal<bool>,
    screen: Signal<Screen>,
    serial: u64,
    page: Signal<Page>,
    pub(super) scroll: ElementRef,
    pub(super) offset: Stored<f32>,
    design: Memo<Design>,
    w: &'static Words,
    l: &'static Labels,
}

const CODE_FONT: &str = "Consolas, Menlo, monospace";

fn row() -> View {
    view()
        .min_w(px(0.))
        .flex_row()
        .items_center()
        .flex_wrap()
        .gap_2()
}
fn column() -> View {
    view().min_w(px(0.)).flex_col().gap_3()
}
fn label(caption: impl Into<SharedString>) -> Text {
    text(caption.into()).font_weight(FontWeight::SEMIBOLD)
}

impl Form {
    pub(super) fn new(
        session: &Session,
        design: Memo<Design>,
        composing: Signal<bool>,
        serial: u64,
        w: &'static Words,
        l: &'static Labels,
        exposed: Memo<bool>,
    ) -> Self {
        Self {
            draft: session.draft,
            status: session.status,
            layer: session.layer,
            exposed,
            chat: session.chat,
            focus_message: stored(None),
            screen: session.screen,
            composing,
            serial,
            design,
            w,
            l,
            page: signal(Page::Definition),
            scroll: element_ref(),
            offset: stored(0.),
        }
    }

    // Two columns while both retain a useful reading width, one otherwise.
    // Size through bindings so a zoom change never replaces a focused node.
    fn lane(self) -> View {
        column()
            .flex_auto()
            .w(move || px(320. * self.design.get().scale))
            .max_w_full()
    }

    fn live(self) -> bool {
        self.screen.get_untracked() == Screen::Form(self.serial)
            && self.exposed.get_untracked()
            && !self.status.get_untracked().frozen()
    }

    fn button(
        self,
        id: &str,
        caption: impl Into<SharedString>,
        press: impl Fn() + 'static,
    ) -> View {
        let caption = caption.into();
        action(caption.clone(), caption, self.design, move || {
            if self.live() && !self.composing.get_untracked() {
                press();
            }
        })
        .test_id(id)
        .disabled(move || self.status.get().frozen())
    }

    pub(super) fn navigation(
        self,
        editor: Rc<Editor>,
        id: &str,
        caption: impl Into<SharedString>,
        intent: Intent,
    ) -> View {
        let origin = focus_ref();
        let owner = Owner::current();
        let pending = signal(false);
        effect(move || {
            if pending.get() && self.layer.get() == Layer::None && !self.status.get().writing() {
                pending.set(false);
                after_render(move || origin.focus());
            }
        });
        dialog_button(caption, self.design, false, move || {
            if self.live() && !self.composing.get_untracked() {
                editor.act(Action::Go(intent.clone()));
                if owner.is_live() && self.layer.get_untracked() != Layer::None {
                    pending.set(true);
                }
            }
        })
        .test_id(id)
        .element_ref(&origin)
        .max_w_full()
        .disabled(move || self.status.get().frozen())
    }

    fn choice(
        self,
        id: &str,
        caption: impl Into<SharedString>,
        selected: impl Fn() -> bool + 'static,
        press: impl Fn() + 'static,
    ) -> View {
        self.option(id, caption, AccessibilityRole::Button, selected, press)
    }

    fn option(
        self,
        id: &str,
        caption: impl Into<SharedString>,
        role: AccessibilityRole,
        selected: impl Fn() -> bool + 'static,
        press: impl Fn() + 'static,
    ) -> View {
        let caption = caption.into();
        let selected = computed(selected);
        let tab = role == AccessibilityRole::Tab;
        let design = self.design;
        view()
            .test_id(id)
            .element_ref(&focus_ref())
            .accessible(true)
            .focusable(true)
            .role(role)
            .label(caption.clone())
            .accessibility_state(move || {
                let current = selected.get();
                AccessibilityState {
                    selected: tab && current,
                    pressed: (!tab).then_some(if current {
                        Checked::True
                    } else {
                        Checked::False
                    }),
                    ..Default::default()
                }
            })
            .disabled(move || self.status.get().frozen())
            .on_press(move || {
                if self.live() && !self.composing.get_untracked() {
                    press();
                }
            })
            .items_center()
            .justify_center()
            .max_w_full()
            .px_2()
            .py_2()
            .rounded(px(6.))
            .bg(move || {
                let c = design.get().colors;
                rgb(if selected.get() {
                    c.rail
                } else if tab {
                    c.sheet
                } else {
                    c.control()
                })
            })
            .map(|tab| choice_feedback(tab, design))
            .hover(|s| s.aria_pressed(|s| s.bg(move || rgb(design.get().colors.rail))))
            .child(
                text(caption)
                    .max_w_full()
                    .text_center()
                    .text_color(move || rgb(design.get().colors.ink))
                    .style_when(selected, |s| {
                        s.text_color(move || rgb(design.get().colors.accent))
                            .underline()
                    }),
            )
    }

    fn tabs<T: Copy + Eq + 'static, const N: usize>(
        self,
        list: View,
        entries: [(&'static str, &'static str, T); N],
        current: Signal<T>,
        panel: ElementRef,
        busy: impl Fn() -> bool + Copy + 'static,
        select: impl Fn(T) + Copy + 'static,
    ) -> View {
        let stops = stored(entries.map(|(_, _, page)| (page, focus_ref())));
        let disabled = move || self.status.get().frozen() || busy();
        let activate = move |index: usize| {
            if self.live() && !self.composing.get_untracked() && !busy() {
                let (page, target) = stops.with(|items| items[index]);
                if current.get_untracked() != page {
                    select(page);
                }
                after_render(move || target.focus());
            }
        };
        let mut list = list.role(AccessibilityRole::Tablist);
        for (i, (id, name, page)) in entries.into_iter().enumerate() {
            let keys = [
                Key::Left,
                Key::Right,
                Key::Up,
                Key::Down,
                Key::Home,
                Key::End,
            ];
            list = list.child(
                self.option(
                    id,
                    name,
                    AccessibilityRole::Tab,
                    move || current.get() == page,
                    move || activate(i),
                )
                .disabled(disabled)
                .element_ref(&stops.with(|items| items[i].1))
                .accessibility_controls(panel)
                .capture_keys(KeyCapture::keys(keys.into_iter().map(|key| Keystroke {
                    key,
                    modifiers: Default::default(),
                })))
                .on_key_down(move |event: &KeyEvent| {
                    if event.default_prevented && !event.is_composing {
                        match event.key.as_str() {
                            "ArrowLeft" | "ArrowUp" => activate((i + N - 1) % N),
                            "ArrowRight" | "ArrowDown" => activate((i + 1) % N),
                            "Home" => activate(0),
                            "End" => activate(N - 1),
                            _ => {}
                        }
                    }
                }),
            );
        }
        list
    }

    fn input(
        self,
        id: &str,
        caption: impl Into<SharedString>,
        value: impl IntoReactive<String>,
        height: f32,
        change: impl Fn(&str) + 'static,
    ) -> View {
        let name = caption.into();
        let target = element_ref();
        crate::controls::remember_focus(target);
        let active = signal(false);
        let mut input = text_input(name.clone(), self.design)
            .value(value)
            .test_id(id)
            .element_ref(&target)
            .readonly(move || self.status.get().frozen())
            .on_change(move |input: &str| {
                // A late blur/IME event cannot refill a revoked, replaced or unmounted row.
                if self.live() && target.node().is_some() {
                    change(input);
                }
            })
            .on_composition_change(move |event: &Composition| self.composing.set(event.composing))
            .on_focus(move || active.set(true))
            .on_blur(move || {
                active.set(false);
                self.composing.set(false);
            });
        if height > 0. {
            input = input
                .multiline(true)
                .h(move || px(height * self.design.get().scale));
            effect(move || {
                if active.get() && self.exposed.get() && !self.composing.get() {
                    on_key_with("tab", modal_keys(), move |_| target.focus_past(None, true));
                    on_key_with("shift+tab", modal_keys(), move |_| {
                        target.focus_past(None, false)
                    });
                }
            });
        }
        if id == "editor-title" {
            after_render(move || target.focus());
            effect(move || {
                if self.status.get() == Status::RequiredTitle {
                    after_render(move || target.focus());
                }
            });
        } else if id == "editor-body" || id.starts_with("editor-message-") {
            input = input.text_size(px(16.));
            let index = id
                .strip_prefix("editor-message-")
                .and_then(|s| s.parse::<usize>().ok());
            if index.is_some() && self.focus_message.get() == index {
                self.focus_message.replace(None);
                after_render(move || target.focus());
            }
            effect(move || {
                if self.status.get() == Status::RequiredBody
                    && self.draft.messages.with_untracked(|rows| {
                        rows.iter().position(|m| m.content.trim().is_empty())
                    }) == index
                {
                    after_render(move || target.focus());
                }
            });
        }
        if matches!(
            id,
            "play-parameters" | "sets-inputs" | "sets-annotations" | "sets-json"
        ) {
            input = input.font_family(CODE_FONT);
        }
        let field = view().gap_2().min_w(px(0.)).child(label(name));
        if id == "editor-title" {
            field.flex_row().items_center().child(input.flex_1())
        } else {
            field.flex_col().child(input)
        }
    }

    pub(super) fn field(
        self,
        id: &str,
        label: &'static str,
        value: Signal<String>,
        height: f32,
    ) -> View {
        self.input(id, label, value, height, move |s| value.set(s.to_owned()))
    }

    pub(super) fn fields(self, editor: Rc<Editor>, utilities: View) -> View {
        let l = self.l;
        let history = history::HistoryWords::for_tag(editor.panel.language.get());
        let selected = signal(None);
        let pages = [
            ("editor-definition", l.definition, Page::Definition),
            ("editor-variables", l.variables, Page::Variables),
            ("editor-metadata", l.metadata, Page::Metadata),
            ("editor-media", l.media, Page::Media),
            ("editor-references", l.references, Page::References),
            ("editor-preview", l.preview, Page::Preview),
            ("editor-history", history.history, Page::History),
            (
                "editor-playground",
                playground::Words::for_tag(editor.panel.language.get()).title,
                Page::Playground,
            ),
        ];
        let content = element_ref();
        let tabs = self.tabs(
            view().flex_col().gap_1(),
            pages,
            self.page,
            content,
            || false,
            move |page| self.page.set(page),
        );
        effect(move || match self.status.get() {
            Status::RequiredBody => self.page.set(Page::Definition),
            Status::RequiredVariable => self.page.set(Page::Variables),
            _ => {}
        });
        // Keep the adapter's text editor (selection, caret, undo and viewport)
        // alive. Auxiliary panes own their reads only while selected.
        let draft = scroll()
            .test_id("editor-draft-scroll")
            .flex_1()
            .min_h(px(0.))
            .style_when(move || self.page.get() != Page::Definition, |s| s.hidden())
            .child(self.definition(editor.clone()).flex_none().p_1());
        let pane = dynamic(move || {
            editor.authorization.get();
            let drafts = playground::Drafts::new();
            let editor = editor.clone();
            dynamic(move || {
                let pane = match self.page.get() {
                    Page::Definition => return None,
                    Page::Variables => self.variables(),
                    Page::Metadata => self.metadata(editor.clone()),
                    Page::Playground => self.playground(editor.clone(), drafts),
                    Page::Media => self.media(editor.clone()),
                    Page::References => self.references(editor.clone()),
                    Page::Preview => self.preview(editor.clone()),
                    Page::History => self.history(editor.clone(), history, selected),
                };
                self.offset.replace(0.);
                Some(
                    scroll()
                        .test_id("editor-scroll")
                        .element_ref(&self.scroll)
                        .on_scroll(move |event: &ScrollEvent| {
                            self.offset.replace(event.offset.y.0);
                        })
                        .min_h(px(0.))
                        .flex_1()
                        .child(pane.flex_none().p_1()),
                )
            })
        });
        view()
            .flex_row()
            .min_h(px(0.))
            .flex_1()
            .gap_3()
            .child(
                scroll()
                    .test_id("editor-navigation")
                    .flex_none()
                    .w(move || px((152. * self.design.get().scale).clamp(144., 208.)))
                    .child(column().flex_none().p_1().child(tabs).child(utilities)),
            )
            .child(
                view()
                    .role(AccessibilityRole::TabPanel)
                    .element_ref(&content)
                    .flex_1()
                    .min_w(px(0.))
                    .flex_col()
                    .border_l_1()
                    .border_color(move || rgb(self.design.get().colors.line))
                    .pl_3()
                    .child(draft)
                    .child(pane),
            )
    }

    fn definition(self, editor: Rc<Editor>) -> View {
        let mode = editor.mode;
        let mut controls = row();
        for (chat, id, name) in [
            (false, "editor-mode-text", self.l.text_mode),
            (true, "editor-mode-chat", self.l.chat_mode),
        ] {
            let editor = editor.clone();
            controls = controls.child(
                self.choice(
                    id,
                    name,
                    move || self.chat.get() == chat,
                    move || editor.choose_mode(chat),
                )
                .disabled(move || self.status.get().writing() || mode.writing.get()),
            );
        }
        column()
            .child(controls)
            .child(dynamic(move || {
                mode.failed.get().then(|| text(self.l.mode_failed))
            }))
            .child(dynamic(move || {
                if self.chat.get() {
                    self.chat_rows()
                } else {
                    column()
                        .child(self.field("editor-system", self.w.system, self.draft.system, 80.))
                        .child(self.field("editor-body", self.w.body, self.draft.body, 180.))
                }
            }))
    }

    fn chat_rows(self) -> View {
        let roles = [
            ("system", self.l.system_role),
            ("user", self.l.user_role),
            ("assistant", self.l.assistant),
        ];
        let messages = self.draft.messages;
        let length = computed(move || messages.with(Vec::len));
        let rows = dynamic(move || {
            let mut body = column();
            let len = length.get();
            for index in 0..len {
                let mut roles_bar = row();
                for (role, name) in roles {
                    roles_bar = roles_bar.child(self.choice(
                        &format!("editor-role-{index}-{role}"),
                        name,
                        move || messages.with(|v| v.get(index).is_some_and(|m| m.role == role)),
                        move || messages.update(|v| v[index].role = role.into()),
                    ));
                }
                let mut controls = row();
                for (dir, name, to) in [
                    ("up", self.l.up, index.checked_sub(1)),
                    ("down", self.l.down, (index + 1 < len).then_some(index + 1)),
                ] {
                    if let Some(to) = to {
                        controls = controls.child(
                            self.button(&format!("editor-{dir}-{index}"), name, move || {
                                messages.update(|v| v.swap(index, to))
                            })
                            .label(format!("{name} {}", index + 1)),
                        );
                    }
                }
                if len > 1 {
                    controls = controls.child(
                        self.button(
                            &format!("editor-remove-message-{index}"),
                            self.l.remove,
                            move || {
                                self.focus_message.replace(Some(index.min(len - 2)));
                                messages.update(|v| {
                                    v.remove(index);
                                })
                            },
                        )
                        .label(format!("{} {}", self.l.remove, index + 1)),
                    );
                }
                let content = self.input(
                    &format!("editor-message-{index}"),
                    format!("{} {}", self.l.chat_mode, index + 1),
                    move || {
                        messages.with(|rows| {
                            rows.get(index)
                                .map(|m| m.content.clone())
                                .unwrap_or_default()
                        })
                    },
                    if len == 1 { 180. } else { 96. },
                    move |s| {
                        messages.update(|rows| {
                            if let Some(m) = rows.get_mut(index) {
                                m.content = s.into();
                            }
                        })
                    },
                );
                let toolbar = row().justify_between().child(roles_bar).child(controls);
                body = body.child(view().flex_col().gap_2().child(toolbar).child(content));
            }
            body
        });
        let mut add = row().child(label(self.l.add_message));
        for (role, name) in roles {
            add = add.child(
                self.button(
                    &format!("editor-add-{role}"),
                    format!("+ {name}"),
                    move || {
                        messages.update(|v| {
                            self.focus_message.replace(Some(v.len()));
                            v.push(PromptMessage {
                                role: role.into(),
                                content: String::new(),
                            })
                        })
                    },
                )
                .label(format!("{}: {name}", self.l.add_message)),
            );
        }
        column().child(rows).child(add)
    }

    // The window waits for submitted work even if the pane is disposed.
    // Only the original pane and authorization may receive its result.
    fn run<T: Send + 'static>(
        self,
        editor: &Editor,
        work: impl FnOnce(&AppState) -> Result<T, AppError> + Send + 'static,
        finish: impl FnOnce(Result<T, AppError>) + 'static,
    ) {
        let state = editor.panel.state.clone();
        let Some(access) = editor.authorization.get_untracked() else {
            return finish(Err(AppError::unauthorized("access changed")));
        };
        let worker = state.clone();
        let task = blocking(move || {
            if worker.authorization_snapshot()? != access {
                return Err(AppError::unauthorized("access changed"));
            }
            work(&worker)
        });
        let pane = Owner::current();
        editor.panel.submit(async move {
            let result = task
                .await
                .unwrap_or_else(|_| Err(AppError::internal("editor worker stopped")));
            if pane.is_live() && self.screen.get_untracked() == Screen::Form(self.serial) {
                pane.run(|| {
                    batch(|| {
                        let _ = state.publish_if_current(access, || finish(result));
                    });
                });
            }
        });
    }
}
