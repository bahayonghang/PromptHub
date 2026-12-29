use nsh_core::{
    canvas::{LineCap, LineJoin},
    prelude::*,
};
use prompthub_native::routes::Location;

use crate::{controls::choice_feedback, design::Palette};

#[derive(Clone, Copy)]
pub(crate) enum Icon {
    Hub,
    Create,
    Commands,
    Settings,
    Language,
    Save,
    Launch,
    Minimize,
    Chevron,
    Favorites,
    Check,
    SelectPage,
    ClearSelection,
    Move,
    AddTags,
    Delete,
    List,
    Grid,
    Locked,
    Private,
    Pinned,
    Recent,
    Context,
    Destination(Location),
}

impl Icon {
    // All marks use the same 20-unit canvas and stroke as the prompt star.
    pub(crate) fn draw(self, ink: u32) -> impl IntoElement {
        use Location::*;
        let path = match self {
            Self::Hub => "M3 3H17V14H10L5 18V14H3Z M6 7L9 9L6 11 M11 11H14",
            Self::Create => "M10 3V17 M3 10H17",
            Self::Language => {
                "M2 10A8 8 0 1 0 18 10A8 8 0 0 0 2 10 M2 10H18 M10 2C5 5 5 15 10 18C15 15 15 5 10 2"
            }
            Self::Save => "M3 3H14L17 6V17H3Z M6 3V8H13V3 M6 17V12H14V17",
            Self::Launch => "M3 4H10 M3 4V17H16V10 M9 11L17 3 M12 3H17V8",
            Self::Minimize => "M3 3H17V17H3Z M6 13H14",
            Self::Chevron => "M5 8L10 13L15 8",
            Self::Commands => "M3 4H17V16H3Z M6 8L8 10L6 12 M10 12H14",
            Self::Settings => {
                "M3 5H7 M11 5H17 M3 10H12 M16 10H17 M3 15H5 M9 15H17 M7 3H11V7H7Z M12 8H16V12H12Z M5 13H9V17H5Z"
            }
            Self::Favorites => {
                "M10 1.8L12.6 7L18.4 7.8L14.2 12L15.2 17.8L10 15L4.8 17.8L5.8 12L1.6 7.8L7.4 7Z"
            }
            Self::Recent => "M3 10A7 7 0 1 0 10 3A7 7 0 0 0 3 10 M10 6V10L13 12",
            Self::Context => "M2 4H8L10 6H18V16H2Z M6 10H14 M6 13H11",
            Self::Destination(Library) => "M3 3H7V17H3Z M10 3V17 M13 4L17 16",
            Self::Destination(Dashboard) => "M3 16V10 M8 16V4 M13 16V8 M17 16V6",
            Self::Destination(General) => "M3 3H17V17H3Z M3 7H17 M8 7V17",
            Self::Destination(Appearance) => {
                "M2 10A8 8 0 1 0 18 10A8 8 0 0 0 2 10 M10 2V18 M13 6V14 M16 8V12"
            }
            Self::Check => "M4 10L8 14L16 6",
            Self::SelectPage => "M3 3H17V17H3Z M6 10L9 13L14 7",
            Self::ClearSelection => "M3 3H17V17H3Z M7 7L13 13 M13 7L7 13",
            Self::Move => "M2 16V4H8L10 6H18V16H2Z M7 11H13 M11 9L13 11L11 13",
            Self::AddTags => "M2 3H9L17 11L10 18L2 10Z M6 7H6.2 M13 4H18 M15.5 1.5V6.5",
            Self::Delete => "M3 5H17 M7 5V3H13V5 M5 5L6 17H14L15 5 M8 8V14 M12 8V14",
            Self::List => "M3 4H4 M7 4H17 M3 10H4 M7 10H17 M3 16H4 M7 16H17",
            Self::Grid => "M3 3H8V8H3Z M12 3H17V8H12Z M3 12H8V17H3Z M12 12H17V17H12Z",
            Self::Pinned => "M6 3H14 M7 3V8L4 12H16L13 8V3 M10 12V18",
            Self::Private => "M4 9H16V17H4Z M6 9V6A4 4 0 0 1 14 6 M10 12V14",
            Self::Locked | Self::Destination(Security) => {
                "M4 9H16V17H4Z M6 9V6A4 4 0 0 1 14 6V9 M10 12V14"
            }
            Self::Destination(Storage) => {
                "M3 5C3 1 17 1 17 5V15C17 19 3 19 3 15Z M3 5C3 9 17 9 17 5 M3 10C3 14 17 14 17 10"
            }
            Self::Destination(Backup) => "M3 8A7 7 0 1 1 4 14 M3 3V8H8 M10 6V10L13 12",
            Self::Destination(DataPath) => "M2 4H8L10 6H18V16H2Z M2 9H18",
            Self::Destination(System) => "M2 3H18V14H2Z M10 14V17 M6 17H14",
            Self::Destination(Shortcuts) => "M2 5H18V15H2Z M5 8H6 M9 8H10 M13 8H14 M6 12H14",
            Self::Destination(Updates) => "M10 2V12 M6 8L10 12L14 8 M3 13V17H17V13",
        };
        canvas(
            Painter::new()
                .stroke_color(rgb(ink))
                .line_width(1.5)
                .line_cap(LineCap::Round)
                .line_join(LineJoin::Round)
                .stroke_svg(path),
        )
        .size(px(20.))
        .flex_none()
    }
}

pub(crate) fn tooltip(label: impl IntoReactive<SharedString>, colors: Palette) -> View {
    crate::design::overlay(colors)
        .px_2()
        .py_1()
        .max_w(px(360.))
        .child(text(label).text_color(rgb(colors.ink)))
}

pub(super) fn rule(colors: Palette) -> View {
    view()
        .flex_none()
        .mx_3()
        .my_1()
        .h(px(1.))
        .bg(rgb(colors.line))
}

pub(crate) fn highlight(item: View, selected: Memo<bool>, colors: Palette) -> View {
    item.relative()
        .style_when(selected, |s| s.bg(rgb(colors.rail)))
        .child(
            view()
                .absolute()
                .left(px(0.))
                .w(px(3.))
                .h(px(16.))
                .rounded(px(2.))
                .style_when(selected, |s| s.bg(rgb(colors.focus()))),
        )
}

/// Only the caption disappears on resize. In particular the focusable node,
/// its accessible name, tooltip and ElementRef have a single lifetime.
pub(crate) fn item(
    compact: Memo<bool>,
    colors: Palette,
    icon: Icon,
    label: &'static str,
    target: ElementRef,
    press: impl Fn() + 'static,
) -> View {
    let primary = matches!(icon, Icon::Create);
    let ink = if primary {
        colors.on_accent()
    } else {
        colors.ink
    };
    let item = view()
        .element_ref(&target)
        .accessible(true)
        .focusable(true)
        .role(AccessibilityRole::Button)
        .label(label)
        .on_press(press)
        .flex_none()
        .flex_row()
        .items_center()
        .rounded(px(6.))
        .px_3()
        .gap_2()
        .min_h(px(36.))
        .style_when(compact, |s| s.px_0().justify_center())
        .child(icon.draw(ink))
        .child(
            text(label)
                .text_sm()
                .flex_1()
                .min_w(px(0.))
                .truncate()
                .text_color(rgb(ink))
                .style_when(compact, |s| s.hidden()),
        );
    if primary {
        item.bg(rgb(colors.focus()))
            .hover(|s| s.underline())
            .active(|s| {
                s.outline(px(1.))
                    .outline_offset(px(-3.))
                    .outline_color(rgb(ink))
            })
            .focus_visible(|s| {
                s.outline(px(2.))
                    .outline_offset(px(2.))
                    .outline_color(rgb(colors.focus()))
            })
    } else {
        choice_feedback(item, colors)
    }
}
