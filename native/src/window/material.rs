//! The host owns one backdrop. Only an accepted request opens the root;
//! neither an NSH attribute nor a DWM response proves foreground pixels.
use crate::design::Palette;
#[cfg(any(windows, test))]
use nsh_core::desktop::Backdrop;
use nsh_core::prelude::{Rgba, rgb, rgba};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(super) use windows::install;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Material {
    Acrylic,
    Solid,
    Inactive,
    HighContrast,
    TransparencyOff,
    EffectsOff,
    Unsupported,
    Failed,
}

impl Material {
    #[cfg(any(windows, test))]
    pub(super) fn transition(self, next: Self) -> Option<Backdrop> {
        match (self == Self::Acrylic, next == Self::Acrylic) {
            // A material name, not a window kind. On Windows NSH maps
            // Popover to GPUI Blurred and Window to a different material.
            (false, true) => Some(Backdrop::Popover),
            (true, false) => Some(Backdrop::None),
            _ => None,
        }
    }

    pub(crate) fn navigation(self, colors: Palette) -> Rgba {
        let fill = rgb(colors.window());
        if self == Self::Acrylic {
            fill.alpha(if colors.sheet < colors.ink {
                0.78
            } else {
                0.76
            })
        } else {
            fill
        }
    }

    pub(crate) fn reading(self, colors: Palette) -> Rgba {
        let fill = rgb(colors.sheet);
        if self == Self::Acrylic {
            fill.alpha(if colors.sheet < colors.ink {
                0.83
            } else {
                0.82
            })
        } else {
            fill
        }
    }

    pub(crate) fn background(self, solid: u32) -> Rgba {
        if self == Self::Acrylic {
            rgba(0)
        } else {
            rgb(solid)
        }
    }
}

#[cfg(any(windows, test))]
#[derive(Clone, Copy)]
pub(super) struct Request {
    pub build: u32,
    pub composited: bool,
    pub native_glass: bool,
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

    pub(super) fn resolve<E>(self, apply: impl FnOnce() -> Result<(), E>) -> Result<Material, E> {
        if let Some(reason) = self.restriction() {
            return Ok(reason);
        }
        if !self.native_glass {
            return Ok(Material::Solid);
        }
        apply()?;
        Ok(Material::Acrylic)
    }
}
