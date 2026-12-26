pub(super) mod history;
mod metadata;
mod playground;
mod references;
mod variables;

use super::{Editor, Layer, Screen, Session, Status, Words, session::Draft, words::Labels};
use crate::{
    controls::{action, text_input},
    design::Design,
};
use nsh_core::{
    Checked,
    element::{Composition, after_render, on_key_with},
    prelude::*,
};
use prompthub_core::{error::AppError, models::PromptMessage, state::AppState};
use prompthub_native::routes::modal_keys;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq)]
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
    chat: Signal<bool>,
    composing: Signal<bool>,
    screen: Signal<Screen>,
    serial: u64,
    page: Signal<Page>,
    pub(super) scroll: ElementRef,
    pub(super) offset: Stored<f32>,
    design: Design,
    w: &'static Words,
    l: &'static Labels,
}

fn row() -> View {
    view().flex_row().items_center().flex_wrap().gap_2()
}
fn column() -> View {
    view().flex_col().gap_3()
}
fn label(caption: impl Into<SharedString>) -> Text {
    text(caption.into()).font_weight(FontWeight::SEMIBOLD)
}

impl Form {
    pub(super) fn new(
        session: &Session,
        design: Design,
        composing: Signal<bool>,
        serial: u64,
        w: &'static Words,
        l: &'static Labels,
    ) -> Self {
        Self {
            draft: session.draft,
            status: session.status,
            layer: session.layer,
            chat: session.chat,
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

    fn live(self) -> bool {
        self.screen.get_untracked() == Screen::Form(self.serial)
            && self.layer.get_untracked() == Layer::None
            && !self.status.get_untracked().frozen()
    }

    fn button(
        self,
        id: &str,
        caption: impl Into<SharedString>,
        press: impl Fn() + 'static,
    ) -> View {
        let caption = caption.into();
        action(caption.clone(), caption, self.design.colors, move || {
            if self.live() && !self.composing.get_untracked() {
                press();
            }
        })
        .test_id(id)
        .disabled(move || self.status.get().frozen())
    }

    fn choice(
        self,
        id: &str,
        caption: impl Into<SharedString>,
        selected: impl Fn() -> bool + Copy + 'static,
        press: impl Fn() + 'static,
    ) -> View {
        let caption = caption.into();
        let name = caption.clone();
        action(
            move || {
                if selected() {
                    SharedString::from(format!("● {caption}"))
                } else {
                    caption.clone()
                }
            },
            name,
            self.design.colors,
            move || {
                if self.live() && !self.composing.get_untracked() {
                    press();
                }
            },
        )
        .test_id(id)
        .accessibility_state(move || AccessibilityState {
            pressed: Some(if selected() {
                Checked::True
            } else {
                Checked::False
            }),
            ..Default::default()
        })
        .disabled(move || self.status.get().frozen())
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
        let active = signal(false);
        let mut input = text_input(name.clone(), self.design.colors)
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
            input = input.multiline(true).h(px(height * self.design.scale));
            effect(move || {
                if active.get() && self.layer.get() == Layer::None && !self.composing.get() {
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
        }
        if id == "editor-body" || id.starts_with("editor-message-") {
            let index = id
                .strip_prefix("editor-message-")
                .and_then(|s| s.parse::<usize>().ok());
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
        view()
            .flex_col()
            .gap_1()
            .min_w(px(0.))
            .child(label(name))
            .child(input)
    }

    fn field(self, id: &str, label: &'static str, value: Signal<String>, height: f32) -> View {
        self.input(id, label, value, height, move |s| value.set(s.to_owned()))
    }

    pub(super) fn fields(self, editor: Rc<Editor>) -> View {
        let l = self.l;
        let history = history::HistoryWords::for_tag(editor.panel.language.get());
        let selected = signal(None);
        let mut tabs = row();
        for (id, name, page) in [
            ("definition", l.definition, Page::Definition),
            ("variables", l.variables, Page::Variables),
            ("metadata", l.metadata, Page::Metadata),
            (
                "playground",
                playground::Words::for_tag(editor.panel.language.get()).title,
                Page::Playground,
            ),
            ("media", l.media, Page::Media),
            ("references", l.references, Page::References),
            ("preview", l.preview, Page::Preview),
            ("history", history.history, Page::History),
        ] {
            tabs = tabs.child(
                self.choice(
                    &format!("editor-{id}"),
                    name,
                    move || self.page.get() == page,
                    move || self.page.set(page),
                )
                .border(px(0.)),
            );
        }
        effect(move || match self.status.get() {
            Status::RequiredBody => self.page.set(Page::Definition),
            Status::RequiredVariable => self.page.set(Page::Variables),
            _ => {}
        });
        column()
            .child(self.field("editor-title", self.w.title, self.draft.title, 0.))
            .child(tabs)
            .child(dynamic(move || {
                editor.authorization.get();
                let drafts = playground::Drafts::new();
                let editor = editor.clone();
                dynamic(move || match self.page.get() {
                    Page::Definition => self.definition(editor.clone()),
                    Page::Variables => self.variables(),
                    Page::Metadata => self.metadata(editor.clone()),
                    Page::Playground => self.playground(editor.clone(), drafts),
                    Page::Media => self.media(editor.clone()),
                    Page::References => self.references(editor.clone()),
                    Page::Preview => self.preview(editor.clone()),
                    Page::History => self.history(editor.clone(), history, selected),
                })
            }))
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
                let mut controls = row().child(label((index + 1).to_string()));
                for (role, name) in roles {
                    controls = controls.child(self.choice(
                        &format!("editor-role-{index}-{role}"),
                        name,
                        move || messages.with(|v| v.get(index).is_some_and(|m| m.role == role)),
                        move || messages.update(|v| v[index].role = role.into()),
                    ));
                }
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
                body = body.child(view().flex_col().gap_1().child(controls).child(content));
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
