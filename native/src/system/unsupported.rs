use std::path::Path;

use prompthub_core::{
    error::AppError,
    services::window::{NotificationPayload, PlatformFeature, capability_unavailable_error},
};

pub fn login_status() -> Result<bool, AppError> {
    Err(capability_unavailable_error(PlatformFeature::AutoLaunch))
}

pub fn set_login(_: bool) -> Result<bool, AppError> {
    Err(capability_unavailable_error(PlatformFeature::AutoLaunch))
}

pub fn notify(_: &NotificationPayload) -> Result<(), AppError> {
    Err(capability_unavailable_error(PlatformFeature::Notifications))
}

pub fn reveal(_: &Path) -> Result<(), AppError> {
    Err(AppError::capability_unavailable(
        "No native file manager integration",
    ))
}
