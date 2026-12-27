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

/// Reading surfaces stay opaque even when the surrounding field is visible.
#[derive(Clone, Copy, PartialEq)]
pub struct Palette {
    pub sheet: u32,
    pub rail: u32,
    pub ink: u32,
    pub muted: u32,
    pub accent: u32,
    pub line: u32,
}

impl Palette {
    fn high_contrast(self) -> bool {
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

    fn tint(self, percent: u32) -> u32 {
        if self.high_contrast() {
            self.sheet
        } else {
            Self::composite(self.sheet, self.ink, percent)
        }
    }

    pub fn well(self) -> u32 {
        self.tint(4)
    }

    pub fn control(self) -> u32 {
        self.tint(8)
    }

    pub fn edge(self) -> u32 {
        // Resolve against the strongest inset so the same opaque boundary
        // also clears 3:1 when a control moves between paper, wells and rows.
        if self == LIGHT {
            Self::composite(self.control(), self.ink, 54)
        } else if self == DARK {
            Self::composite(self.control(), 0xffffff, 36)
        } else {
            self.muted
        }
    }

    pub fn output(self) -> u32 {
        if self == LIGHT {
            0x317a45
        } else if self == DARK {
            0x7cd18f
        } else {
            self.accent
        }
    }

    pub fn on_accent(self) -> u32 {
        self.sheet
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
    sheet: 0xffffff,
    rail: 0xebf5ff,
    ink: 0x24303a,
    muted: 0x5c6b76,
    accent: 0x1f6cb0,
    line: 0xdce4ea,
};
const DARK: Palette = Palette {
    sheet: 0x1c2530,
    rail: 0x233242,
    ink: 0xe7edf3,
    muted: 0xa3afbd,
    accent: 0x82c0ff,
    line: 0x354554,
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

/// Separate paint node: a system appearance change must not recreate a form.
/// NSH caches these static gradients by geometry and stops, not by list row.
pub fn field(colors: Palette) -> View {
    use nsh_core::geometry::{deg, percentage, relative};
    let base = view().absolute().size_full().overflow_hidden();
    let (from, to, sky, sage, mist) = if colors == LIGHT {
        (0xe8f3ff, 0xe5f3e7, 0xd2e7fe, 0xcae5ce, 0xd6edee)
    } else if colors == DARK {
        (0x121a22, 0x0b1f10, 0x1b2b3c, 0x053616, 0x06292b)
    } else {
        return base.bg(rgb(colors.rail));
    };
    let blob = |x, y, tint: u32| {
        view()
            .absolute()
            .left(relative(x))
            .top(relative(y))
            .w(relative(0.92))
            .h(relative(1.24))
            .bg_radial()
            .gradient_from(rgba((tint << 8) | 0xb3))
            .gradient_to(rgba(tint << 8))
            .gradient_to_position(percentage(0.7))
    };
    base.bg_linear(deg(160.))
        .gradient_from(rgb(from))
        .gradient_to(rgb(to))
        .child(blob(-0.34, -0.55, sky))
        .child(blob(0.42, 0.30, sage))
        .child(blob(0.26, -0.39, mist))
}

pub fn sheet(theme: impl Colors) -> View {
    paper(theme, false)
}

pub fn overlay(theme: impl Colors) -> View {
    paper(theme, true)
}

pub fn backdrop(theme: impl Colors) -> View {
    view()
        .size_full()
        .items_center()
        .justify_center()
        .bg(move || {
            rgba(if theme.colors().high_contrast() {
                0
            } else {
                0x10263c38
            })
        })
}

fn paper(theme: impl Colors, raised: bool) -> View {
    view().style_with(move |style| {
        let c = theme.colors();
        let style = style.bg(rgb(c.sheet)).border_1();
        if c.high_contrast() {
            return style.border_color(rgb(c.ink));
        }
        let style = style.rounded(px(20.));
        if c != LIGHT && c != DARK {
            return style.border_color(rgb(c.line));
        }
        let dark = c == DARK;
        let (edge, top, shade) = match (dark, raised) {
            (false, false) => (0xffffffb3, 0xffffff8c, 0x1e3c5a24),
            (false, true) => (0xffffffb3, 0xffffffa6, 0x1e3c5a38),
            (true, false) => (0xffffff14, 0xffffff0f, 0x00000073),
            (true, true) => (0xffffff14, 0xffffff14, 0x00000099),
        };
        let (y, blur, spread) = if raised {
            (24., 64., -24.)
        } else {
            (12., 40., -16.)
        };
        style.border_color(rgba(edge)).shadow([
            nsh_core::BoxShadow {
                offset_y: px(y),
                blur: px(blur),
                spread: px(spread),
                color: nsh_core::Color(shade),
                ..Default::default()
            },
            nsh_core::BoxShadow {
                offset_y: px(1.),
                inset: true,
                color: nsh_core::Color(top),
                ..Default::default()
            },
        ])
    })
}

// The old desktop uses some of these as fills. Here they are also text
// colors, so keep the hues but raise contrast on both sheet and rail.
pub const ACCENTS: [(&str, u32, u32); 15] = [
    ("Rosewater", 0xa6412b, 0xf5dfdb),
    ("Flamingo", 0xb82e2e, 0xf2cece),
    ("Pink", 0xb01c89, 0xf5c2e7),
    ("Mauve", 0x7f2bee, 0xcaa6f7),
    ("Red", 0xc40e35, 0xf38ca9),
    ("Maroon", 0xc11a28, 0xea9eab),
    ("Peach", 0xa73e01, 0xfab285),
    ("Yellow", 0x875612, 0xf9e1ae),
    ("Green", 0x2d711e, 0xa6e3a1),
    ("Teal", 0x116e73, 0x93e1d4),
    ("Sky", 0x026992, 0x89dceb),
    ("Sapphire", 0x156a79, 0x74c6ec),
    ("Blue", 0x0b55ea, 0x89b5fa),
    ("Lavender", 0x2747fc, 0xb4befe),
    ("Violet", 0x5948db, 0x9e90f9),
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

    fn palette(self, system_dark: bool) -> Palette {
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
    for name in locale.iter().copied().chain(platform).chain([
        "Segoe UI Symbol",
        "Apple Symbols",
        "Noto Sans Symbols 2",
    ]) {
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
    use windows::UI::ViewManagement::{AccessibilitySettings, UIColorType, UISettings};

    fn read(
        access: &AccessibilitySettings,
        ui: &UISettings,
    ) -> windows::core::Result<Option<Palette>> {
        if !access.HighContrast()? {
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
    let (Ok(access), Ok(ui)) = (AccessibilitySettings::new(), UISettings::new()) else {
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
    let on_contrast = access.HighContrastChanged(&TypedEventHandler::new(move |_, _| {
        changed.send_replace(());
        Ok(())
    }));
    let handles = (ui.clone(), access.clone());
    cleanup(move || {
        if let Ok(token) = on_color {
            let _ = handles.0.RemoveColorValuesChanged(token);
        }
        if let Ok(token) = on_scale {
            let _ = handles.0.RemoveTextScaleFactorChanged(token);
        }
        if let Ok(token) = on_motion {
            let _ = handles.0.RemoveAnimationsEnabledChanged(token);
        }
        if let Ok(token) = on_contrast {
            let _ = handles.1.RemoveHighContrastChanged(token);
        }
    });
    spawn(async move {
        loop {
            current.set(SystemAppearance {
                contrast: read(&access, &ui).ok().flatten(),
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
        assert!(font_family(&settings, "ja").starts_with("\"Legacy body\", \"Yu Gothic UI\""));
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
        assert_eq!(
            &names[..3],
            [
                "Missing, \"Display\"",
                "Second Font",
                "Microsoft JhengHei UI"
            ]
        );
        assert!(!names.iter().any(|name| name == "System"));
        assert!(family.ends_with("system-ui, sans-serif"));
        settings.interface_font_stack = Some(vec!["\n".into()]);
        assert!(
            font_family(&settings, "zh")
                .starts_with("\"Figtree\", \"Noto Sans SC\", \"Microsoft YaHei UI\"")
        );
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
            palette.sheet,
            palette.well(),
            palette.control(),
            palette.rail,
        ] {
            assert!(ratio(palette.ink, fill) >= 4.5);
            assert!(ratio(palette.edge(), fill) >= 3.);
            assert!(ratio(palette.accent, fill) >= 3.);
        }
        assert!(ratio(palette.muted, palette.well()) >= 4.5);
        assert!(ratio(palette.on_accent(), palette.accent) >= 4.5);
        assert!(ratio(palette.output(), palette.sheet) >= 4.5);
        for ink in [palette.ink, palette.muted, palette.accent] {
            for paper in [palette.sheet, palette.rail] {
                assert!(ratio(ink, paper) >= 4.5);
            }
        }
    }
}
