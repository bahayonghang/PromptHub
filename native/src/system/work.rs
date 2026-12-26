use std::path::{Component, Path};

use prompthub_core::{
    commands::{self, settings::settings_update, system},
    error::AppError,
    models::Settings,
    services::window::{self, CloseAction, PlatformFeature},
    state::{AppState, AuthorizationSnapshot},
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

pub fn with_cache(
    state: &AppState,
    confirmation: Option<AuthorizationSnapshot>,
    operation: impl FnOnce(&Path) -> Result<u64, AppError>,
) -> Result<u64, AppError> {
    commands::ensure_ready(state)?;
    let _lease = state.admit(confirmation.is_some())?;
    if let Some(snapshot) = confirmation
        && snapshot != state.authorization_snapshot()?
    {
        return Err(AppError::unauthorized(
            "The library changed during confirmation",
        ));
    }
    let path = state.paths.data.join("cache");
    let unreadable = |_| AppError::io("Cannot inspect the cache directory");
    let invalid = || AppError::validation("Cache must be an ordinary directory");
    #[cfg(windows)]
    let _guard = {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        use windows::Win32::Storage::FileSystem::{
            FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
            FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_SHARE_READ,
        };
        // Pin the directory without write/delete sharing until the last cache
        // operation finishes. Neither follow a junction nor permit a swap.
        let handle = match std::fs::File::options()
            .access_mode((FILE_READ_ATTRIBUTES | FILE_LIST_DIRECTORY).0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0 | FILE_FLAG_BACKUP_SEMANTICS.0)
            .share_mode(FILE_SHARE_READ.0)
            .open(&path)
        {
            Ok(handle) => handle,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
            Err(e) => return Err(unreadable(e)),
        };
        let info = handle.metadata().map_err(unreadable)?;
        if !info.is_dir() || info.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return Err(invalid());
        }
        handle
    };
    #[cfg(not(windows))]
    match path.symlink_metadata() {
        Ok(info) if !info.is_dir() => return Err(invalid()),
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(unreadable(e)),
    }
    operation(&path)
}
