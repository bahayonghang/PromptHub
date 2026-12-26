use std::time::Duration;

use nsh_core::prelude::*;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication, NSWorkspace};
use objc2_foundation::NSArray;

use super::SystemAppearance;

pub(super) fn system_appearance() -> Signal<SystemAppearance> {
    let current = signal(SystemAppearance::default());
    let refresh = move || {
        spawn(async move {
            if let Ok(Some(next)) = nsh_core::element::run_on_main_thread(snapshot).await
                && current.get_untracked() != next
            {
                current.set(next);
            }
        });
    };
    refresh();
    // NSH cancels the timer with its window. AppKit objects never leave the main thread.
    set_interval(Duration::from_secs(1), refresh);
    current
}

fn snapshot() -> Option<SystemAppearance> {
    let main = MainThreadMarker::new()?;
    let app = NSApplication::sharedApplication(main);
    let workspace = NSWorkspace::sharedWorkspace();
    // SAFETY: these immutable AppKit constants are available on every supported macOS.
    let (light, dark) = unsafe { (NSAppearanceNameAqua, NSAppearanceNameDarkAqua) };
    let names = NSArray::from_slice(&[light, dark]);
    let scheme = app
        .effectiveAppearance()
        .bestMatchFromAppearancesWithNames(&names)
        .map(|name| name.isEqualToString(dark));
    Some(SystemAppearance::desktop(
        scheme,
        workspace.accessibilityDisplayShouldIncreaseContrast(),
        Some(workspace.accessibilityDisplayShouldReduceMotion()),
        None,
    ))
}
