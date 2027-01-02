#[cfg(any(target_os = "linux", test))]
mod linux;
#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "linux")]
use linux::system_appearance;
#[cfg(target_os = "macos")]
use macos::system_appearance;
use std::rc::Rc;

use nsh_core::prelude::*;
use prompthub_core::models::Settings;

/// The workbench tints only the navigation and reading surfaces.
/// Control wells and foreground ink stay opaque, even over Acrylic.
#[derive(Clone, Copy, PartialEq)]
pub struct Palette {
    pub sheet: u32,
    pub rail: u32,
    pub ink: u32,
    pub muted: u32,
    pub accent: u32,
    pub line: u32,
}

/// Paint tokens for a dual-semantic Classification Badge or overflow badge.
/// High-contrast and monochrome reading modes drop badge fills (`fill: None`)
/// in favor of crisp `1px` `edge()` borders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadgeColors {
    pub fill: Option<u32>,
    pub ink: u32,
    pub border: u32,
}

impl BadgeColors {
    pub fn bg(self) -> Rgba {
        self.fill.map_or_else(|| rgba(0), rgb)
    }
}

impl Palette {
    #[cfg(windows)]
    pub fn native_glass(self) -> bool {
        matches!(self, LIGHT | DARK)
    }

    pub(crate) fn high_contrast(self) -> bool {
        self.sheet == self.rail && self.ink == self.accent
    }

    fn composite(paper: u32, ink: u32, percent: u32) -> u32 {
        let channel = |shift: u32| -> u32 {
            let paper = (paper >> shift) & 255;
            let ink = (ink >> shift) & 255;
            ((paper * (100 - percent) + ink * percent + 50) / 100) << shift
        };
        channel(16) | channel(8) | channel(0)
    }

    fn channel_gap(a: u32, b: u32) -> u32 {
        [16, 8, 0]
            .into_iter()
            .map(|shift| ((a >> shift) & 255).abs_diff((b >> shift) & 255))
            .max()
            .unwrap_or(0)
    }

    fn tint(self, percent: u32) -> u32 {
        if self.high_contrast() {
            self.sheet
        } else {
            Self::composite(self.sheet, self.ink, percent)
        }
    }

    /// Secondary captions sit directly on a tinted modal sheet.
    /// Keep their hue but bring the tone closer to the main ink.
    pub(crate) fn panel_caption(self, color: u32) -> u32 {
        Self::composite(color, self.ink, 60)
    }

    pub fn window(self) -> u32 {
        match self {
            LIGHT => 0xf3f3f3,
            DARK => 0x202020,
            _ => self.rail,
        }
    }

    pub fn well(self) -> u32 {
        match self {
            LIGHT => 0xe9e9e9,
            DARK => 0x323232,
            _ => self.tint(4),
        }
    }

    pub fn control(self) -> u32 {
        match self {
            LIGHT => 0xe0e0e0,
            DARK => 0x2b2b2b,
            _ => self.tint(8),
        }
    }

    /// Neutral hover fill that stays visibly distinct from rail, reading
    /// sheet and selection wash in normal modes, and collapses to sheet in
    /// high contrast where an edge line marks hover instead.
    pub fn hover(self) -> u32 {
        if self.high_contrast() {
            return self.sheet;
        }
        match self {
            LIGHT => 0xe6e6e6,
            DARK => 0x383838,
            _ => {
                let base = self.tint(8);
                if Self::channel_gap(base, self.rail) < 8 {
                    self.tint(10)
                } else {
                    base
                }
            }
        }
    }

    pub fn edge(self) -> u32 {
        match self {
            LIGHT => 0x606060,
            DARK => 0xa5a5a5,
            _ => self.muted,
        }
    }

    /// Filled controls and their focus indicators use a stronger blue than text.
    pub fn focus(self) -> u32 {
        match self {
            LIGHT => 0x005fb8,
            DARK => 0x60cdff,
            _ => self.accent,
        }
    }

    pub fn output(self) -> u32 {
        if self == LIGHT {
            0x155224
        } else if self == DARK {
            0x8ddb99
        } else {
            self.accent
        }
    }

    pub fn on_accent(self) -> u32 {
        match self {
            LIGHT => 0xffffff,
            DARK => 0x101418,
            _ => self.sheet,
        }
    }

    /// Destructive action ink keeping WCAG AA (>= 4.5:1) contrast on sheet,
    /// hover and rail surfaces across all theme families and high contrast.
    pub fn danger(self) -> u32 {
        if self.high_contrast() {
            self.ink
        } else if self.sheet < self.ink {
            0xff99a4
        } else {
            0xb12018
        }
    }

    /// Target Agent Classification Badge colors: restrained low-saturation
    /// accent wash with high-contrast ink and fine border, or dropped fill +
    /// 1px `edge()` border in high-contrast / monochrome reading modes.
    pub fn agent_badge(self) -> BadgeColors {
        if self.high_contrast() {
            return BadgeColors {
                fill: None,
                ink: self.ink,
                border: self.edge(),
            };
        }
        let dark = self.sheet < self.ink;
        let fill = Self::composite(self.sheet, self.accent, if dark { 14 } else { 11 });
        let border = Self::composite(self.sheet, self.accent, if dark { 28 } else { 24 });
        let ink = match self {
            LIGHT | DARK => self.accent,
            _ => self.panel_caption(self.accent),
        };
        BadgeColors {
            fill: Some(fill),
            ink,
            border,
        }
    }

    /// Target Model Classification Badge colors: distinct low-saturation
    /// secondary/output wash on Native Glass, and a distinct neutral-well +
    /// fine-border wash on theme families where `output()` aliases `accent`.
    pub fn model_badge(self) -> BadgeColors {
        if self.high_contrast() {
            return BadgeColors {
                fill: None,
                ink: self.ink,
                border: self.edge(),
            };
        }
        let dark = self.sheet < self.ink;
        if self.output() != self.accent {
            let output = self.output();
            return BadgeColors {
                fill: Some(Self::composite(
                    self.sheet,
                    output,
                    if dark { 14 } else { 11 },
                )),
                ink: output,
                border: Self::composite(self.sheet, output, if dark { 28 } else { 24 }),
            };
        }
        // Non-Native-Glass families (PromptHub, Claude, Catppuccin) alias
        // `output()` to `accent`; derive a distinct neutral-well wash with
        // a fine border so Agent and Model badges never collapse to identical fills.
        BadgeColors {
            fill: Some(self.well()),
            ink: self.ink,
            border: Self::composite(self.sheet, self.edge(), if dark { 38 } else { 32 }),
        }
    }

    /// Neutral `+N` overflow Classification Badge colors, subordinate to Agent
    /// and Model badges while preserving >= 4.5:1 text contrast everywhere.
    pub fn overflow_badge(self) -> BadgeColors {
        if self.high_contrast() {
            return BadgeColors {
                fill: None,
                ink: self.ink,
                border: self.edge(),
            };
        }
        BadgeColors {
            fill: Some(self.control()),
            ink: self.muted,
            border: self.line,
        }
    }

    fn monochrome(dark: bool) -> Self {
        let (sheet, ink) = if dark { (0, 0xffffff) } else { (0xffffff, 0) };
        Self {
            sheet,
            rail: sheet,
            ink,
            muted: ink,
            accent: ink,
            line: ink,
        }
    }
}

const LIGHT: Palette = Palette {
    sheet: 0xf9f9f9,
    rail: 0xdbe7f1,
    ink: 0x1a1a1a,
    muted: 0x464646,
    accent: 0x004584,
    line: 0xe4e4e4,
};
const DARK: Palette = Palette {
    sheet: 0x292929,
    rail: 0x334750,
    ink: 0xf3f3f3,
    muted: 0xc8c8c8,
    accent: 0x76d4ff,
    line: 0x303030,
};

/// Bind paint to a live design without remounting the controls that own focus.
pub trait Colors: Copy + 'static {
    fn colors(self) -> Palette;
}

impl Colors for Palette {
    fn colors(self) -> Palette {
        self
    }
}

impl Colors for Memo<Design> {
    fn colors(self) -> Palette {
        self.get().colors
    }
}

pub fn overlay(theme: impl Colors) -> View {
    view()
        .bg(move || rgb(theme.colors().sheet))
        .border_1()
        .border_color(move || rgb(theme.colors().edge()))
        .rounded(px(8.))
}

pub fn backdrop(theme: impl Colors) -> View {
    panel_backdrop(theme, || true, || None)
}

pub(crate) fn panel_backdrop(
    theme: impl Colors,
    top: impl Fn() -> bool + Copy + 'static,
    scrim: impl Fn() -> Option<u32> + 'static,
) -> View {
    crate::controls::input_layer(top)
        .size_full()
        .items_center()
        .justify_center()
        .bg(move || {
            rgba(if !top() || theme.colors().high_contrast() {
                0
            } else {
                scrim().unwrap_or(0x10263c38)
            })
        })
}

// These accents also label selected controls. Keep the hues readable on
// the darkest light inset and the lightest dark inset, not just on paper.
pub const ACCENTS: [(&str, u32, u32); 15] = [
    ("Rosewater", 0xa6412b, 0xf5dfdb),
    ("Flamingo", 0xb82e2e, 0xf2cece),
    ("Pink", 0xb01c89, 0xf5c2e7),
    ("Mauve", 0x7f2bee, 0xcaa6f7),
    ("Red", 0xc40e35, 0xf593b0),
    ("Maroon", 0xc11a28, 0xea9eab),
    ("Peach", 0xa73e01, 0xfab285),
    ("Yellow", 0x875612, 0xf9e1ae),
    ("Green", 0x2d711e, 0xa6e3a1),
    ("Teal", 0x116e73, 0x93e1d4),
    ("Sky", 0x026992, 0x89dceb),
    ("Sapphire", 0x156a79, 0x74c6ec),
    ("Blue", 0x0b55ea, 0x89b5fa),
    ("Lavender", 0x2747fc, 0xb4befe),
    ("Violet", 0x5948db, 0xada4fa),
];

#[derive(Clone, Copy)]
pub struct Appearance {
    pub family: &'static str,
    pub mode: &'static str,
    pub variant: &'static str,
    pub accent: &'static str,
    pub size: &'static str,
    pub density: &'static str,
}

impl Appearance {
    pub fn from_settings(s: &Settings) -> Self {
        // Before themeFamily, the flavor encoded both the family and mode.
        // Resolve it without writing a migration back on load.
        let mode = match s.theme.as_str() {
            "light" => "light",
            "dark" => "dark",
            _ => "system",
        };
        let (family, mode) = match s.theme_family.as_deref() {
            Some("airy-glass") => ("airy-glass", mode),
            Some("prompthub") => ("prompthub", mode),
            Some("catppuccin") => ("catppuccin", mode),
            Some("claude") => ("claude", mode),
            _ => match s.flavor.as_deref() {
                Some("Latte") => ("catppuccin", "light"),
                Some("Frappé" | "Macchiato" | "Mocha") => ("catppuccin", "dark"),
                Some("Claude Light") => ("claude", "light"),
                Some("Claude Dark") => ("claude", "dark"),
                Some("PromptHub Light") => ("prompthub", "light"),
                Some("PromptHub Dark") => ("prompthub", "dark"),
                _ => ("airy-glass", mode),
            },
        };
        let variant = match s.catppuccin_dark_variant.as_deref() {
            Some("frappe") => "frappe",
            Some("macchiato") => "macchiato",
            Some("mocha") => "mocha",
            _ => match s.flavor.as_deref() {
                Some("Frappé") => "frappe",
                Some("Macchiato") => "macchiato",
                _ => "mocha",
            },
        };
        Self {
            family,
            mode,
            variant,
            accent: ACCENTS
                .iter()
                .find(|c| Some(c.0) == s.accent_color.as_deref())
                .map_or("Blue", |c| c.0),
            size: match s.font_scale.as_deref() {
                Some("Small") => "Small",
                Some("Large") => "Large",
                Some("Extra Large") => "Extra Large",
                _ => "Default",
            },
            density: match s.density.as_deref() {
                Some("Compact") => "Compact",
                Some("Comfortable") => "Comfortable",
                _ => "Default",
            },
        }
    }

    pub(crate) fn palette(self, system_dark: bool) -> Palette {
        let dark = self.mode == "dark" || (self.mode == "system" && system_dark);
        let (sheet, rail, ink, muted, line) = match (self.family, dark, self.variant) {
            ("prompthub", false, _) => (0xf5f7fa, 0xffffff, 0x151925, 0x5b6376, 0xe2e5ee),
            ("prompthub", true, _) => (0x0b0d13, 0x11141d, 0xe7eaf3, 0x98a0b4, 0x262c3b),
            ("claude", false, _) => (0xfaf9f5, 0xffffff, 0x2b2a26, 0x6b685e, 0xd7d4cb),
            ("claude", true, _) => (0x282724, 0x302f2c, 0xeae8e1, 0xaaa79e, 0x4a4945),
            ("catppuccin", false, _) => (0xeff1f5, 0xe6e9ef, 0x4c4f69, 0x55576a, 0xbcc0cc),
            ("catppuccin", true, "frappe") => (0x303446, 0x292c3c, 0xc6d0f5, 0xa5adce, 0x51576d),
            ("catppuccin", true, "macchiato") => (0x24273a, 0x1e2030, 0xcad3f5, 0xa5adcb, 0x494d64),
            ("catppuccin", true, _) => (0x1e1e2e, 0x181825, 0xcdd6f4, 0xa6adc8, 0x45475a),
            _ => return if dark { DARK } else { LIGHT },
        };
        let &(_, light_ink, dark_ink) = ACCENTS.iter().find(|c| c.0 == self.accent).unwrap();
        Palette {
            sheet,
            rail,
            ink,
            muted,
            line,
            accent: if dark { dark_ink } else { light_ink },
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct Design {
    pub colors: Palette,
    /// Text is already scaled by NSH. Use this only for layout and reflow.
    pub scale: f32,
    pub compact: bool,
    pub comfortable: bool,
    pub enlarged: bool,
    pub reduced_motion: bool,
}

impl Design {
    fn resolve(
        settings: &Settings,
        system_dark: bool,
        system_scale: f32,
        reduced_motion: bool,
        contrast: Option<Palette>,
    ) -> Self {
        let appearance = Appearance::from_settings(settings);
        let scale = system_scale
            * match appearance.size {
                "Small" => 0.9,
                "Large" => 1.1,
                "Extra Large" => 1.25,
                _ => 1.,
            };
        Self {
            colors: contrast.unwrap_or_else(|| appearance.palette(system_dark)),
            scale,
            compact: appearance.density == "Compact",
            comfortable: appearance.density == "Comfortable",
            enlarged: scale > 1.,
            reduced_motion,
        }
    }
}

pub const MAX_FONTS: usize = 4;
pub const DEFAULT_FONTS: [&str; 3] = ["Figtree", "Noto Sans SC", "System"];

pub fn interface_fonts(settings: &Settings) -> Vec<&str> {
    let legacy = settings
        .body_font
        .as_ref()
        .filter(|name| !name.trim().is_empty())
        .or(settings.display_font.as_ref());
    let saved = settings
        .interface_font_stack
        .as_deref()
        .unwrap_or_else(|| legacy.map_or(&[], std::slice::from_ref));
    let mut stack = Vec::with_capacity(MAX_FONTS);
    for name in saved {
        let name = name.trim();
        if name.is_empty()
            || name.encode_utf16().count() > 128
            || name.chars().any(char::is_control)
            || stack
                .iter()
                .any(|other: &&str| other.eq_ignore_ascii_case(name))
        {
            continue;
        }
        stack.push(name);
        if stack.len() == MAX_FONTS {
            break;
        }
    }
    if stack.is_empty() {
        stack.extend(DEFAULT_FONTS);
    }
    stack
}

/// NSH resolves the first installed face, then passes the remaining faces
/// to GPUI for missing glyphs. Preserve names containing commas or quotes.
pub fn font_family(settings: &Settings, language: &str) -> SharedString {
    let locale: &[&str] = match language {
        "zh" => &["Microsoft YaHei UI", "PingFang SC", "Noto Sans CJK SC"],
        "zh-TW" => &["Microsoft JhengHei UI", "PingFang TC", "Noto Sans CJK TC"],
        "ja" => &["Yu Gothic UI", "Hiragino Sans", "Noto Sans CJK JP"],
        _ => &[],
    };
    #[cfg(windows)]
    let platform = ["Segoe UI"];
    #[cfg(target_os = "macos")]
    let platform = [".AppleSystemUIFont"];
    #[cfg(not(any(windows, target_os = "macos")))]
    let platform = ["Ubuntu", "Cantarell", "Noto Sans"];

    let mut stack = interface_fonts(settings);
    stack.retain(|family| *family != "System");
    // Windows CJK UI faces also cover Latin and digits. Let Segoe UI set
    // those runs before consulting the locale's face for missing glyphs.
    #[cfg(windows)]
    let fallbacks = platform.into_iter().chain(locale.iter().copied());
    #[cfg(not(windows))]
    let fallbacks = locale.iter().copied().chain(platform);
    for name in fallbacks.chain(["Segoe UI Symbol", "Apple Symbols", "Noto Sans Symbols 2"]) {
        if !stack.iter().any(|other| other.eq_ignore_ascii_case(name)) {
            stack.push(name);
        }
    }
    let mut list = String::with_capacity(160);
    for name in stack {
        list.push('"');
        for ch in name.chars() {
            if matches!(ch, '\\' | '"') {
                list.push('\\');
            }
            list.push(ch);
        }
        list.push_str("\", ");
    }
    list.push_str("system-ui, sans-serif");
    list.into()
}

#[derive(Clone, Copy, Default, PartialEq)]
struct SystemAppearance {
    contrast: Option<Palette>,
    dark: Option<bool>,
    scale: Option<f32>,
    reduced_motion: Option<bool>,
}

#[cfg(any(target_os = "macos", target_os = "linux", test))]
impl SystemAppearance {
    // Unlike Windows, these platforms request more contrast without
    // supplying a palette. Preserve the system's light/dark polarity.
    fn desktop(
        system_dark: Option<bool>,
        high_contrast: bool,
        reduced_motion: Option<bool>,
        scale: Option<f32>,
    ) -> Self {
        Self {
            contrast: high_contrast.then(|| Palette::monochrome(system_dark.unwrap_or_else(dark))),
            dark: system_dark,
            reduced_motion,
            scale,
        }
    }
}

/// Per-window accessibility controls leave saved scale, accents and OS settings untouched.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Reading {
    pub percent: u16,
    pub contrast: bool,
}

impl Default for Reading {
    fn default() -> Self {
        Self {
            percent: 100,
            contrast: false,
        }
    }
}

impl Reading {
    fn apply(self, mut design: Design, system: Option<Palette>) -> Design {
        design.scale *= f32::from(self.percent) / 100.;
        design.enlarged = design.scale > 1.;
        if self.contrast && system.is_none() {
            design.colors = Palette::monochrome(design.colors.sheet < design.colors.ink);
        }
        design
    }
}

pub fn system_design(settings: Signal<Rc<Settings>>, reading: Signal<Reading>) -> Memo<Design> {
    let system = system_appearance();
    // set_font_scale overrides the NSH ambient value. Never multiply the
    // override by itself when a live text size event causes a repaint.
    let initial_scale = font_scale();
    let design = computed(move || {
        let os = system.get();
        let theme = Design::resolve(
            &settings.get(),
            os.dark.unwrap_or_else(dark),
            os.scale.unwrap_or(initial_scale),
            os.reduced_motion.unwrap_or_else(reduce_motion),
            os.contrast,
        );
        reading.get().apply(theme, os.contrast)
    });
    let scale = computed(move || design.get().scale);
    effect(move || set_font_scale(Some(scale.get())));
    design
}

#[cfg(windows)]
fn system_appearance() -> Signal<SystemAppearance> {
    use windows::Foundation::TypedEventHandler;
    use windows::UI::ViewManagement::{UIColorType, UISettings};

    fn read(ui: &UISettings) -> windows::core::Result<Option<Palette>> {
        if !crate::window::system_high_contrast()? {
            return Ok(None);
        }
        let color = |kind| {
            ui.GetColorValue(kind)
                .map(|c| u32::from_be_bytes([0, c.R, c.G, c.B]))
        };
        let sheet = color(UIColorType::Background)?;
        let ink = color(UIColorType::Foreground)?;
        Ok(Some(Palette {
            sheet,
            rail: sheet,
            ink,
            muted: ink,
            accent: ink,
            line: ink,
        }))
    }

    let current = signal(SystemAppearance::default());
    let Ok(ui) = UISettings::new() else {
        return current;
    };
    let (changed, mut events) = tokio::sync::watch::channel(());
    let colors = changed.clone();
    let on_color = ui.ColorValuesChanged(&TypedEventHandler::new(move |_, _| {
        colors.send_replace(());
        Ok(())
    }));
    let scales = changed.clone();
    let on_scale = ui.TextScaleFactorChanged(&TypedEventHandler::new(move |_, _| {
        scales.send_replace(());
        Ok(())
    }));
    let motion = changed.clone();
    let on_motion = ui.AnimationsEnabledChanged(&TypedEventHandler::new(move |_, _| {
        motion.send_replace(());
        Ok(())
    }));
    let handle = ui.clone();
    cleanup(move || {
        if let Ok(token) = on_color {
            let _ = handle.RemoveColorValuesChanged(token);
        }
        if let Ok(token) = on_scale {
            let _ = handle.RemoveTextScaleFactorChanged(token);
        }
        if let Ok(token) = on_motion {
            let _ = handle.RemoveAnimationsEnabledChanged(token);
        }
    });
    spawn(async move {
        loop {
            current.set(SystemAppearance {
                contrast: read(&ui).ok().flatten(),
                dark: ui
                    .GetColorValue(UIColorType::Background)
                    .ok()
                    .map(|c| u16::from(c.R) + u16::from(c.G) + u16::from(c.B) < 384),
                scale: ui.TextScaleFactor().ok().map(|s| s as f32),
                reduced_motion: ui.AnimationsEnabled().ok().map(|enabled| !enabled),
            });
            if events.changed().await.is_err() {
                break;
            }
        }
    });
    current
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(rgb: u32) -> f64 {
        let linear = |shift: u32| {
            let value = ((rgb >> shift) & 255) as f64 / 255.;
            if value < 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        linear(16) * 0.2126 + linear(8) * 0.7152 + linear(0) * 0.0722
    }

    #[test]
    fn native_glass_follows_system_polarity_without_consuming_a_saved_accent() {
        let mut saved = Settings {
            theme: "system".into(),
            accent_color: Some("Rosewater".into()),
            ..Default::default()
        };
        for family in [None, Some("airy-glass".into())] {
            saved.theme_family = family;
            let appearance = Appearance::from_settings(&saved);
            let light = appearance.palette(false);
            let dark = appearance.palette(true);
            assert_eq!(light.window(), 0xf3f3f3);
            assert_eq!(light.sheet, 0xf9f9f9);
            assert_eq!(light.focus(), 0x005fb8);
            assert_eq!(dark.window(), 0x202020);
            assert_eq!(dark.sheet, 0x292929);
            assert_eq!(dark.focus(), 0x60cdff);
            assert_eq!(appearance.accent, "Rosewater");
        }
        saved.theme_family = Some("claude".into());
        assert_eq!(
            Appearance::from_settings(&saved).palette(false).accent,
            0xa6412b
        );
    }

    #[test]
    fn danger_ink_meets_wcag_aa_contrast_across_all_palettes_and_surfaces() {
        let contrast = |a: u32, b: u32| {
            let la = luminance(a);
            let lb = luminance(b);
            (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
        };
        let variants = [
            ("airy-glass", "light", "mocha"),
            ("airy-glass", "dark", "mocha"),
            ("prompthub", "light", "mocha"),
            ("prompthub", "dark", "mocha"),
            ("claude", "light", "mocha"),
            ("claude", "dark", "mocha"),
            ("catppuccin", "light", "mocha"),
            ("catppuccin", "dark", "frappe"),
            ("catppuccin", "dark", "macchiato"),
            ("catppuccin", "dark", "mocha"),
        ];
        for (family, mode, variant) in variants {
            let settings = Settings {
                theme: mode.into(),
                theme_family: Some(family.into()),
                catppuccin_dark_variant: Some(variant.into()),
                ..Default::default()
            };
            let p = Appearance::from_settings(&settings).palette(mode == "dark");
            for (surface_name, surface) in
                [("sheet", p.sheet), ("hover", p.hover()), ("rail", p.rail)]
            {
                let ratio = contrast(p.danger(), surface);
                assert!(
                    ratio >= 4.5,
                    "{family}/{mode}/{variant} danger on {surface_name} contrast {ratio:.2} < 4.5"
                );
            }
        }
        for dark in [false, true] {
            let hc = Palette::monochrome(dark);
            assert_eq!(hc.danger(), hc.ink);
            assert!(contrast(hc.danger(), hc.sheet) >= 4.5);
        }
    }

    #[test]
    fn desktop_accessibility_overrides_saved_colors_until_contrast_is_disabled() {
        let settings = Settings {
            theme: "light".into(),
            ..Default::default()
        };
        for (dark, paper, ink) in [(true, 0, 0xffffff), (false, 0xffffff, 0)] {
            let os = SystemAppearance::desktop(Some(dark), true, Some(true), Some(1.5));
            let design = Design::resolve(
                &settings,
                os.dark.unwrap(),
                os.scale.unwrap(),
                os.reduced_motion.unwrap(),
                os.contrast,
            );
            assert_eq!(design.colors.sheet, paper);
            assert_eq!(design.colors.rail, paper);
            assert_eq!(design.colors.ink, ink);
            assert_eq!(design.colors.accent, ink);
            assert_eq!(design.colors.hover(), paper);
            assert_eq!(design.scale, 1.5);
            assert!(design.reduced_motion);
            check_contrast(design.colors);
        }
        let normal = SystemAppearance::desktop(Some(true), false, Some(false), None);
        assert!(Design::resolve(&settings, true, 1., false, normal.contrast).colors == LIGHT);
    }

    #[test]
    fn window_zoom_and_contrast_preserve_system_priority_and_saved_appearance() {
        let saved = Settings {
            theme: "dark".into(),
            font_scale: Some("Extra Large".into()),
            ..Default::default()
        };
        let normal = Design::resolve(&saved, false, 1., true, None);
        for percent in [100, 125, 150, 200] {
            let reading = Reading {
                percent,
                contrast: true,
            };
            let current = reading.apply(normal, None);
            assert_eq!(current.scale, 1.25 * f32::from(percent) / 100.);
            assert_eq!(current.colors.sheet, 0);
            assert_eq!(current.colors.ink, 0xffffff);
            assert!(current.reduced_motion && current.enlarged);
            let system = Design::resolve(&saved, false, 1., true, Some(LIGHT));
            assert!(reading.apply(system, Some(LIGHT)).colors == LIGHT);
        }
        assert!(Reading::default().apply(normal, None) == normal);
    }

    #[test]
    fn changing_family_restores_dormant_choices_and_tracks_system_accessibility() {
        let mut settings = prompthub_core::models::Settings {
            theme: "system".into(),
            flavor: Some("Frappé".into()),
            font_scale: Some("Extra Large".into()),
            density: Some("Comfortable".into()),
            ..Default::default()
        };
        let resolve = |s: &_, dark| Design::resolve(s, dark, 1.5, true, None);
        let legacy = resolve(&settings, false);
        assert_eq!(legacy.colors.sheet, 0x303446);
        assert_eq!(legacy.scale, 1.875);
        assert!(legacy.enlarged && legacy.reduced_motion && legacy.comfortable);
        settings.theme_family = Some("airy-glass".into());
        settings.accent_color = Some("Red".into());
        assert!(resolve(&settings, false).colors == LIGHT);
        assert!(resolve(&settings, true).colors == DARK);
        settings.theme_family = Some("catppuccin".into());
        let restored = resolve(&settings, true);
        assert_eq!(restored.colors.sheet, legacy.colors.sheet);
        assert_ne!(restored.colors.accent, legacy.colors.accent);
        assert_eq!(resolve(&settings, false).colors.sheet, 0xeff1f5);
        settings.theme = "dark".into();
        settings.density = Some("Compact".into());
        assert!(resolve(&settings, false).compact);
        assert!(resolve(&settings, false).colors == restored.colors);
        let contrast = Design::resolve(&settings, false, 1., false, Some(LIGHT));
        assert!(contrast.colors == LIGHT && !contrast.reduced_motion);
    }

    #[test]
    fn font_stack_orders_locales_and_recovers_without_changing_saved_names() {
        let mut settings = Settings {
            body_font: Some(" Legacy body ".into()),
            display_font: Some("Legacy heading".into()),
            ..Default::default()
        };
        let family = font_family(&settings, "ja");
        assert!(family.starts_with("\"Legacy body\", "));
        assert!(family.contains("\"Yu Gothic UI\""));
        settings.interface_font_stack = Some(vec![
            " Missing, \"Display\" ".into(),
            "Missing, \"Display\"".into(),
            "System".into(),
            "Second Font".into(),
        ]);
        let family = font_family(&settings, "zh-TW");
        let mut names = Vec::new();
        nsh_core::for_each_font_family(&family, |name| {
            if let nsh_core::FamilyName::Named(name) = name {
                names.push(name.to_string());
            }
        });
        assert_eq!(&names[..2], ["Missing, \"Display\"", "Second Font"]);
        assert!(names.iter().any(|name| name == "Microsoft JhengHei UI"));
        assert!(!names.iter().any(|name| name == "System"));
        assert!(family.ends_with("system-ui, sans-serif"));
        settings.interface_font_stack = Some(vec!["\n".into()]);
        let family = font_family(&settings, "zh");
        assert!(family.starts_with("\"Figtree\", \"Noto Sans SC\", "));
        assert!(family.contains("\"Microsoft YaHei UI\""));
    }

    #[cfg(windows)]
    #[test]
    fn windows_font_stack_keeps_personal_choices_before_the_latin_and_local_script_faces() {
        let settings = Settings {
            interface_font_stack: Some(vec!["Studio Sans".into(), "Studio CJK".into()]),
            ..Default::default()
        };
        for (language, face) in [
            ("zh", "Microsoft YaHei UI"),
            ("zh-TW", "Microsoft JhengHei UI"),
            ("ja", "Yu Gothic UI"),
        ] {
            let list = font_family(&settings, language);
            let expected = format!("\"Studio Sans\", \"Studio CJK\", \"Segoe UI\", \"{face}\"");
            assert!(list.starts_with(&expected), "{list}");
        }
    }

    #[test]
    fn native_glass_composites_text_and_indicators_over_the_painted_surface() {
        use crate::window::Material;

        // Round-trip through the adapter's packed channels before blending.
        let paint = |base: u32, fill: Rgba| u32::from(rgb(base).blend(rgba(u32::from(fill)))) >> 8;
        let tint_rgb = |fill: Rgba| u32::from(fill) >> 8;
        let check_envelope = |palette: Palette,
                              material: Material,
                              pixels: &[u32],
                              worst: &mut [f64; 2]| {
            for tint in [material.navigation(palette), material.reading(palette)] {
                for &pixel in pixels {
                    let surface = paint(pixel, tint);
                    if material == Material::Solid {
                        assert_eq!(surface, tint_rgb(tint));
                    }
                    for state in [
                        rgba(0),
                        rgb(palette.well()),
                        rgb(palette.control()),
                        rgb(palette.hover()),
                        rgb(palette.rail),
                    ] {
                        let paper = paint(surface, state);
                        let mut check = |foreground, indicator: bool| {
                            let a = luminance(paper);
                            let ink = paint(paper, rgb(foreground));
                            let b = luminance(ink);
                            let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                            let i = usize::from(indicator);
                            worst[i] = worst[i].min(ratio);
                            assert!(
                                ratio >= if indicator { 3. } else { 4.5 },
                                "{material:?} #{ink:06x} on #{paper:06x} (base #{pixel:06x}): {ratio:.3}:1"
                            );
                        };
                        for ink in [palette.ink, palette.muted, palette.accent, palette.output()] {
                            check(ink, false);
                        }
                        for mark in [palette.focus(), palette.edge(), palette.accent] {
                            check(mark, true);
                        }
                    }
                    for swatch in [palette.focus(), palette.accent] {
                        let fill = paint(surface, rgb(swatch));
                        let check = paint(fill, rgb(palette.on_accent()));
                        let a = luminance(fill);
                        let b = luminance(check);
                        assert!((a.max(b) + 0.05) / (a.min(b) + 0.05) >= 4.5);
                    }
                }
            }
        };
        let mut worst = [f64::INFINITY; 2];
        // Chain 1: Windows 11 system backdrop composited envelopes (Acrylic / Mica / Mica Alt).
        let acrylic_light = [0xa0a0a0, 0xffffff, 0x80a0c0, 0xc09090];
        let acrylic_dark = [0x181818, 0x666666, 0x604050, 0x305860];
        let mica_light = [0xc8c8c8, 0xffffff, 0xb8ccd8, 0xd8c4c4];
        let mica_dark = [0x181818, 0x454545, 0x3c2e36, 0x263c42];
        // Chain 2: Opaque fallback over extreme unattenuated colors.
        let extreme = [
            0xffffff, 0, 0xff0055, 0x00ffaa, 0x120023, 0xfcf8df, 0x0044ff, 0xffee00,
        ];
        for (palette, dark) in [(LIGHT, false), (DARK, true)] {
            check_envelope(
                palette,
                Material::Acrylic,
                if dark { &acrylic_dark } else { &acrylic_light },
                &mut worst,
            );
            for mica in [Material::Mica, Material::MicaAlt] {
                check_envelope(
                    palette,
                    mica,
                    if dark { &mica_dark } else { &mica_light },
                    &mut worst,
                );
            }
            check_envelope(palette, Material::Solid, &extreme, &mut worst);
        }
        eprintln!("Minimum text / indicator contrast: {worst:.3?}");
    }

    #[test]
    fn acrylic_tints_raise_backdrop_protection_and_report_per_surface_contrast() {
        use crate::window::Material;

        let paint = |base: u32, fill: Rgba| u32::from(rgb(base).blend(rgba(u32::from(fill)))) >> 8;
        let ratio = |paper: u32, foreground: u32| {
            let a = luminance(paper);
            let ink = paint(paper, rgb(foreground));
            let b = luminance(ink);
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        };
        let acrylic_light = [0xa0a0a0, 0xffffff, 0x80a0c0, 0xc09090];
        let acrylic_dark = [0x181818, 0x666666, 0x604050, 0x305860];
        let measure = |palette: Palette, pixels: &[u32; 4], tint: Rgba| {
            let mut min_text = (f64::INFINITY, "", 0u32);
            let mut min_mark = (f64::INFINITY, "", 0u32);
            for &pixel in pixels {
                let surface = paint(pixel, tint);
                for (name, state) in [
                    ("resting", rgba(0)),
                    ("well", rgb(palette.well())),
                    ("control", rgb(palette.control())),
                    ("hover", rgb(palette.hover())),
                    ("rail", rgb(palette.rail)),
                ] {
                    let paper = paint(surface, state);
                    for fg in [palette.ink, palette.muted, palette.accent, palette.output()] {
                        let r = ratio(paper, fg);
                        if r < min_text.0 {
                            min_text = (r, name, pixel);
                        }
                    }
                    for mark in [palette.focus(), palette.edge(), palette.accent] {
                        let r = ratio(paper, mark);
                        if r < min_mark.0 {
                            min_mark = (r, name, pixel);
                        }
                    }
                }
            }
            let dark_rgb = paint(pixels[0], tint);
            let bright_rgb = paint(pixels[1], tint);
            let rgb_delta = [16, 8, 0]
                .map(|shift| ((bright_rgb >> shift) & 255).abs_diff((dark_rgb >> shift) & 255));
            let lum_delta = (luminance(bright_rgb) - luminance(dark_rgb)).abs();
            (
                min_text, min_mark, dark_rgb, bright_rgb, rgb_delta, lum_delta,
            )
        };

        let cases = [
            (
                "Light Rail",
                LIGHT,
                &acrylic_light,
                rgb(LIGHT.window()).alpha(0.36),
                Material::Acrylic.navigation(LIGHT),
                36,
                65,
            ),
            (
                "Light Reading",
                LIGHT,
                &acrylic_light,
                rgb(LIGHT.sheet).alpha(0.58),
                Material::Acrylic.reading(LIGHT),
                58,
                85,
            ),
            (
                "Dark Rail",
                DARK,
                &acrylic_dark,
                rgb(DARK.window()).alpha(0.38),
                Material::Acrylic.navigation(DARK),
                38,
                65,
            ),
            (
                "Dark Reading",
                DARK,
                &acrylic_dark,
                rgb(DARK.sheet).alpha(0.60),
                Material::Acrylic.reading(DARK),
                60,
                85,
            ),
        ];

        for (label, palette, pixels, old_tint, new_tint, old_pct, new_pct) in cases {
            assert_eq!(
                u32::from(new_tint),
                u32::from(rgb(u32::from(old_tint) >> 8).alpha(new_pct as f32 / 100.)),
                "{label}: unexpected Acrylic tint"
            );
            let (old_text, old_mark, old_dark, old_bright, old_rgb_d, old_lum_d) =
                measure(palette, pixels, old_tint);
            let (new_text, new_mark, new_dark, new_bright, new_rgb_d, new_lum_d) =
                measure(palette, pixels, new_tint);
            eprintln!(
                "{label}: old {old_pct}% text {:.3}:1 ({} #{:06x}), mark {:.3}:1 ({} #{:06x}), \
                 dark #{old_dark:06x} vs bright #{old_bright:06x}, dRGB {old_rgb_d:?}, dLum {old_lum_d:.4} | \
                 new {new_pct}% text {:.3}:1 ({} #{:06x}), mark {:.3}:1 ({} #{:06x}), \
                 dark #{new_dark:06x} vs bright #{new_bright:06x}, dRGB {new_rgb_d:?}, dLum {new_lum_d:.4}",
                old_text.0,
                old_text.1,
                old_text.2,
                old_mark.0,
                old_mark.1,
                old_mark.2,
                new_text.0,
                new_text.1,
                new_text.2,
                new_mark.0,
                new_mark.1,
                new_mark.2,
            );
            assert!(
                new_text.0 >= 4.5,
                "{label}: text contrast {:.3}:1 ({} #{:06x}) below 4.5:1",
                new_text.0,
                new_text.1,
                new_text.2
            );
            assert!(
                new_mark.0 >= 3.0,
                "{label}: indicator contrast {:.3}:1 ({} #{:06x}) below 3.0:1",
                new_mark.0,
                new_mark.1,
                new_mark.2
            );
            assert!(
                new_rgb_d.iter().zip(old_rgb_d).all(|(&new, old)| new < old),
                "{label}: RGB spread did not decrease ({old_rgb_d:?} -> {new_rgb_d:?})"
            );
            assert!(
                new_rgb_d.iter().any(|&d| d > 0),
                "{label}: composite collapsed to opaque ({new_dark:06x} vs {new_bright:06x})"
            );
            assert!(
                new_lum_d > 0. && new_lum_d < old_lum_d,
                "{label}: luminance spread did not decrease while staying translucent ({old_lum_d:.4} -> {new_lum_d:.4})"
            );
        }
    }

    #[test]
    fn text_and_keyboard_focus_remain_legible_on_both_surfaces() {
        let mut settings = Settings::default();
        for family in ["airy-glass", "prompthub", "catppuccin", "claude"] {
            settings.theme_family = Some(family.into());
            for variant in ["frappe", "macchiato", "mocha"] {
                settings.catppuccin_dark_variant = Some(variant.into());
                for (accent, _, _) in ACCENTS {
                    settings.accent_color = Some(accent.into());
                    for dark in [false, true] {
                        check_contrast(Appearance::from_settings(&settings).palette(dark));
                    }
                }
            }
        }
    }

    fn check_contrast(palette: Palette) {
        let ratio = |ink, paper| {
            let a = luminance(ink);
            let b = luminance(paper);
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        };
        for fill in [
            palette.window(),
            palette.sheet,
            palette.well(),
            palette.control(),
            palette.hover(),
            palette.rail,
        ] {
            // Selected captions keep their accent during hover and press.
            for ink in [palette.ink, palette.muted, palette.accent] {
                let contrast = ratio(ink, fill);
                assert!(
                    contrast >= 4.5,
                    "#{ink:06x} on #{fill:06x}: {contrast:.3}:1"
                );
            }
            assert!(ratio(palette.edge(), fill) >= 3.);
            assert!(ratio(palette.focus(), fill) >= 3.);
        }
        assert!(ratio(palette.on_accent(), palette.focus()) >= 4.5);
        assert!(ratio(palette.on_accent(), palette.accent) >= 4.5);
        assert!(ratio(palette.output(), palette.sheet) >= 4.5);
        // A black source is darkest under a light sheet. A white source
        // is brightest under a dark one. All filtered colors lie between.
        if !palette.high_contrast() {
            for surface in [palette.rail, palette.window(), palette.sheet] {
                assert!(
                    Palette::channel_gap(palette.hover(), surface) >= 8,
                    "hover #{:06x} too close to #{surface:06x}",
                    palette.hover()
                );
            }
            let dark = luminance(palette.sheet) < luminance(palette.ink);
            let paper = if dark {
                Palette::composite(palette.sheet, 0xffffff, 11)
            } else {
                Palette::composite(palette.sheet, 0x000000, 14)
            };
            for ink in [
                palette.ink,
                palette.panel_caption(palette.muted),
                palette.panel_caption(palette.accent),
            ] {
                let contrast = ratio(ink, paper);
                assert!(
                    contrast >= 4.5,
                    "#{ink:06x} on #{paper:06x}: {contrast:.3}:1"
                );
            }
            assert!(ratio(palette.edge(), paper) >= 3.);
            assert!(ratio(palette.focus(), paper) >= 3.);
        }
    }

    #[test]
    fn classification_badges_enforce_contrast_and_distinct_fills_across_all_themes_and_backdrops() {
        use crate::window::Material;

        let paint = |base: u32, fill: Rgba| u32::from(rgb(base).blend(rgba(u32::from(fill)))) >> 8;
        let ratio = |ink: u32, paper: u32| {
            let a = luminance(ink);
            let b = luminance(paper);
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        };
        let acrylic_light = [0xa0a0a0, 0xffffff, 0x80a0c0, 0xc09090];
        let acrylic_dark = [0x181818, 0x666666, 0x604050, 0x305860];
        let mica_light = [0xc8c8c8, 0xffffff, 0xb8ccd8, 0xd8c4c4];
        let mica_dark = [0x181818, 0x454545, 0x3c2e36, 0x263c42];
        let extreme = [
            0xffffff, 0, 0xff0055, 0x00ffaa, 0x120023, 0xfcf8df, 0x0044ff, 0xffee00,
        ];

        let mut settings = Settings::default();
        for family in ["airy-glass", "prompthub", "catppuccin", "claude"] {
            settings.theme_family = Some(family.into());
            let variants: &[&str] = if family == "catppuccin" {
                &["frappe", "macchiato", "mocha"]
            } else {
                &["mocha"]
            };
            for &variant in variants {
                settings.catppuccin_dark_variant = Some(variant.into());
                for (accent, _, _) in ACCENTS {
                    settings.accent_color = Some(accent.into());
                    for dark in [false, true] {
                        let p = Appearance::from_settings(&settings).palette(dark);
                        assert!(!p.high_contrast());
                        let agent = p.agent_badge();
                        let model = p.model_badge();
                        let overflow = p.overflow_badge();

                        let af = agent.fill.expect("normal agent badge fill");
                        let mf = model.fill.expect("normal model badge fill");
                        let of = overflow.fill.expect("normal overflow badge fill");

                        // Agent and Model badges must never collapse to identical fills,
                        // including non-Native-Glass families where output() aliases accent.
                        assert_ne!(
                            af, mf,
                            "{family}/{variant}/{accent}/dark={dark}: identical agent/model fill #{af:06x}"
                        );
                        assert!(
                            Palette::channel_gap(af, mf) >= 8,
                            "{family}/{variant}/{accent}/dark={dark}: agent #{af:06x} too close to model #{mf:06x}"
                        );
                        assert_ne!(af, p.sheet, "{family}/{variant}/{accent}: agent == sheet");
                        assert_ne!(mf, p.sheet, "{family}/{variant}/{accent}: model == sheet");
                        assert_ne!(
                            of, p.sheet,
                            "{family}/{variant}/{accent}: overflow == sheet"
                        );

                        // Verify >= 4.5:1 text contrast across Acrylic, Mica, Mica Alt, and Solid
                        // reading-surface composite envelopes plus opaque fallbacks.
                        let envelopes: [(Material, &[u32]); 4] = [
                            (
                                Material::Acrylic,
                                if dark { &acrylic_dark } else { &acrylic_light },
                            ),
                            (Material::Mica, if dark { &mica_dark } else { &mica_light }),
                            (
                                Material::MicaAlt,
                                if dark { &mica_dark } else { &mica_light },
                            ),
                            (Material::Solid, &extreme),
                        ];
                        for (material, pixels) in envelopes {
                            let tint = material.reading(p);
                            for &pixel in pixels {
                                let surface = paint(pixel, tint);
                                for (kind, badge) in
                                    [("agent", agent), ("model", model), ("overflow", overflow)]
                                {
                                    let paper = paint(surface, badge.bg());
                                    let c = ratio(badge.ink, paper);
                                    assert!(
                                        c >= 4.5,
                                        "{family}/{variant}/{accent}/dark={dark} {material:?} {kind}: #{:06x} on #{paper:06x} = {c:.2}:1",
                                        badge.ink
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }

        // High-contrast and monochrome reading modes drop badge fills and use 1px edge() borders.
        let hc_palettes = [
            Palette::monochrome(false),
            Palette::monochrome(true),
            Palette {
                sheet: 0x000000,
                rail: 0x000000,
                ink: 0xffff00,
                muted: 0xffff00,
                accent: 0xffff00,
                line: 0xffff00,
            },
        ];
        for hc in hc_palettes {
            assert!(hc.high_contrast());
            for (kind, badge) in [
                ("agent", hc.agent_badge()),
                ("model", hc.model_badge()),
                ("overflow", hc.overflow_badge()),
            ] {
                assert_eq!(badge.fill, None, "HC {kind} must drop fill");
                assert_eq!(u32::from(badge.bg()), 0, "HC {kind} bg must be transparent");
                assert_eq!(badge.border, hc.edge(), "HC {kind} border must be edge()");
                assert_eq!(badge.ink, hc.ink, "HC {kind} ink must be palette.ink");
                let paper = paint(hc.sheet, badge.bg());
                assert!(ratio(badge.ink, paper) >= 4.5, "HC {kind} text contrast");
                assert!(
                    ratio(badge.border, paper) >= 3.0,
                    "HC {kind} border contrast"
                );
            }
        }
    }
}
