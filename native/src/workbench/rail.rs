use kubai_icons_nsh::{LineVariant, line, line_icon};
use nsh_core::{
    canvas::{LineCap, LineJoin},
    prelude::*,
};
use prompthub_native::routes::Location;

use crate::{
    controls::{choice_feedback, focus_ref},
    design::{Colors, Palette},
};

// PromptHub's identity is not a functional icon.
pub(crate) fn brand(ink: u32) -> impl IntoElement {
    canvas(
        Painter::new()
            .stroke_color(rgb(ink))
            .line_width(1.5)
            .line_cap(LineCap::Round)
            .line_join(LineJoin::Round)
            .stroke_svg("M3 3H17V14H10L5 18V14H3Z M6 7L9 9L6 11 M11 11H14"),
    )
    .size(px(20.))
    .flex_none()
}

#[derive(Clone, Copy)]
pub(crate) enum Icon {
    Create,
    Keyboard,
    Settings,
    Language,
    Monitor,
    Download,
    Save,
    Launch,
    Minimize,
    Quit,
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
    Context,
    Copy,
    Close,
    Failed,
    Ascending,
    Descending,
    Previous,
    Next,
    Back,
    Refresh,
    Manage,
    Backup,
    DataFolder,
    Zoom,
    Contrast,
    Fonts,
    ColorMode,
    Variant,
    Accent,
    Backdrop,
    TextSize,
    Spacing,
    Content,
    Preview,
    Variables,
    Playground,
    Metadata,
    References,
    Media,
    ChevronRight,
    Agent,
    Model,
    Classify,
    Destination(Location),
}

impl Icon {
    fn source(self) -> &'static line::Icon {
        use Location::*;
        match self {
            Self::Create => line::plus(),
            Self::Destination(Commands) => line::square_terminal(),
            Self::Settings => line::settings(),
            Self::Language => line::globe(),
            Self::Save => line::save(),
            Self::Launch => line::external_link(),
            Self::Minimize => line::minimize(),
            Self::Quit => line::power(),
            Self::Chevron => line::chevron_down(),
            Self::Favorites => line::star(),
            Self::Check => line::check(),
            Self::SelectPage => line::checkbox(),
            Self::ClearSelection => line::square_x(),
            Self::Move => line::folder_input(),
            Self::AddTags => line::tags(),
            Self::Delete => line::trash(),
            Self::List => line::list(),
            Self::Grid => line::grid(),
            Self::Locked | Self::Destination(Security) => line::lock(),
            Self::Private => line::lock_open(),
            Self::Pinned => line::pin(),
            Self::Context => line::folder(),
            Self::Copy => line::copy(),
            Self::Close => line::x(),
            Self::Failed => line::circle_x(),
            Self::Ascending => line::arrow_up(),
            Self::Descending => line::arrow_down(),
            Self::Previous | Self::Back => line::arrow_left(),
            Self::Refresh => line::rotate_cw(),
            Self::Next => line::arrow_right(),
            Self::Manage => line::more_horizontal(),
            Self::Destination(Library) => line::bookshelf(),
            Self::Destination(Dashboard) => line::chart_bar(),
            Self::Destination(General) => line::layout_dashboard(),
            Self::Destination(Appearance) => line::palette(),
            Self::Destination(DataBackups) => line::database(),
            Self::Backup => line::history(),
            Self::DataFolder => line::folder_open(),
            Self::Monitor => line::monitor(),
            Self::Keyboard => line::keyboard(),
            Self::Download => line::download(),
            Self::Zoom => line::zoom_in(),
            Self::Contrast => line::contrast(),
            Self::Fonts => line::type_(),
            Self::ColorMode => line::sun_moon(),
            Self::Variant => line::swatch_book(),
            Self::Accent => line::droplet(),
            Self::Backdrop => line::layers(),
            Self::TextSize => line::text_size(),
            Self::Spacing => line::align_vertical_space_between(),
            Self::Content => line::file_text(),
            Self::Preview => line::eye(),
            Self::Variables => line::braces(),
            Self::Playground => line::beaker(),
            Self::Metadata => line::sliders(),
            Self::References => line::link(),
            Self::Media => line::image(),
            Self::ChevronRight => line::chevron_right(),
            Self::Agent => line::terminal(),
            Self::Model => line::cpu(),
            Self::Classify => line::sparkles(),
        }
    }

    fn mark(self, ink: u32, size: f32, variant: LineVariant) -> impl IntoElement {
        // Stroke widths are in Kubai's 24-unit grid, not rendered points.
        // No label: the parent owns the accessible name and the entire hit area.
        line_icon()
            .icon(self.source())
            .size(size)
            .stroke_width(1.5 * 24. / size)
            .color(Some(Hsla::from(rgb(ink))))
            .variant(variant)
            .hover(false)
    }

    pub(crate) fn draw(self, ink: u32) -> impl IntoElement {
        self.mark(ink, 20., LineVariant::Outline)
    }

    pub(crate) fn small(self, ink: u32) -> impl IntoElement {
        self.mark(ink, 16., LineVariant::Outline)
    }

    pub(crate) fn badge(self, ink: u32) -> impl IntoElement {
        self.mark(ink, 12., LineVariant::Outline)
    }

    pub(crate) fn favorite(ink: u32, starred: bool) -> impl IntoElement {
        let variant = if starred {
            LineVariant::Fill
        } else {
            LineVariant::Outline
        };
        Self::Favorites.mark(ink, 20., variant)
    }

    /// Reflow only the caption. The named target and tooltip stay mounted.
    pub(crate) fn secondary(
        self,
        caption: &'static str,
        label: &'static str,
        compact: Memo<bool>,
        theme: impl Colors,
    ) -> View {
        self.button(label, theme)
            .size(nsh_core::geometry::auto())
            .min_w(px(36.))
            .min_h(px(36.))
            .flex_row()
            .gap_2()
            .px_3()
            .py_1()
            .border_1()
            .border_color(move || rgb(theme.colors().edge()))
            .hover(|s| s.border_color(move || rgb(theme.colors().edge())))
            .style_when(compact, |s| s.px_0())
            .child(text(caption).text_sm().style_when(compact, |s| s.hidden()))
    }

    pub(crate) fn button(self, label: impl Into<SharedString>, theme: impl Colors) -> View {
        let label = label.into();
        view()
            .element_ref(&focus_ref())
            .focusable(true)
            .accessible(true)
            .role(AccessibilityRole::Button)
            .label(label.clone())
            .tooltip(tooltip(label, theme))
            .flex_none()
            .size(px(36.))
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .map(|item| choice_feedback(item, theme))
            .map(|item| disabled_mark(item, theme))
            .child(dynamic(move || self.draw(theme.colors().ink)))
    }
}

// A well alone disappears in system monochrome. Keep the same outer hit area.
pub(crate) fn disabled_mark(button: View, theme: impl Colors) -> View {
    button.disabled_style(|s| {
        s.bg(move || {
            let c = theme.colors();
            rgb(if c.high_contrast() { c.sheet } else { c.well() })
        })
        .border_1()
        .border_dashed()
        .border_color(move || {
            let c = theme.colors();
            if c.high_contrast() {
                rgb(c.edge()).into()
            } else {
                AdaptiveColor::TRANSPARENT
            }
        })
    })
}

pub(crate) fn marked(
    item: View,
    chosen: impl Fn() -> bool + Copy + 'static,
    theme: impl Colors,
) -> View {
    item.flex_row()
        .flex_wrap()
        .gap_2()
        .style_when(chosen, |s| s.bg(move || rgb(theme.colors().rail)))
        .child(dynamic(move || {
            chosen().then(|| Icon::Check.small(theme.colors().accent))
        }))
}

pub(crate) fn tooltip(label: impl IntoReactive<SharedString>, theme: impl Colors) -> View {
    crate::design::overlay(theme)
        .px_2()
        .py_1()
        .max_w(px(360.))
        .child(text(label).text_color(move || rgb(theme.colors().ink)))
}

pub(crate) fn filter_tooltip(
    label: impl IntoReactive<SharedString>,
    hint: impl IntoReactive<SharedString>,
    theme: impl Colors,
) -> View {
    crate::design::overlay(theme)
        .flex_col()
        .gap_1()
        .px_2()
        .py_1()
        .max_w(px(360.))
        .child(text(label).text_color(move || rgb(theme.colors().ink)))
        .child(
            text(hint)
                .text_xs()
                .text_color(move || rgb(theme.colors().muted)),
        )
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

pub(crate) fn highlight_horizontal(item: View, selected: Memo<bool>, colors: Palette) -> View {
    item.relative()
        .style_when(selected, |s| s.bg(rgb(colors.rail)))
        .child(
            view()
                .absolute()
                .bottom(px(2.))
                .w(px(16.))
                .h(px(2.))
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
    item_with(
        compact,
        colors,
        icon,
        label,
        target,
        move |_: &PressEvent| press(),
    )
}

pub(crate) fn item_with(
    compact: Memo<bool>,
    colors: Palette,
    icon: Icon,
    label: &'static str,
    target: ElementRef,
    press: impl Fn(&PressEvent) + 'static,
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
        .px(px(if primary { 12. } else { 11. }))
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
