use std::{rc::Rc, sync::Arc};

use nsh_core::{element::input, prelude::*};
use prompthub_core::{commands::CommandRuntimeState, models::Settings, state::AppState};

use crate::design::{Colors, Design, Reading};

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

/// Cancel the outgoing layer's unfinished gesture, independently of keyboard
/// focus. NSH keeps CancelPress until a release or a fresh pointer start.
/// Sending it to an idle button can swallow the next legitimate activation.
pub(crate) fn input_layer(exposed: impl Fn() -> bool + 'static) -> View {
    use nsh_core::{TouchEvent, TouchPhase};

    let root = element_ref();
    let held = stored(false);
    effect(move || {
        if !exposed() && held.replace(false) {
            root.cancel_press();
        }
    });
    view()
        .element_ref(&root)
        .on_touch(move |event: &TouchEvent| match event.phase {
            TouchPhase::Start => {
                held.replace(true);
            }
            TouchPhase::End | TouchPhase::Cancel => {
                held.replace(event.points.iter().any(|point| !point.changed));
            }
            TouchPhase::Move => {}
        })
}

/// GPUI restores a modal's former input, but not its former button or
/// virtualized cell. Both the original mount and its node must still exist.
#[derive(Clone, Copy)]
pub(crate) struct FocusStop {
    owner: Owner,
    target: ElementRef,
    node: nsh_core::NodeId,
}

impl FocusStop {
    pub(crate) fn capture(owner: Owner, target: ElementRef) -> Option<Self> {
        target.node().map(|node| Self {
            owner,
            target,
            node,
        })
    }

    pub(crate) fn is(self, target: ElementRef) -> bool {
        self.mounted() && target.node() == Some(self.node)
    }

    pub(crate) fn return_from(self, dialog: ElementRef) -> bool {
        if !self.mounted() {
            return false;
        }
        self.target.focus_back(dialog);
        true
    }

    pub(crate) fn mounted(self) -> bool {
        self.owner.is_live() && self.target.node() == Some(self.node)
    }

    pub(crate) fn restore(self, fallback: ElementRef) {
        if self.mounted() {
            self.target.focus_in_place();
        } else {
            fallback.focus();
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct FocusMemory(pub Stored<Option<FocusStop>>, Signal<()>);

impl FocusMemory {
    pub(crate) fn new() -> Self {
        Self(stored(None), signal_with((), SignalEquals::Never))
    }

    pub(crate) fn on_focus(self, listener: impl Fn() + 'static) {
        effect(move || {
            self.1.get();
            untracked(&listener);
        });
    }
}

pub(crate) fn remember_focus(target: ElementRef) {
    if let Some(FocusMemory(current, entered)) = use_context() {
        let owner = Owner::current();
        target.on_focus_in(move || {
            current.replace(FocusStop::capture(owner, target));
            entered.set(());
        });
        target.on_focus_out(move || {
            if current
                .get()
                .is_some_and(|stop| Some(stop.node) == target.node())
            {
                current.replace(None);
            }
        });
    }
}

// NSH forwards text input focus to AccessKit automatically. A pressable
// needs an explicit accessibility target, including after a pane remount.
pub fn focus_ref() -> ElementRef {
    let target = element_ref();
    target.on_focus_in(move || target.set_accessibility_focus());
    remember_focus(target);
    target
}

/// Track actual keyboard ownership, not just the last requested focus.
pub(crate) fn track_focus(target: ElementRef) -> Stored<bool> {
    let focused = stored(false);
    target.on_focus_in(move || {
        focused.replace(true);
    });
    target.on_focus_out(move || {
        focused.replace(false);
    });
    focused
}

/// Hover uses a neutral fill (or an edge line in high contrast) while keeping
/// a selected item on its selection wash. Press uses an inset ring and
/// keyboard focus uses an outer ring so no state relies on color alone.
pub(crate) fn choice_feedback(item: View, theme: impl Colors) -> View {
    item.border_1()
        .border_color(AdaptiveColor::TRANSPARENT)
        .hover(|s| {
            s.bg(move || {
                let c = theme.colors();
                rgb(if c.high_contrast() {
                    c.sheet
                } else {
                    c.hover()
                })
            })
            .border_color(move || {
                let c = theme.colors();
                if c.high_contrast() {
                    rgb(c.edge()).into()
                } else {
                    AdaptiveColor::TRANSPARENT
                }
            })
            .selected(|s| s.bg(move || rgb(theme.colors().rail)))
        })
        .active(|s| {
            s.bg(move || rgb(theme.colors().rail))
                .outline(px(1.))
                .outline_offset(px(-1.))
                .outline_color(move || rgb(theme.colors().focus()))
        })
        .focus_visible(|s| {
            s.outline(px(2.))
                .outline_offset(px(2.))
                .outline_color(move || rgb(theme.colors().focus()))
        })
}

pub(crate) fn switch_track(design: Memo<Design>, enabled: bool) -> View {
    view()
        .flex_none()
        .flex_row()
        .items_center()
        .w(px(40.))
        .h(px(24.))
        .rounded(px(12.))
        .border_1()
        .border_color(move || {
            let c = design.get().colors;
            rgb(if enabled { c.focus() } else { c.edge() })
        })
        .bg(move || {
            let c = design.get().colors;
            rgb(if enabled { c.focus() } else { c.sheet })
        })
        .px_1()
        .when(enabled, |track| track.justify_end())
        .child(view().w(px(16.)).h(px(16.)).rounded(px(8.)).bg(move || {
            let c = design.get().colors;
            rgb(if enabled { c.on_accent() } else { c.muted })
        }))
}

pub fn action(
    caption: impl IntoReactive<SharedString>,
    label: impl Into<SharedString>,
    colors: impl Colors,
    press: impl Fn() + 'static,
) -> View {
    quiet(caption, label, colors, press).bg(move || rgb(colors.colors().control()))
}

pub fn primary(
    caption: impl IntoReactive<SharedString>,
    label: impl Into<SharedString>,
    colors: impl Colors,
    press: impl Fn() + 'static,
) -> View {
    button(caption, label, colors, move |_| press(), true)
}

pub fn quiet(
    caption: impl IntoReactive<SharedString>,
    label: impl Into<SharedString>,
    colors: impl Colors,
    press: impl Fn() + 'static,
) -> View {
    button(caption, label, colors, move |_| press(), false)
}

// The second click on a prompt can land on an entirely new dialog control.
// Keep keyboard and assistive activation (zero clicks) and fresh clicks.
pub(crate) fn dialog_button(
    caption: impl Into<SharedString>,
    colors: impl Colors,
    primary: bool,
    press: impl Fn() + 'static,
) -> View {
    let caption = caption.into();
    button(
        caption.clone(),
        caption,
        colors,
        move |event| {
            if event.clicks <= 1 {
                press();
            }
        },
        primary,
    )
}

fn button(
    caption: impl IntoReactive<SharedString>,
    label: impl Into<SharedString>,
    colors: impl Colors,
    press: impl Fn(&PressEvent) + 'static,
    primary: bool,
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
        .focus_visible(|s| {
            s.outline(px(2.))
                .outline_offset(px(2.))
                .outline_color(move || rgb(colors.colors().focus()))
        })
        .style_when(primary, |s| s.bg(move || rgb(colors.colors().focus())))
        .hover(|s| {
            if primary {
                s.underline()
            } else {
                s.bg(move || rgb(colors.colors().rail)).underline()
            }
        })
        .active(|s| {
            if primary {
                s.outline(px(2.))
                    .outline_offset(px(2.))
                    .outline_color(move || rgb(colors.colors().focus()))
            } else {
                s.bg(move || rgb(colors.colors().rail))
                    .outline(px(1.))
                    .outline_color(move || rgb(colors.colors().focus()))
            }
        })
        .child(
            text(caption)
                .max_w_full()
                .text_color(move || {
                    let c = colors.colors();
                    rgb(if primary { c.on_accent() } else { c.ink })
                })
                .font_weight(FontWeight::SEMIBOLD),
        )
}

pub fn field(label: impl Into<SharedString>, value: Signal<String>, colors: impl Colors) -> Input {
    text_input(label, colors)
        .value(value)
        .on_change(move |new: &str| value.set(new.to_owned()))
}

/// Sizing mode for text inputs. Decouples multiline behavior and Tab/Shift+Tab
/// focus traversal from fixed pixel height so flex-fill inputs stay multiline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum InputSizing {
    SingleLine,
    MultilineFixed(f32),
    MultilineFlex { min_height: f32 },
}

impl InputSizing {
    pub(crate) fn is_multiline(self) -> bool {
        !matches!(self, Self::SingleLine)
    }
}

/// Bind Tab and Shift+Tab focus traversal on a focused multiline input without
/// coupling traversal to a fixed pixel height.
pub(crate) fn bind_multiline_tab_traversal(
    target: ElementRef,
    active: Signal<bool>,
    exposed: Memo<bool>,
    composing: Signal<bool>,
) {
    use nsh_core::element::on_key_with;
    use prompthub_native::routes::modal_keys;

    effect(move || {
        if active.get() && exposed.get() && !composing.get() {
            on_key_with("tab", modal_keys(), move |_| target.focus_past(None, true));
            on_key_with("shift+tab", modal_keys(), move |_| {
                target.focus_past(None, false)
            });
        }
    });
}

pub fn text_input(label: impl Into<SharedString>, colors: impl Colors) -> Input {
    input()
        .accessible(true)
        .label(label.into())
        .min_w(px(0.))
        .px_3()
        .py_2()
        .rounded(px(6.))
        .text_color(move || rgb(colors.colors().ink))
        .bg(move || rgb(colors.colors().sheet))
        .border_1()
        .border_color(move || rgb(colors.colors().edge()))
        .focus(|s| {
            s.outline(px(2.))
                .outline_offset(px(2.))
                .outline_color(move || rgb(colors.colors().focus()))
        })
}
