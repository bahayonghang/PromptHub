use std::path::{Component, Path};

use prompthub_core::{
    commands::{self, settings::settings_update, system},
    error::AppError,
    models::Settings,
    services::window::{self, CloseAction, PlatformFeature},
    state::AppState,
};
use serde_json::json;

pub fn set_close(state: &AppState, action: CloseAction) -> Result<Settings, AppError> {
    settings_update(&json!({"closeAction": action.as_str()}), state)
}

/// The OS registration is independent of the General startup preference.
pub fn set_login(
    state: &AppState,
    enabled: bool,
    register: impl FnOnce(bool) -> Result<bool, AppError>,
) -> Result<(), AppError> {
    system::require_capability(
        state,
        window::probe_capabilities(),
        PlatformFeature::AutoLaunch,
    )?;
    let _lease = state.admit(true)?;
    if register(enabled)? != enabled {
        return Err(AppError::conflict(
            "Login registration changed before verification",
        ));
    }
    Ok(())
}

pub fn notify(
    state: &AppState,
    title: &str,
    body: &str,
    deliver: impl FnOnce(&window::NotificationPayload) -> Result<(), AppError>,
) -> Result<(), AppError> {
    system::require_capability(
        state,
        window::probe_capabilities(),
        PlatformFeature::Notifications,
    )?;
    let _lease = state.admit(false)?;
    deliver(&window::validate_notification(title, body)?)
}

pub fn open(
    state: &AppState,
    path: &Path,
    reveal: impl FnOnce(&Path) -> Result<(), AppError>,
) -> Result<(), AppError> {
    commands::ensure_ready(state)?;
    let _lease = state.admit(false)?;
    // An outside alias pointing back into the library is not an allowed input.
    // Core separately checks the resolved destination and both executable suffixes.
    let roots = &state.paths;
    if !path.is_absolute()
        || path.components().any(|part| part == Component::ParentDir)
        || ![
            &roots.data,
            &roots.media,
            &roots.rule,
            &roots.backup,
            &roots.log,
        ]
        .iter()
        .any(|root| path.starts_with(root))
    {
        return Err(AppError::validation("Not a runtime path"));
    }
    window::open_runtime_path(path, roots, reveal)
}
