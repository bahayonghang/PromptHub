pub(super) mod history;
mod metadata;
mod playground;
mod references;
mod variables;

use super::{
    Action, Editor, Intent, Layer, Screen, Session, Status, Words, session::Draft, words::Labels,
};
use crate::{
    controls::{
        InputSizing, bind_multiline_tab_traversal, choice_feedback, dialog_button, focus_ref,
        text_input,
    },
    design::Design,
    workbench::rail,
};
use nsh_core::{
    Checked,
    element::{Composition, after_render},
    keymap::{Key, Keystroke},
    prelude::*,
};
use prompthub_core::{error::AppError, models::PromptMessage, state::AppState};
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
    system_expanded: Signal<bool>,
    focus_system: Stored<bool>,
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

#[derive(Clone, Copy)]
struct RailTab {
    id: &'static str,
    name: &'static str,
    page: Page,
    icon: rail::Icon,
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
        let system_expanded = signal(!session.draft.system.with_untracked(String::is_empty));
        let was_non_empty = stored(!session.draft.system.with_untracked(String::is_empty));
        let system = session.draft.system;
        effect(move || {
            let non_empty = !system.with(String::is_empty);
            if non_empty && !was_non_empty.replace(true) {
                system_expanded.set(true);
            } else if !non_empty {
                was_non_empty.replace(false);
            }
        });
        Self {
            draft: session.draft,
            status: session.status,
            layer: session.layer,
            exposed,
            chat: session.chat,
            system_expanded,
            focus_system: stored(false),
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

    pub(super) fn quiet_action(
        self,
        id: &str,
        caption: impl Into<SharedString>,
        danger: bool,
        press: impl Fn() + 'static,
    ) -> View {
        let caption = caption.into();
        let design = self.design;
        view()
            .test_id(id)
            .element_ref(&focus_ref())
            .accessible(true)
            .focusable(true)
            .role(AccessibilityRole::Button)
            .label(caption.clone())
            .disabled(move || self.status.get().frozen())
            .on_press(move || {
                if self.live() && !self.composing.get_untracked() {
                    press();
                }
            })
            .flex_none()
            .items_center()
            .justify_center()
            .min_h(px(32.))
            .px_2()
            .py_1()
            .rounded(px(6.))
            .map(|item| choice_feedback(item, design))
            .border_color(move || rgb(design.get().colors.edge()))
            .hover(|s| s.border_color(move || rgb(design.get().colors.edge())))
            .child(
                text(caption)
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || {
                        let c = design.get().colors;
                        rgb(if danger { c.danger() } else { c.ink })
                    }),
            )
    }

    fn button(
        self,
        id: &str,
        caption: impl Into<SharedString>,
        press: impl Fn() + 'static,
    ) -> View {
        let caption = caption.into();
        let design = self.design;
        view()
            .test_id(id)
            .element_ref(&focus_ref())
            .accessible(true)
            .focusable(true)
            .role(AccessibilityRole::Button)
            .label(caption.clone())
            .disabled(move || self.status.get().frozen())
            .disabled_style(|s| {
                s.bg(move || {
                    let c = design.get().colors;
                    rgb(if c.high_contrast() { c.sheet } else { c.well() })
                })
            })
            .on_press(move || {
                if self.live() && !self.composing.get_untracked() {
                    press();
                }
            })
            .flex_none()
            .items_center()
            .justify_center()
            .min_h(px(32.))
            .max_w_full()
            .px_3()
            .py_1()
            .rounded(px(6.))
            .bg(move || {
                let c = design.get().colors;
                rgb(if c.high_contrast() {
                    c.sheet
                } else {
                    c.control()
                })
            })
            .map(|item| choice_feedback(item, design))
            .border_color(move || {
                let c = design.get().colors;
                rgb(if c.high_contrast() { c.edge() } else { c.line })
            })
            .hover(|s| {
                s.border_color(move || {
                    let c = design.get().colors;
                    rgb(if c.high_contrast() { c.edge() } else { c.line })
                })
            })
            .child(
                text(caption)
                    .text_sm()
                    .max_w_full()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || rgb(design.get().colors.ink)),
            )
    }

    pub(super) fn primary_button(
        self,
        id: &str,
        caption: impl Into<SharedString>,
        press: impl Fn() + 'static,
    ) -> View {
        let caption = caption.into();
        let design = self.design;
        view()
            .test_id(id)
            .element_ref(&focus_ref())
            .accessible(true)
            .focusable(true)
            .role(AccessibilityRole::Button)
            .label(caption.clone())
            .disabled(move || self.status.get().frozen())
            .on_press(move || {
                if self.live() && !self.composing.get_untracked() {
                    press();
                }
            })
            .flex_none()
            .items_center()
            .justify_center()
            .min_h(px(32.))
            .max_w_full()
            .px_3()
            .py_1()
            .rounded(px(6.))
            .bg(move || rgb(design.get().colors.focus()))
            .border_1()
            .border_color(move || rgb(design.get().colors.focus()))
            .text_color(move || rgb(design.get().colors.on_accent()))
            .disabled_style(|s| {
                s.bg(move || {
                    let c = design.get().colors;
                    rgb(if c.high_contrast() { c.sheet } else { c.well() })
                })
                .border_color(move || {
                    let c = design.get().colors;
                    rgb(if c.high_contrast() { c.edge() } else { c.line })
                })
                .text_color(move || {
                    let c = design.get().colors;
                    rgb(if c.high_contrast() {
                        c.ink
                    } else {
                        c.panel_caption(c.muted)
                    })
                })
            })
            .active(|s| {
                s.outline(px(1.))
                    .outline_offset(px(-2.))
                    .outline_color(move || rgb(design.get().colors.on_accent()))
            })
            .focus_visible(|s| {
                s.outline(px(2.))
                    .outline_offset(px(2.))
                    .outline_color(move || rgb(design.get().colors.focus()))
            })
            .child(
                text(caption)
                    .text_sm()
                    .max_w_full()
                    .font_weight(FontWeight::SEMIBOLD),
            )
    }

    pub(super) fn chip_toggle(
        self,
        id: &str,
        caption: impl Into<SharedString>,
        selected: impl Fn() -> bool + 'static,
        press: impl Fn() + 'static,
    ) -> View {
        let caption = caption.into();
        let selected = computed(selected);
        let design = self.design;
        view()
            .test_id(id)
            .element_ref(&focus_ref())
            .accessible(true)
            .focusable(true)
            .role(AccessibilityRole::Button)
            .label(caption.clone())
            .accessibility_state(move || AccessibilityState {
                pressed: Some(if selected.get() {
                    Checked::True
                } else {
                    Checked::False
                }),
                ..Default::default()
            })
            .disabled(move || self.status.get().frozen())
            .on_press(move || {
                if self.live() && !self.composing.get_untracked() {
                    press();
                }
            })
            .relative()
            .flex_none()
            .items_center()
            .justify_center()
            .min_h(px(32.))
            .max_w_full()
            .px_3()
            .py_1()
            .rounded(px(6.))
            .bg(move || {
                let c = design.get().colors;
                rgb(if selected.get() {
                    c.rail
                } else if c.high_contrast() {
                    c.sheet
                } else {
                    c.well()
                })
            })
            .map(|item| choice_feedback(item, design))
            .border_color(move || {
                let c = design.get().colors;
                rgb(if selected.get() {
                    c.focus()
                } else if c.high_contrast() {
                    c.edge()
                } else {
                    c.line
                })
            })
            .hover(|s| {
                s.border_color(move || {
                    let c = design.get().colors;
                    rgb(if selected.get() {
                        c.focus()
                    } else if c.high_contrast() {
                        c.edge()
                    } else {
                        c.line
                    })
                })
                .aria_pressed(|s| s.bg(move || rgb(design.get().colors.rail)))
            })
            .child(
                view()
                    .absolute()
                    .bottom(px(1.))
                    .left(px(8.))
                    .right(px(8.))
                    .h(px(2.))
                    .rounded(px(1.))
                    .style_when(selected, |s| s.bg(move || rgb(design.get().colors.focus()))),
            )
            .child(
                text(caption)
                    .text_sm()
                    .max_w_full()
                    .text_color(move || rgb(design.get().colors.ink))
                    .style_when(selected, |s| s.font_weight(FontWeight::SEMIBOLD)),
            )
    }

    pub(super) fn list_option(
        self,
        id: &str,
        caption: impl Into<SharedString>,
        selected: impl Fn() -> bool + 'static,
        press: impl Fn() + 'static,
    ) -> View {
        let caption = caption.into();
        let selected = computed(selected);
        let design = self.design;
        view()
            .test_id(id)
            .element_ref(&focus_ref())
            .accessible(true)
            .focusable(true)
            .role(AccessibilityRole::Button)
            .label(caption.clone())
            .accessibility_state(move || AccessibilityState {
                pressed: Some(if selected.get() {
                    Checked::True
                } else {
                    Checked::False
                }),
                ..Default::default()
            })
            .disabled(move || self.status.get().frozen())
            .on_press(move || {
                if self.live() && !self.composing.get_untracked() {
                    press();
                }
            })
            .relative()
            .w_full()
            .max_w_full()
            .flex_row()
            .items_center()
            .justify_start()
            .min_h(px(36.))
            .pl_3()
            .pr_3()
            .py_2()
            .rounded(px(6.))
            .bg(move || {
                if selected.get() {
                    rgb(design.get().colors.rail).into()
                } else {
                    AdaptiveColor::TRANSPARENT
                }
            })
            .map(|item| choice_feedback(item, design))
            .hover(|s| s.aria_pressed(|s| s.bg(move || rgb(design.get().colors.rail))))
            .child(
                view()
                    .test_id(&format!("{id}-marker"))
                    .absolute()
                    .left(px(0.))
                    .w(px(3.))
                    .h(px(16.))
                    .rounded(px(2.))
                    .style_when(selected, |s| s.bg(move || rgb(design.get().colors.focus()))),
            )
            .child(
                text(caption)
                    .text_sm()
                    .flex_1()
                    .min_w(px(0.))
                    .max_w_full()
                    .text_color(move || rgb(design.get().colors.ink))
                    .style_when(selected, |s| s.font_weight(FontWeight::SEMIBOLD)),
            )
    }

    pub(super) fn divider(self) -> View {
        view()
            .flex_none()
            .w_full()
            .h(px(1.))
            .bg(move || rgb(self.design.get().colors.line))
    }

    pub(super) fn reading_well(self) -> View {
        let design = self.design;
        view()
            .min_w(px(0.))
            .rounded(px(6.))
            .bg(move || rgb(design.get().colors.sheet))
            .border_1()
            .border_color(move || {
                let c = design.get().colors;
                rgb(if c.high_contrast() { c.edge() } else { c.line })
            })
    }

    pub(super) fn muted_note(self, caption: impl IntoReactive<SharedString>) -> Text {
        let design = self.design;
        text(caption).text_sm().text_color(move || {
            let c = design.get().colors;
            rgb(c.panel_caption(c.muted))
        })
    }

    pub(super) fn scroll_pane(self, child: impl IntoElement) -> Scroll {
        scroll()
            .test_id("editor-scroll")
            .element_ref(&self.scroll)
            .on_scroll(move |event: &ScrollEvent| {
                self.offset.replace(event.offset.y.0);
            })
            .min_h(px(0.))
            .flex_1()
            .child(child)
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

    pub(super) fn header_navigation(
        self,
        editor: Rc<Editor>,
        id: &str,
        caption: &'static str,
        icon: rail::Icon,
        intent: Intent,
    ) -> View {
        let origin = focus_ref();
        let owner = Owner::current();
        let pending = signal(false);
        let design = self.design;
        effect(move || {
            if pending.get() && self.layer.get() == Layer::None && !self.status.get().writing() {
                pending.set(false);
                after_render(move || origin.focus());
            }
        });
        view()
            .test_id(id)
            .element_ref(&origin)
            .accessible(true)
            .focusable(true)
            .role(AccessibilityRole::Button)
            .label(caption)
            .tooltip(rail::tooltip(caption, design))
            .on_press(move |event: &PressEvent| {
                if event.clicks <= 1 && self.live() && !self.composing.get_untracked() {
                    editor.act(Action::Go(intent.clone()));
                    if owner.is_live() && self.layer.get_untracked() != Layer::None {
                        pending.set(true);
                    }
                }
            })
            .flex_none()
            .flex_row()
            .items_center()
            .justify_center()
            .min_h(px(36.))
            .px_3()
            .py_1()
            .gap_2()
            .rounded(px(6.))
            .map(|item| choice_feedback(item, design))
            .border_color(move || rgb(design.get().colors.edge()))
            .hover(|s| s.border_color(move || rgb(design.get().colors.edge())))
            .disabled(move || self.status.get().frozen())
            .child(dynamic(move || icon.small(design.get().colors.ink)))
            .child(
                text(caption)
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(move || rgb(design.get().colors.ink)),
            )
    }

    pub(super) fn rail_utility(
        self,
        editor: Rc<Editor>,
        id: &str,
        caption: &'static str,
        icon: rail::Icon,
        danger: bool,
        intent: Intent,
    ) -> View {
        let origin = focus_ref();
        let owner = Owner::current();
        let pending = signal(false);
        let design = self.design;
        effect(move || {
            if pending.get() && self.layer.get() == Layer::None && !self.status.get().writing() {
                pending.set(false);
                after_render(move || origin.focus());
            }
        });
        let ink = move || {
            let c = design.get().colors;
            if danger { c.danger() } else { c.ink }
        };
        view()
            .test_id(id)
            .element_ref(&origin)
            .accessible(true)
            .focusable(true)
            .role(AccessibilityRole::Button)
            .label(caption)
            .tooltip(rail::tooltip(caption, design))
            .on_press(move |event: &PressEvent| {
                if event.clicks <= 1 && self.live() && !self.composing.get_untracked() {
                    editor.act(Action::Go(intent.clone()));
                    if owner.is_live() && self.layer.get_untracked() != Layer::None {
                        pending.set(true);
                    }
                }
            })
            .flex_none()
            .flex_row()
            .items_center()
            .justify_start()
            .rounded(px(6.))
            .px(px(11.))
            .gap_2()
            .min_h(px(36.))
            .max_w_full()
            .map(|item| choice_feedback(item, design))
            .disabled(move || self.status.get().frozen())
            .child(dynamic(move || icon.draw(ink())))
            .child(
                text(caption)
                    .text_sm()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .text_color(move || rgb(ink()))
                    .style_when(move || danger, |s| s.font_weight(FontWeight::SEMIBOLD)),
            )
    }

    pub(super) fn title_input(self, value: Signal<String>) -> Input {
        let target = element_ref();
        crate::controls::remember_focus(target);
        let design = self.design;
        after_render(move || target.focus());
        effect(move || {
            if self.status.get() == Status::RequiredTitle {
                after_render(move || target.focus());
            }
        });
        text_input(self.w.title, design)
            .test_id("editor-title")
            .element_ref(&target)
            .flex_1()
            .min_w(px(160.))
            .text_base()
            .font_weight(FontWeight::SEMIBOLD)
            .placeholder(self.w.title_placeholder)
            .placeholder_color(move || rgb(design.get().colors.muted))
            .value(value)
            .readonly(move || self.status.get().frozen())
            .on_change(move |input: &str| {
                if self.live() && target.node().is_some() {
                    value.set(input.to_owned());
                }
            })
            .on_composition_change(move |event: &Composition| self.composing.set(event.composing))
            .on_blur(move || self.composing.set(false))
    }

    pub(super) fn segmented_track(self) -> View {
        let design = self.design;
        view()
            .flex_row()
            .flex_wrap()
            .items_center()
            .flex_none()
            .max_w_full()
            .gap_1()
            .p_1()
            .rounded(px(8.))
            .bg(move || {
                let c = design.get().colors;
                rgb(if c.high_contrast() { c.sheet } else { c.well() })
            })
            .border_1()
            .border_color(move || {
                let c = design.get().colors;
                rgb(if c.high_contrast() { c.edge() } else { c.line })
            })
    }

    pub(super) fn segment(
        self,
        id: &str,
        caption: impl Into<SharedString>,
        selected: impl Fn() -> bool + 'static,
        press: impl Fn() + 'static,
    ) -> View {
        let caption = caption.into();
        let selected = computed(selected);
        let design = self.design;
        view()
            .test_id(id)
            .element_ref(&focus_ref())
            .accessible(true)
            .focusable(true)
            .role(AccessibilityRole::Button)
            .label(caption.clone())
            .accessibility_state(move || AccessibilityState {
                pressed: Some(if selected.get() {
                    Checked::True
                } else {
                    Checked::False
                }),
                ..Default::default()
            })
            .disabled(move || self.status.get().frozen())
            .on_press(move || {
                if self.live() && !self.composing.get_untracked() {
                    press();
                }
            })
            .items_center()
            .justify_center()
            .min_h(px(28.))
            .px_3()
            .py_1()
            .rounded(px(6.))
            .bg(move || {
                if selected.get() {
                    rgb(design.get().colors.rail).into()
                } else {
                    AdaptiveColor::TRANSPARENT
                }
            })
            .map(|item| choice_feedback(item, design))
            .border_color(move || {
                let c = design.get().colors;
                if selected.get() && c.high_contrast() {
                    rgb(c.focus()).into()
                } else {
                    AdaptiveColor::TRANSPARENT
                }
            })
            .hover(|s| s.aria_pressed(|s| s.bg(move || rgb(design.get().colors.rail))))
            .child(
                text(caption)
                    .text_sm()
                    .max_w_full()
                    .text_color(move || {
                        let c = design.get().colors;
                        rgb(if selected.get() {
                            c.ink
                        } else {
                            c.panel_caption(c.muted)
                        })
                    })
                    .style_when(selected, |s| s.font_weight(FontWeight::SEMIBOLD)),
            )
    }

    pub(super) fn section_heading(self, caption: impl Into<SharedString>) -> Text {
        let design = self.design;
        text(caption.into())
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(move || {
                let c = design.get().colors;
                rgb(c.panel_caption(c.muted))
            })
    }

    fn nav_rail_tab(
        self,
        tab: RailTab,
        stop: ElementRef,
        panel: ElementRef,
        activate: impl Fn() + 'static,
        on_key: impl Fn(&KeyEvent) + 'static,
    ) -> View {
        let design = self.design;
        let selected = computed(move || self.page.get() == tab.page);
        let keys = [
            Key::Left,
            Key::Right,
            Key::Up,
            Key::Down,
            Key::Home,
            Key::End,
        ];
        view()
            .test_id(tab.id)
            .element_ref(&stop)
            .accessible(true)
            .focusable(true)
            .role(AccessibilityRole::Tab)
            .label(tab.name)
            .tooltip(rail::tooltip(tab.name, design))
            .accessibility_controls(panel)
            .accessibility_state(move || AccessibilityState {
                selected: selected.get(),
                ..Default::default()
            })
            .disabled(move || self.status.get().frozen())
            .on_press(activate)
            .capture_keys(KeyCapture::keys(keys.into_iter().map(|key| Keystroke {
                key,
                modifiers: Default::default(),
            })))
            .on_key_down(on_key)
            .relative()
            .flex_none()
            .flex_row()
            .items_center()
            .justify_start()
            .rounded(px(6.))
            .px(px(11.))
            .gap_2()
            .min_h(px(36.))
            .max_w_full()
            .bg(move || {
                if selected.get() {
                    rgb(design.get().colors.rail).into()
                } else {
                    AdaptiveColor::TRANSPARENT
                }
            })
            .map(|row| choice_feedback(row, design))
            .child(
                view()
                    .test_id(&format!("{}-marker", tab.id))
                    .absolute()
                    .left(px(0.))
                    .w(px(3.))
                    .h(px(16.))
                    .rounded(px(2.))
                    .style_when(selected, |s| s.bg(move || rgb(design.get().colors.focus()))),
            )
            .child(dynamic(move || tab.icon.draw(design.get().colors.ink)))
            .child(
                text(tab.name)
                    .text_sm()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .text_color(move || rgb(design.get().colors.ink)),
            )
    }

    fn editor_rail(self, entries: [RailTab; 8], panel: ElementRef, utilities: AnyElement) -> View {
        let stops = stored(entries.map(|tab| (tab.page, focus_ref())));
        let activate = move |index: usize| {
            if self.live() && !self.composing.get_untracked() {
                let (page, target) = stops.with(|items| items[index]);
                if self.page.get_untracked() != page {
                    self.page.set(page);
                }
                after_render(move || target.focus());
            }
        };
        let total = entries.len();
        let make_row = |index: usize, tab: RailTab| {
            let stop = stops.with(|items| items[index].1);
            self.nav_rail_tab(
                tab,
                stop,
                panel,
                move || activate(index),
                move |event: &KeyEvent| {
                    if event.default_prevented && !event.is_composing {
                        match event.key.as_str() {
                            "ArrowLeft" | "ArrowUp" => activate((index + total - 1) % total),
                            "ArrowRight" | "ArrowDown" => activate((index + 1) % total),
                            "Home" => activate(0),
                            "End" => activate(total - 1),
                            _ => {}
                        }
                    }
                },
            )
        };
        let mut tablist = view()
            .role(AccessibilityRole::Tablist)
            .flex_col()
            .gap_1()
            .p_1()
            .child(
                self.section_heading(self.w.group_authoring)
                    .test_id("editor-group-authoring")
                    .px_3()
                    .pt_1()
                    .pb_1()
                    .truncate(),
            );
        for (i, entry) in entries[..4].iter().copied().enumerate() {
            tablist = tablist.child(make_row(i, entry));
        }
        tablist = tablist
            .child(
                view()
                    .flex_none()
                    .mx_2()
                    .my_1()
                    .h(px(1.))
                    .bg(move || rgb(self.design.get().colors.line)),
            )
            .child(
                self.section_heading(self.w.group_organization)
                    .test_id("editor-group-organization")
                    .px_3()
                    .pt_1()
                    .pb_1()
                    .truncate(),
            );
        for (offset, entry) in entries[4..].iter().copied().enumerate() {
            tablist = tablist.child(make_row(4 + offset, entry));
        }
        view()
            .test_id("editor-navigation")
            .flex_col()
            .flex_none()
            .min_h(px(0.))
            .w(move || px((172. * self.design.get().scale).clamp(156., 212.)))
            .child(scroll().flex_1().min_h(px(0.)).child(tablist.flex_none()))
            .child(utilities)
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
        let design = self.design;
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
            let selected = computed(move || current.get() == page);
            list = list.child(
                view()
                    .test_id(id)
                    .element_ref(&stops.with(|items| items[i].1))
                    .accessible(true)
                    .focusable(true)
                    .role(AccessibilityRole::Tab)
                    .label(name)
                    .accessibility_controls(panel)
                    .accessibility_state(move || AccessibilityState {
                        selected: selected.get(),
                        ..Default::default()
                    })
                    .disabled(disabled)
                    .on_press(move || activate(i))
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
                    })
                    .relative()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .min_h(px(34.))
                    .max_w_full()
                    .px_3()
                    .py_1()
                    .rounded(px(6.))
                    .bg(move || {
                        if selected.get() {
                            rgb(design.get().colors.rail).into()
                        } else {
                            AdaptiveColor::TRANSPARENT
                        }
                    })
                    .map(|tab| choice_feedback(tab, design))
                    .child(
                        view()
                            .test_id(&format!("{id}-marker"))
                            .absolute()
                            .bottom(px(0.))
                            .left(px(6.))
                            .right(px(6.))
                            .h(px(2.))
                            .rounded(px(1.))
                            .style_when(selected, |s| {
                                s.bg(move || rgb(design.get().colors.focus()))
                            }),
                    )
                    .child(
                        text(name)
                            .text_sm()
                            .max_w_full()
                            .text_color(move || {
                                let c = design.get().colors;
                                rgb(if selected.get() {
                                    c.ink
                                } else {
                                    c.panel_caption(c.muted)
                                })
                            })
                            .style_when(selected, |s| s.font_weight(FontWeight::SEMIBOLD)),
                    ),
            );
        }
        list
    }

    pub(super) fn input_sized(
        self,
        id: &str,
        caption: impl Into<SharedString>,
        value: impl IntoReactive<String>,
        sizing: InputSizing,
        show_label: bool,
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
        if sizing.is_multiline() {
            input = input.multiline(true);
            bind_multiline_tab_traversal(target, active, self.exposed, self.composing);
        }
        match sizing {
            InputSizing::SingleLine => {}
            InputSizing::MultilineFixed(height) => {
                input = input.h(move || px(height * self.design.get().scale));
            }
            InputSizing::MultilineFlex { min_height } => {
                input = input
                    .flex_1()
                    .min_h(move || px(min_height * self.design.get().scale));
            }
        }
        if id == "editor-title" {
            after_render(move || target.focus());
            effect(move || {
                if self.status.get() == Status::RequiredTitle {
                    after_render(move || target.focus());
                }
            });
        } else if id == "editor-system" {
            if self.focus_system.replace(false) {
                after_render(move || target.focus());
            }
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
        if id == "editor-title" {
            let mut field = view().gap_2().min_w(px(0.)).flex_row().items_center();
            if show_label {
                field = field.child(label(name));
            }
            return field.child(input.flex_1());
        }
        let flex = matches!(sizing, InputSizing::MultilineFlex { .. });
        let mut field = view().min_w(px(0.)).flex_col().gap_1();
        if flex {
            field = field.flex_1().min_h(px(0.));
        }
        if show_label {
            field = field.child(label(name).flex_none());
        }
        field.child(input)
    }

    fn input(
        self,
        id: &str,
        caption: impl Into<SharedString>,
        value: impl IntoReactive<String>,
        height: f32,
        change: impl Fn(&str) + 'static,
    ) -> View {
        let sizing = if height > 0. {
            InputSizing::MultilineFixed(height)
        } else {
            InputSizing::SingleLine
        };
        self.input_sized(id, caption, value, sizing, true, change)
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

    pub(super) fn fields(self, editor: Rc<Editor>, utilities: AnyElement) -> View {
        let l = self.l;
        let history = history::HistoryWords::for_tag(editor.panel.language.get());
        let selected = signal(None);
        let pages = [
            RailTab {
                id: "editor-definition",
                name: l.definition,
                page: Page::Definition,
                icon: rail::Icon::Content,
            },
            RailTab {
                id: "editor-preview",
                name: l.preview,
                page: Page::Preview,
                icon: rail::Icon::Preview,
            },
            RailTab {
                id: "editor-variables",
                name: l.variables,
                page: Page::Variables,
                icon: rail::Icon::Variables,
            },
            RailTab {
                id: "editor-playground",
                name: playground::Words::for_tag(editor.panel.language.get()).title,
                page: Page::Playground,
                icon: rail::Icon::Playground,
            },
            RailTab {
                id: "editor-metadata",
                name: l.metadata,
                page: Page::Metadata,
                icon: rail::Icon::Metadata,
            },
            RailTab {
                id: "editor-references",
                name: l.references,
                page: Page::References,
                icon: rail::Icon::References,
            },
            RailTab {
                id: "editor-media",
                name: l.media,
                page: Page::Media,
                icon: rail::Icon::Media,
            },
            RailTab {
                id: "editor-history",
                name: history.history,
                page: Page::History,
                icon: rail::Icon::Backup,
            },
        ];
        let content = element_ref();
        let navigation = self.editor_rail(pages, content, utilities);
        effect(move || match self.status.get() {
            Status::RequiredBody => self.page.set(Page::Definition),
            Status::RequiredVariable => self.page.set(Page::Variables),
            _ => {}
        });
        // Keep the adapter's text editor (selection, caret, undo and viewport)
        // alive without locking Content inside a flex_none scroll wrapper.
        let draft = view()
            .test_id("editor-draft-scroll")
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .style_when(move || self.page.get() != Page::Definition, |s| s.hidden())
            .child(self.definition(editor.clone()));
        let pane = dynamic(move || {
            editor.authorization.get();
            let drafts = playground::Drafts::new();
            let editor = editor.clone();
            dynamic(move || {
                self.offset.replace(0.);
                let page = self.page.get();
                match page {
                    Page::Definition => None,
                    Page::Preview => Some(self.preview(editor.clone()).into_element()),
                    Page::History => Some(
                        self.history(editor.clone(), history, selected)
                            .into_element(),
                    ),
                    Page::Variables => Some(
                        self.scroll_pane(self.variables().flex_none().p_1())
                            .into_element(),
                    ),
                    Page::Metadata => Some(
                        self.scroll_pane(self.metadata(editor.clone()).flex_none().p_1())
                            .into_element(),
                    ),
                    Page::Playground => Some(
                        self.scroll_pane(self.playground(editor.clone(), drafts).flex_none().p_1())
                            .into_element(),
                    ),
                    Page::Media => Some(
                        self.scroll_pane(self.media(editor.clone()).flex_none().p_1())
                            .into_element(),
                    ),
                    Page::References => Some(
                        self.scroll_pane(self.references(editor.clone()).flex_none().p_1())
                            .into_element(),
                    ),
                }
            })
        });
        view()
            .flex_row()
            .min_h(px(0.))
            .flex_1()
            .gap_3()
            .child(navigation)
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

    /// Inline Classification strip slot at the top of Content. Shows current
    /// tags immediately and reserves the container for Target Agents/Models.
    fn classification_strip(self) -> View {
        let tags = self.draft.tags;
        let design = self.design;
        let remove_label = self.l.remove;
        view()
            .test_id("editor-classification-strip")
            .flex_none()
            .child(dynamic(move || {
                let items = tags.get();
                if items.is_empty() {
                    return None;
                }
                let mut strip = view()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .pt_2()
                    .child(dynamic(move || {
                        rail::Icon::AddTags.small(design.get().colors.muted)
                    }));
                for (index, tag) in items.into_iter().enumerate() {
                    let remove_name = format!("{remove_label}: {tag}");
                    let chip = view()
                        .flex_row()
                        .items_center()
                        .gap_1()
                        .pl_2()
                        .pr_1()
                        .py_1()
                        .rounded(px(6.))
                        .bg(move || {
                            let c = design.get().colors;
                            rgb(if c.high_contrast() { c.sheet } else { c.well() })
                        })
                        .border_1()
                        .border_color(move || {
                            let c = design.get().colors;
                            rgb(if c.high_contrast() { c.edge() } else { c.line })
                        })
                        .child(
                            text(tag)
                                .text_xs()
                                .text_color(move || rgb(design.get().colors.ink)),
                        )
                        .child(
                            view()
                                .test_id(&format!("editor-strip-remove-tag-{index}"))
                                .element_ref(&focus_ref())
                                .accessible(true)
                                .focusable(true)
                                .role(AccessibilityRole::Button)
                                .label(remove_name.clone())
                                .tooltip(rail::tooltip(remove_name, design))
                                .size(px(20.))
                                .items_center()
                                .justify_center()
                                .rounded(px(4.))
                                .disabled(move || self.status.get().frozen())
                                .on_press(move || {
                                    if self.live() && !self.composing.get_untracked() {
                                        tags.update(|all| {
                                            if index < all.len() {
                                                all.remove(index);
                                            }
                                        });
                                    }
                                })
                                .map(|btn| choice_feedback(btn, design))
                                .child(dynamic(move || {
                                    rail::Icon::Close.small(design.get().colors.muted)
                                })),
                        );
                    strip = strip.child(chip);
                }
                Some(strip)
            }))
    }

    fn system_section(self) -> View {
        let design = self.design;
        let system = self.draft.system;
        let expanded = self.system_expanded;
        let has_system = computed(move || !system.with(String::is_empty));
        let toggle = view()
            .test_id("editor-system-toggle")
            .element_ref(&focus_ref())
            .accessible(true)
            .focusable(true)
            .role(AccessibilityRole::Button)
            .label(move || {
                SharedString::from(if !expanded.get() && !has_system.get() {
                    self.w.add_system
                } else {
                    self.w.system
                })
            })
            .accessibility_state(move || AccessibilityState {
                expanded: Some(expanded.get()),
                ..Default::default()
            })
            .disabled(move || self.status.get().frozen())
            .on_press(move || {
                if self.live() && !self.composing.get_untracked() {
                    let next = !expanded.get_untracked();
                    if next {
                        self.focus_system.replace(true);
                    }
                    expanded.set(next);
                }
            })
            .self_start()
            .flex_row()
            .items_center()
            .gap_1()
            .min_h(px(32.))
            .px_2()
            .py_1()
            .rounded(px(6.))
            .map(|item| choice_feedback(item, design))
            .child(dynamic(move || {
                let c = design.get().colors;
                let icon = if expanded.get() {
                    rail::Icon::Chevron
                } else if has_system.get() {
                    rail::Icon::ChevronRight
                } else {
                    rail::Icon::Create
                };
                icon.small(if expanded.get() || has_system.get() {
                    c.ink
                } else {
                    c.panel_caption(c.muted)
                })
            }))
            .child(
                text(move || {
                    SharedString::from(if !expanded.get() && !has_system.get() {
                        self.w.add_system
                    } else {
                        self.w.system
                    })
                })
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || {
                    let c = design.get().colors;
                    rgb(if expanded.get() || has_system.get() {
                        c.ink
                    } else {
                        c.panel_caption(c.muted)
                    })
                }),
            );
        view()
            .flex_col()
            .flex_none()
            .gap_1()
            .child(toggle)
            .child(dynamic(move || {
                expanded.get().then(|| {
                    self.input_sized(
                        "editor-system",
                        self.w.system,
                        self.draft.system,
                        InputSizing::MultilineFixed(80.),
                        false,
                        move |s| self.draft.system.set(s.to_owned()),
                    )
                })
            }))
    }

    fn definition(self, editor: Rc<Editor>) -> View {
        let mode = editor.mode;
        let mut mode_track = self.segmented_track().test_id("editor-mode-segmented");
        for (chat, id, name) in [
            (false, "editor-mode-text", self.l.text_mode),
            (true, "editor-mode-chat", self.l.chat_mode),
        ] {
            let editor = editor.clone();
            mode_track = mode_track.child(
                self.segment(
                    id,
                    name,
                    move || self.chat.get() == chat,
                    move || editor.choose_mode(chat),
                )
                .disabled(move || self.status.get().writing() || mode.writing.get()),
            );
        }
        let top_bar = view()
            .flex_col()
            .flex_none()
            .child(row().child(mode_track).child(dynamic(move || {
                mode.failed.get().then(|| {
                    text(self.l.mode_failed).text_xs().text_color(move || {
                        let c = self.design.get().colors;
                        rgb(c.panel_caption(c.muted))
                    })
                })
            })))
            .child(self.classification_strip());
        view()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .gap_3()
            .p_1()
            .child(top_bar)
            .child(dynamic(move || {
                if self.chat.get() {
                    self.chat_rows()
                } else {
                    view()
                        .test_id("editor-text-pane")
                        .flex_col()
                        .flex_1()
                        .min_h(px(0.))
                        .min_w(px(0.))
                        .gap_2()
                        .child(self.system_section())
                        .child(self.input_sized(
                            "editor-body",
                            self.w.body,
                            self.draft.body,
                            InputSizing::MultilineFlex { min_height: 0. },
                            true,
                            move |s| self.draft.body.set(s.to_owned()),
                        ))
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
        let design = self.design;
        let message_card = move |index: usize, len: usize, single: bool| {
            let mut roles_bar = self
                .segmented_track()
                .test_id(&format!("editor-role-group-{index}"));
            for (role, name) in roles {
                roles_bar = roles_bar.child(self.segment(
                    &format!("editor-role-{index}-{role}"),
                    name,
                    move || messages.with(|v| v.get(index).is_some_and(|m| m.role == role)),
                    move || messages.update(|v| v[index].role = role.into()),
                ));
            }
            let mut controls = view().flex_row().items_center().flex_none().gap_1();
            for (dir, name, to) in [
                ("up", self.l.up, index.checked_sub(1)),
                ("down", self.l.down, (index + 1 < len).then_some(index + 1)),
            ] {
                if let Some(to) = to {
                    controls = controls.child(
                        self.quiet_action(
                            &format!("editor-{dir}-{index}"),
                            name,
                            false,
                            move || messages.update(|v| v.swap(index, to)),
                        )
                        .label(format!("{name} {}", index + 1)),
                    );
                }
            }
            if len > 1 {
                controls = controls.child(
                    self.quiet_action(
                        &format!("editor-remove-message-{index}"),
                        self.l.remove,
                        true,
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
            let sizing = if single {
                InputSizing::MultilineFlex { min_height: 120. }
            } else {
                InputSizing::MultilineFixed(144.)
            };
            let content = self.input_sized(
                &format!("editor-message-{index}"),
                format!("{} {}", self.l.chat_mode, index + 1),
                move || {
                    messages.with(|rows| {
                        rows.get(index)
                            .map(|m| m.content.clone())
                            .unwrap_or_default()
                    })
                },
                sizing,
                false,
                move |s| {
                    messages.update(|rows| {
                        if let Some(m) = rows.get_mut(index) {
                            m.content = s.into();
                        }
                    })
                },
            );
            let toolbar = view()
                .min_w(px(0.))
                .flex_none()
                .flex_row()
                .items_center()
                .justify_between()
                .flex_wrap()
                .gap_2()
                .child(roles_bar)
                .child(controls);
            let mut card = view().min_w(px(0.)).flex_col().gap_2();
            if single {
                card = card.flex_1().min_h(px(0.));
            } else {
                card = card.flex_none();
                if index > 0 {
                    card = card
                        .pt_4()
                        .border_t_1()
                        .border_color(move || rgb(design.get().colors.line));
                }
            }
            card.child(toolbar).child(content)
        };
        let rows = dynamic(move || {
            let len = length.get();
            if len == 1 {
                return view()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .min_w(px(0.))
                    .child(message_card(0, 1, true))
                    .into_element();
            }
            let mut list = view().min_w(px(0.)).flex_col().flex_none().gap_4().pr_1();
            for index in 0..len {
                list = list.child(message_card(index, len, false));
            }
            scroll()
                .test_id("editor-chat-scroll")
                .flex_1()
                .min_h(px(0.))
                .child(list)
                .into_element()
        });
        let mut add = view()
            .flex_row()
            .flex_wrap()
            .flex_none()
            .items_center()
            .gap_2()
            .pt_3()
            .border_t_1()
            .border_color(move || rgb(design.get().colors.line))
            .child(self.section_heading(self.l.add_message));
        for (role, name) in roles {
            add = add.child(
                self.quiet_action(
                    &format!("editor-add-{role}"),
                    format!("+ {name}"),
                    false,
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
        view()
            .test_id("editor-chat-pane")
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .min_w(px(0.))
            .gap_3()
            .child(rows)
            .child(add)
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
