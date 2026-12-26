use nsh_core::prelude::*;

/// Opaque equivalents of the desktop's Airy Glass reading surfaces.
#[derive(Clone, Copy, PartialEq)]
pub struct Palette {
    pub sheet: u32,
    pub rail: u32,
    pub ink: u32,
    pub muted: u32,
    pub accent: u32,
    pub line: u32,
}

const LIGHT: Palette = Palette {
    sheet: 0xffffff,
    rail: 0xebf5ff,
    ink: 0x24303a,
    muted: 0x52616d,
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

#[derive(Clone, Copy, PartialEq)]
pub struct Design {
    pub colors: Palette,
    pub enlarged: bool,
    pub reduced_motion: bool,
}

pub fn system_design() -> Memo<Design> {
    let contrast = contrast_colors();
    computed(move || Design {
        colors: contrast
            .get()
            .unwrap_or_else(|| if dark() { DARK } else { LIGHT }),
        // NSH already scales text. Reflow the row instead of scaling it twice.
        enlarged: font_scale() > 1.0,
        reduced_motion: reduce_motion(),
    })
}

#[cfg(windows)]
fn contrast_colors() -> Signal<Option<Palette>> {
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

    let current = signal(None);
    let (Ok(access), Ok(ui)) = (AccessibilitySettings::new(), UISettings::new()) else {
        return current;
    };
    let (changed, mut events) = tokio::sync::watch::channel(());
    let colors = changed.clone();
    let on_color = ui.ColorValuesChanged(&TypedEventHandler::new(move |_, _| {
        colors.send_replace(());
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
        if let Ok(token) = on_contrast {
            let _ = handles.1.RemoveHighContrastChanged(token);
        }
    });
    spawn(async move {
        loop {
            if let Ok(colors) = read(&access, &ui) {
                current.set(colors);
            }
            if events.changed().await.is_err() {
                break;
            }
        }
    });
    current
}

#[cfg(not(windows))]
fn contrast_colors() -> Signal<Option<Palette>> {
    signal(None)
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
    fn text_and_keyboard_focus_remain_legible_on_both_surfaces() {
        for palette in [LIGHT, DARK] {
            for ink in [palette.ink, palette.muted, palette.accent] {
                for paper in [palette.sheet, palette.rail] {
                    let a = luminance(ink);
                    let b = luminance(paper);
                    assert!((a.max(b) + 0.05) / (a.min(b) + 0.05) >= 4.5);
                }
            }
        }
    }
}
