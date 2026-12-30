use std::rc::Rc;

use ::windows::{
    Foundation::TypedEventHandler,
    UI::ViewManagement::UISettings,
    Wdk::System::SystemServices::RtlGetVersion,
    Win32::{
        Foundation::{E_FAIL, ERROR_FILE_NOT_FOUND, HWND},
        Graphics::Dwm::{
            DWM_SYSTEMBACKDROP_TYPE, DWMSBT_AUTO, DWMSBT_MAINWINDOW, DWMSBT_TABBEDWINDOW,
            DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
            DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DEFAULT, DwmGetWindowAttribute,
            DwmIsCompositionEnabled, DwmSetWindowAttribute,
        },
        System::{
            Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
            SystemInformation::OSVERSIONINFOW,
        },
        UI::{
            Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
            WindowsAndMessaging::{
                GWL_EXSTYLE, GetWindowLongW, SPI_GETHIGHCONTRAST,
                SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
                WS_EX_NOREDIRECTIONBITMAP,
            },
        },
    },
    core::{BOOL, Error, Result, w},
};
use nsh_core::{desktop::WindowAttributes, element::desktop, prelude::*};
use prompthub_core::models::Settings;

use super::{BackdropPreference, Material, Request};
use crate::{
    design::{Design, Palette},
    window::visible_main_hwnd,
};

fn build_number() -> Result<u32> {
    let mut version = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    // SAFETY: initialized, correctly sized version buffer, borrowed for this call.
    unsafe { RtlGetVersion(&mut version).ok()? };
    Ok(version.dwBuildNumber)
}

/// Queries Windows high-contrast mode via Win32 `SPI_GETHIGHCONTRAST`, avoiding
/// the `CoreWindow`-dependent WinRT `AccessibilitySettings::HighContrastChanged`
/// event which fails with `0x80070490` in desktop Win32 processes.
pub(crate) fn system_high_contrast() -> Result<bool> {
    let mut hc = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    // SAFETY: `cbSize` matches the initialized buffer borrowed for this call.
    unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cbSize,
            Some((&raw mut hc).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )?;
    }
    Ok((hc.dwFlags & HCF_HIGHCONTRASTON).0 != 0)
}

fn transparency_enabled() -> bool {
    let mut value = 0u32;
    let mut bytes = size_of::<u32>() as u32;
    // SAFETY: RRF_RT_REG_DWORD constrains the value to the supplied DWORD.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("EnableTransparency"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut bytes),
        )
    };
    // With no explicit override or on unexpected registry errors, defer to the
    // documented WinRT UISettings.AdvancedEffectsEnabled policy.
    if status == ERROR_FILE_NOT_FOUND {
        return true;
    }
    if let Err(error) = status.ok() {
        eprintln!("PromptHub transparency registry read fallback: {error}");
        return true;
    }
    value != 0
}

fn dwm_backdrop(material: Material) -> Option<DWM_SYSTEMBACKDROP_TYPE> {
    match material {
        Material::Acrylic => Some(DWMSBT_TRANSIENTWINDOW),
        Material::Mica => Some(DWMSBT_MAINWINDOW),
        Material::MicaAlt => Some(DWMSBT_TABBEDWINDOW),
        _ => None,
    }
}

fn request_backdrop(hwnd: HWND, target: Material) -> Result<()> {
    let Some(backdrop) = dwm_backdrop(target) else {
        return Ok(());
    };
    // GPUI Fast only logs a failed backdrop request. Require acceptance
    // on this HWND before opening the client to the system backing.
    // SAFETY: DWM copies the typed scalar during the call.
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&raw const backdrop).cast(),
            size_of_val(&backdrop) as u32,
        )
    }
}

fn restore_window_corners(hwnd: HWND) {
    let corner = DWMWCP_DEFAULT;
    // SAFETY: best-effort restoration of the default window corner preference.
    let _ = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&raw const corner).cast(),
            size_of_val(&corner) as u32,
        )
    };
}

fn read_backdrop(hwnd: HWND) -> Result<DWM_SYSTEMBACKDROP_TYPE> {
    let mut backdrop = DWMSBT_AUTO;
    // SAFETY: DWM fills one typed backdrop value during this call.
    unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            (&raw mut backdrop).cast(),
            size_of_val(&backdrop) as u32,
        )?;
    }
    Ok(backdrop)
}

fn verify_backdrop(hwnd: HWND, expected: Material) -> Result<()> {
    let Some(wanted) = dwm_backdrop(expected) else {
        return Ok(());
    };
    let actual = read_backdrop(hwnd)?;
    if actual == wanted {
        return Ok(());
    }
    // Guard against a superseded queued Backdrop::None clearing the attribute to
    // DWMSBT_AUTO after our effect already re-requested a glass backdrop.
    request_backdrop(hwnd, expected)?;
    let retried = read_backdrop(hwnd)?;
    if retried != wanted {
        return Err(Error::new(
            E_FAIL,
            format!(
                "Window did not retain {expected:?} backdrop (got {})",
                retried.0
            ),
        ));
    }
    Ok(())
}

struct System {
    build: u32,
    ui: UISettings,
}

impl System {
    fn apply(
        &self,
        colors: Palette,
        preference: BackdropPreference,
        active: bool,
    ) -> Result<(Material, bool)> {
        let Some(hwnd) = visible_main_hwnd() else {
            // Hidden or minimizing transition: treat as inactive rather than a
            // permanent DWM failure.
            return Ok((Material::Inactive, false));
        };
        let dark = BOOL::from(colors.sheet < colors.ink);
        // SAFETY: the process-owned visible HWND is queried synchronously.
        // Dark-mode caption sync is best-effort and must not abort material
        // resolution or modal frost eligibility.
        if let Err(error) = unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&raw const dark).cast(),
                size_of_val(&dark) as u32,
            )
        } {
            eprintln!("PromptHub DWM dark mode sync skipped: {error}");
        }
        // The non-composition GPUI swap chain ignores alpha, so it cannot
        // expose a backdrop even on a Windows build which accepts it.
        let composited = unsafe {
            DwmIsCompositionEnabled()?.as_bool()
                && GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_NOREDIRECTIONBITMAP.0 != 0
        };
        let request = Request {
            build: self.build,
            composited,
            native_glass: colors.native_glass(),
            preference,
            active,
            high_contrast: system_high_contrast()? || colors.high_contrast(),
            transparency: transparency_enabled(),
            effects: self.ui.AdvancedEffectsEnabled()?,
        };
        Ok((
            request.resolve(|target| request_backdrop(hwnd, target))?,
            request.frost(),
        ))
    }

    fn observe(&self) -> Signal<()> {
        let changed = signal_with((), SignalEquals::Never);
        let (sender, mut events) = tokio::sync::watch::channel(());
        let effects = sender.clone();
        let on_effects = self
            .ui
            .AdvancedEffectsEnabledChanged(&TypedEventHandler::new(move |_, _| {
                effects.send_replace(());
                Ok(())
            }));
        if let Err(error) = &on_effects {
            eprintln!("PromptHub AdvancedEffectsEnabledChanged listener failed: {error}");
        }
        // GPUI may resync the system caption polarity even when the app has
        // an explicit theme. High-contrast toggles also emit ColorValuesChanged
        // on Win32 desktop processes without requiring CoreWindow.
        let on_colors = self
            .ui
            .ColorValuesChanged(&TypedEventHandler::new(move |_, _| {
                sender.send_replace(());
                Ok(())
            }));
        if let Err(error) = &on_colors {
            eprintln!("PromptHub ColorValuesChanged listener failed: {error}");
        }
        let ui = self.ui.clone();
        cleanup(move || {
            if let Ok(token) = on_effects {
                let _ = ui.RemoveAdvancedEffectsEnabledChanged(token);
            }
            if let Ok(token) = on_colors {
                let _ = ui.RemoveColorValuesChanged(token);
            }
        });
        spawn(async move {
            while events.changed().await.is_ok() {
                changed.set(());
            }
        });
        changed
    }
}

fn failed(stage: &'static str, error: Error) -> Material {
    eprintln!("PromptHub window material failed ({stage}): {error}");
    Material::Failed
}

pub(in crate::window) fn install(
    design: Memo<Design>,
    settings: Signal<Rc<Settings>>,
    material: Signal<Material>,
    frost: Signal<bool>,
    backdrop_supported: Signal<bool>,
) {
    if let Err(error) = bind(design, settings, material, frost, backdrop_supported) {
        material.set(failed("bind", error));
    }
}

fn publish(window: &desktop::WindowRef, material: Signal<Material>, next: Material) {
    let prev = material.get_untracked();
    if let Some(backdrop) = prev.transition(next) {
        let mut patch = WindowAttributes::default();
        patch.backdrop = Some(backdrop);
        window.set(patch);
    }
    if prev == Material::Acrylic
        && next != Material::Acrylic
        && let Some(hwnd) = visible_main_hwnd()
    {
        restore_window_corners(hwnd);
    }
    material.set(next);
}

fn bind(
    design: Memo<Design>,
    settings: Signal<Rc<Settings>>,
    material: Signal<Material>,
    frost: Signal<bool>,
    backdrop_supported: Signal<bool>,
) -> Result<()> {
    let build = build_number()?;
    let supported = build >= 22621;
    backdrop_supported.set(supported);
    if !supported {
        material.set(Material::Unsupported);
        return Ok(());
    }
    let system = System {
        build,
        ui: UISettings::new()?,
    };
    let changed = system.observe();
    let window = desktop::current_window();
    let observed = window.clone();
    let activation = computed(move || {
        observed.state().and_then(|s| {
            (s.visible && !s.minimized).then_some((s.focused, s.display, s.scale_factor))
        })
    });
    let colors = computed(move || design.get().colors);
    let preference = computed(move || settings.with(|s| BackdropPreference::from_settings(s)));
    effect(move || {
        changed.get();
        let active_state = activation.get();
        let current_colors = colors.get();
        let current_pref = preference.get();
        let (next, eligible) = match active_state {
            None => (Material::Inactive, false),
            Some((active, ..)) => system
                .apply(current_colors, current_pref, active)
                .unwrap_or_else(|error| (failed("apply", error), false)),
        };
        frost.set(eligible);
        publish(&window, material, next);
        if next.is_glass() {
            // Wait two frames so NSH's cross-thread DesktopCommand::SetAttributes
            // (with_window -> rt::on_app) settles on the GPUI main thread before
            // reading back DWMWA_SYSTEMBACKDROP_TYPE.
            let window = window.clone();
            let second = Rc::new(std::cell::Cell::new(None::<Spawned<()>>));
            let second_store = second.clone();
            let first = request_animation_frame(move |_| {
                let handle = request_animation_frame(move |_| {
                    if material.get_untracked() != next {
                        return;
                    }
                    if activation
                        .get_untracked()
                        .is_none_or(|(active, ..)| !active)
                    {
                        return;
                    }
                    let Some(hwnd) = visible_main_hwnd() else {
                        return;
                    };
                    if let Err(error) = verify_backdrop(hwnd, next) {
                        publish(&window, material, failed("verify", error));
                    }
                });
                second_store.set(Some(handle));
            });
            cleanup(move || {
                first.cancel();
                if let Some(handle) = second.take() {
                    handle.cancel();
                }
            });
        }
    });
    Ok(())
}

#[cfg(test)]
pub(in crate::window) fn test_observe_smoke() -> Result<()> {
    let _hc = system_high_contrast()?;
    let ui = UISettings::new()?;
    let _effects = ui.AdvancedEffectsEnabled()?;
    let effects_token = ui.AdvancedEffectsEnabledChanged(&TypedEventHandler::new(|_, _| Ok(())))?;
    let color_token = ui.ColorValuesChanged(&TypedEventHandler::new(|_, _| Ok(())))?;
    let remove_effects = ui.RemoveAdvancedEffectsEnabledChanged(effects_token);
    let remove_colors = ui.RemoveColorValuesChanged(color_token);
    remove_effects?;
    remove_colors?;
    Ok(())
}
