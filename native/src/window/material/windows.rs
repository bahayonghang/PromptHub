use ::windows::{
    Foundation::TypedEventHandler,
    UI::ViewManagement::{AccessibilitySettings, UISettings},
    Wdk::System::SystemServices::RtlGetVersion,
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, HWND},
        Graphics::Dwm::{
            DWMSBT_MAINWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
            DwmIsCompositionEnabled, DwmSetWindowAttribute,
        },
        System::{
            Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
            SystemInformation::OSVERSIONINFOW,
        },
        UI::WindowsAndMessaging::{GWL_EXSTYLE, GetWindowLongW, WS_EX_NOREDIRECTIONBITMAP},
    },
    core::{BOOL, Error, Result, w},
};
use nsh_core::{desktop::WindowAttributes, element::desktop, prelude::*};

use super::{Material, Request};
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

fn transparency_enabled() -> Result<bool> {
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
    // With no explicit override, the WinRT advanced-effects policy decides.
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(true);
    }
    status.ok()?;
    Ok(value != 0)
}

fn request_mica(hwnd: HWND) -> Result<()> {
    // GPUI Fast discards the DWM HRESULT for Mica. Check the same
    // request on this HWND before letting the adapter expose its alpha.
    let backdrop = DWMSBT_MAINWINDOW;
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

struct System {
    build: u32,
    access: AccessibilitySettings,
    ui: UISettings,
}

impl System {
    fn apply(&self, colors: Palette, active: bool) -> Result<(Material, bool)> {
        let hwnd = visible_main_hwnd().ok_or_else(|| {
            Error::new(
                ::windows::Win32::Foundation::E_HANDLE,
                "Visible PromptHub window not found",
            )
        })?;
        let dark = BOOL::from(colors.sheet < colors.ink);
        // SAFETY: the process-owned visible HWND is queried synchronously.
        // The non-composition GPUI swap chain ignores alpha, so it cannot
        // expose a backdrop even on a Windows build which accepts Mica.
        let composited = unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                (&raw const dark).cast(),
                size_of_val(&dark) as u32,
            )?;
            DwmIsCompositionEnabled()?.as_bool()
                && GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_NOREDIRECTIONBITMAP.0 != 0
        };
        let request = Request {
            build: self.build,
            composited,
            native_glass: colors.native_glass(),
            active,
            high_contrast: self.access.HighContrast()?,
            transparency: transparency_enabled()?,
            effects: self.ui.AdvancedEffectsEnabled()?,
        };
        Ok((request.resolve(|| request_mica(hwnd))?, request.frost()))
    }

    fn observe(&self) -> Result<Signal<()>> {
        let changed = signal_with((), SignalEquals::Never);
        let (sender, mut events) = tokio::sync::watch::channel(());
        let effects = sender.clone();
        let token = self
            .ui
            .AdvancedEffectsEnabledChanged(&TypedEventHandler::new(move |_, _| {
                effects.send_replace(());
                Ok(())
            }))?;
        let ui = self.ui.clone();
        cleanup(move || {
            let _ = ui.RemoveAdvancedEffectsEnabledChanged(token);
        });
        // GPUI may resync the system caption polarity even when the app has
        // an explicit theme. Reapply that choice on system color changes.
        let token = self
            .ui
            .ColorValuesChanged(&TypedEventHandler::new(move |_, _| {
                sender.send_replace(());
                Ok(())
            }))?;
        let ui = self.ui.clone();
        cleanup(move || {
            let _ = ui.RemoveColorValuesChanged(token);
        });
        spawn(async move {
            while events.changed().await.is_ok() {
                changed.set(());
            }
        });
        Ok(changed)
    }
}

fn failed(error: Error) -> Material {
    eprintln!("PromptHub window material failed: {error}");
    Material::Failed
}

pub(in crate::window) fn install(
    design: Memo<Design>,
    material: Signal<Material>,
    frost: Signal<bool>,
) {
    if let Err(error) = bind(design, material, frost) {
        material.set(failed(error));
    }
}

fn bind(design: Memo<Design>, material: Signal<Material>, frost: Signal<bool>) -> Result<()> {
    let build = build_number()?;
    if build < 22621 {
        material.set(Material::Unsupported);
        return Ok(());
    }
    let system = System {
        build,
        access: AccessibilitySettings::new()?,
        ui: UISettings::new()?,
    };
    let changed = system.observe()?;
    let window = desktop::current_window();
    let observed = window.clone();
    let activation = computed(move || {
        observed
            .state()
            .and_then(|s| (s.visible && !s.minimized).then_some(s.focused))
    });
    let colors = computed(move || design.get().colors);
    effect(move || {
        changed.get();
        let (next, eligible) = match activation.get() {
            None => (Material::Solid, false),
            Some(active) => system
                .apply(colors.get(), active)
                .unwrap_or_else(|error| (failed(error), false)),
        };
        if let Some(backdrop) = material.get_untracked().transition(next) {
            // Backdrop::Window both disables NSH's full-window fill and
            // selects GPUI's MicaBackdrop (transparent D3D clear). None
            // restores opaque paint and clears the previous DWM backdrop.
            let mut patch = WindowAttributes::default();
            patch.backdrop = Some(backdrop);
            window.set(patch);
        }
        frost.set(eligible);
        material.set(next);
    });
    Ok(())
}
