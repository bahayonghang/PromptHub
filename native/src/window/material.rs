//! The host owns one backdrop. Only an accepted request opens the root;
//! neither an NSH attribute nor a DWM response proves foreground pixels.
use crate::design::Palette;
#[cfg(any(windows, test))]
use nsh_core::desktop::Backdrop;
use nsh_core::prelude::{Rgba, rgb, rgba};
use prompthub_core::models::Settings;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(super) use windows::install;
#[cfg(windows)]
pub(crate) use windows::system_high_contrast;
#[cfg(all(windows, test))]
pub(super) use windows::test_observe_smoke;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum BackdropPreference {
    #[default]
    Acrylic,
    Mica,
    MicaAlt,
    Solid,
}

impl BackdropPreference {
    pub(crate) fn from_settings(settings: &Settings) -> Self {
        match settings.window_backdrop.as_deref() {
            Some("mica") => Self::Mica,
            Some("mica_alt") => Self::MicaAlt,
            Some("solid") => Self::Solid,
            _ => Self::Acrylic,
        }
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Acrylic => "acrylic",
            Self::Mica => "mica",
            Self::MicaAlt => "mica_alt",
            Self::Solid => "solid",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Material {
    Acrylic,
    Mica,
    MicaAlt,
    Solid,
    Inactive,
    HighContrast,
    TransparencyOff,
    EffectsOff,
    Unsupported,
    Failed,
}

impl Material {
    pub(crate) fn is_glass(self) -> bool {
        matches!(self, Self::Acrylic | Self::Mica | Self::MicaAlt)
    }

    #[cfg(any(windows, test))]
    fn backdrop(self) -> Backdrop {
        match self {
            // Material names, not window kinds. On Windows NSH maps Popover to
            // GPUI Blurred (Acrylic), Window to Mica, and Sidebar to Mica Alt.
            Self::Acrylic => Backdrop::Popover,
            Self::Mica => Backdrop::Window,
            Self::MicaAlt => Backdrop::Sidebar,
            _ => Backdrop::None,
        }
    }

    #[cfg(any(windows, test))]
    pub(super) fn transition(self, next: Self) -> Option<Backdrop> {
        let from = self.backdrop();
        let to = next.backdrop();
        (from != to).then_some(to)
    }

    pub(crate) fn navigation(self, colors: Palette) -> Rgba {
        let fill = rgb(colors.window());
        let dark = colors.sheet < colors.ink;
        match self {
            Self::Acrylic => fill.alpha(if dark { 0.38 } else { 0.36 }),
            Self::Mica | Self::MicaAlt => fill.alpha(0.12),
            _ => fill,
        }
    }

    pub(crate) fn reading(self, colors: Palette) -> Rgba {
        let fill = rgb(colors.sheet);
        let dark = colors.sheet < colors.ink;
        match self {
            Self::Acrylic => fill.alpha(if dark { 0.60 } else { 0.58 }),
            Self::Mica | Self::MicaAlt => fill.alpha(if dark { 0.48 } else { 0.52 }),
            _ => fill,
        }
    }

    pub(crate) fn background(self, solid: u32) -> Rgba {
        if self.is_glass() { rgba(0) } else { rgb(solid) }
    }
}

#[cfg(any(windows, test))]
#[derive(Clone, Copy)]
pub(super) struct Request {
    pub build: u32,
    pub composited: bool,
    pub native_glass: bool,
    pub preference: BackdropPreference,
    pub active: bool,
    pub high_contrast: bool,
    pub transparency: bool,
    pub effects: bool,
}

#[cfg(any(windows, test))]
impl Request {
    fn restriction(self) -> Option<Material> {
        if self.build < 22621 || !self.composited {
            Some(Material::Unsupported)
        } else if self.high_contrast {
            Some(Material::HighContrast)
        } else if !self.transparency {
            Some(Material::TransparencyOff)
        } else if !self.effects {
            Some(Material::EffectsOff)
        } else if !self.active {
            Some(Material::Inactive)
        } else {
            None
        }
    }

    pub(super) fn frost(self) -> bool {
        self.restriction().is_none()
    }

    pub(super) fn resolve<E>(
        self,
        apply: impl FnOnce(Material) -> Result<(), E>,
    ) -> Result<Material, E> {
        if let Some(reason) = self.restriction() {
            return Ok(reason);
        }
        if !self.native_glass {
            return Ok(Material::Solid);
        }
        let target = match self.preference {
            BackdropPreference::Acrylic => Material::Acrylic,
            BackdropPreference::Mica => Material::Mica,
            BackdropPreference::MicaAlt => Material::MicaAlt,
            BackdropPreference::Solid => return Ok(Material::Solid),
        };
        apply(target)?;
        Ok(target)
    }
}
