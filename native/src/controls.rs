use std::{rc::Rc, sync::Arc};

use nsh_core::{element::input, prelude::*};
use prompthub_core::{commands::CommandRuntimeState, models::Settings, state::AppState};

use crate::design::{Design, Palette, Reading};

/// A single command runtime and masked settings snapshot outlive individual panes.
#[derive(Clone)]
pub struct Panel {
    pub host: crate::window::Host,
    pub owner: Owner,
    pub state: Arc<AppState>,
    pub runtime: Arc<CommandRuntimeState>,
    pub data_recovery: bool,
    pub maintenance_busy: Signal<bool>,
    pub saving: Signal<bool>,
    pub settings: Signal<Rc<Settings>>,
    pub design: Memo<Design>,
    pub reading: Signal<Reading>,
    pub language: Memo<&'static str>,
}

// NSH forwards text input focus to AccessKit automatically. A pressable
// needs an explicit accessibility target, including after a pane remount.
pub fn focus_ref() -> ElementRef {
    let target = element_ref();
    target.on_focus_in(move || target.set_accessibility_focus());
    target
}

pub fn action(
    caption: impl IntoReactive<SharedString>,
    label: impl Into<SharedString>,
    colors: Palette,
    press: impl Fn() + 'static,
) -> View {
    view()
        .element_ref(&focus_ref())
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(label.into())
        .focusable(true)
        .on_press(press)
        .items_center()
        .justify_center()
        .px_3()
        .py_2()
        .rounded(px(6.))
        .border_1()
        .border_color(rgb(colors.muted))
        .hover(|s| s.bg(rgb(colors.rail)))
        .focus_visible(|s| {
            s.outline(px(2.))
                .outline_offset(px(2.))
                .outline_color(rgb(colors.accent))
        })
        .active(|s| s.bg(rgb(colors.rail)))
        .child(
            text(caption)
                .text_color(rgb(colors.accent))
                .font_weight(FontWeight::SEMIBOLD),
        )
}

pub fn field(label: impl Into<SharedString>, value: Signal<String>, colors: Palette) -> Input {
    text_input(label, colors)
        .value(value)
        .on_change(move |new: &str| value.set(new.to_owned()))
}

pub fn text_input(label: impl Into<SharedString>, colors: Palette) -> Input {
    input()
        .accessible(true)
        .label(label.into())
        .min_w(px(0.))
        .px_3()
        .py_2()
        .rounded(px(4.))
        .text_color(rgb(colors.ink))
        .bg(rgb(colors.sheet))
        .border_1()
        .border_color(rgb(colors.muted))
        .focus(|s| {
            s.outline(px(2.))
                .outline_offset(px(2.))
                .outline_color(rgb(colors.accent))
        })
}
