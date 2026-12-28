//! The host owns one backdrop. Only an accepted request opens the root;
//! neither an NSH attribute nor a DWM response proves foreground pixels.
#[cfg(any(windows, test))]
use nsh_core::desktop::Backdrop;
use nsh_core::prelude::{Rgba, rgb, rgba};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(super) use windows::install;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Material {
    Mica,
    Solid,
    Unsupported,
    Failed,
}

impl Material {
    #[cfg(any(windows, test))]
    pub(super) fn transition(self, next: Self) -> Option<Backdrop> {
        match (self == Self::Mica, next == Self::Mica) {
            (false, true) => Some(Backdrop::Window),
            (true, false) => Some(Backdrop::None),
            _ => None,
        }
    }

    pub(super) fn background(self, solid: u32) -> Rgba {
        if self == Self::Mica {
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
    pub(super) fn frost(self) -> bool {
        self.build >= 22621
            && self.composited
            && self.active
            && !self.high_contrast
            && self.transparency
            && self.effects
    }

    pub(super) fn resolve<E>(self, apply: impl FnOnce() -> Result<(), E>) -> Result<Material, E> {
        if self.build < 22621 || !self.composited {
            return Ok(Material::Unsupported);
        }
        if !self.native_glass || !self.frost() {
            return Ok(Material::Solid);
        }
        apply()?;
        Ok(Material::Mica)
    }
}
