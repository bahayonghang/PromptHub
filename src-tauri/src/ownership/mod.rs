//! Stable identity for the desktop and the one-request helper. The selected
//! database may move; the platform application-data root identifies its owner.
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::error::AppError;

#[cfg(unix)]
#[path = "unix.rs"]
pub(crate) mod platform;
#[cfg(windows)]
#[path = "windows.rs"]
pub(crate) mod platform;

#[derive(Debug)]
pub struct Ownership {
    _handle: platform::Handle,
    pub(crate) identity: RootIdentity,
}

pub(crate) fn isolated_base() -> Result<Option<PathBuf>, AppError> {
    let Some(value) = std::env::var_os("PROMPTHUB_TEST_APP_DATA_ROOT") else {
        return Ok(None);
    };
    let root = PathBuf::from(value);
    if !root.is_absolute() || !root.is_dir() {
        return Err(AppError::validation(
            "PROMPTHUB_TEST_APP_DATA_ROOT must be an existing absolute directory.",
        ));
    }
    dunce::canonicalize(root).map(Some).map_err(root_error)
}

pub(crate) fn app_base(
    isolated: Option<PathBuf>,
    platform_default: impl FnOnce() -> Result<PathBuf, AppError>,
) -> Result<PathBuf, AppError> {
    isolated.map_or_else(platform_default, Ok)
}

/// Match Tauri's desktop app_data_dir() without starting a Tauri runtime.
pub fn helper_base() -> Result<PathBuf, AppError> {
    app_base(isolated_base()?, || {
        dirs::data_dir()
            .map(|dir| dir.join(env!("PROMPTHUB_APP_IDENTIFIER")))
            .ok_or_else(|| {
                AppError::io("Could not locate the platform application-data directory.")
            })
    })
}

fn root_error(error: std::io::Error) -> AppError {
    AppError::io(format!(
        "Cannot open the application-data root. Open PromptHub Desktop to initialize it: {error}"
    ))
}

fn identity(base: &Path, user: &str) -> Result<String, AppError> {
    let canonical = dunce::canonicalize(base).map_err(root_error)?;
    let mut digest = Sha256::new();
    digest.update(user.as_bytes());
    digest.update([0]);
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        digest.update(canonical.as_os_str().as_bytes());
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        for unit in canonical.as_os_str().encode_wide() {
            digest.update(unit.to_le_bytes());
        }
    }
    Ok(format!("{:x}", digest.finalize()))
}

pub(crate) fn isolated_instance_id(base: &Path) -> Result<String, AppError> {
    let user = platform::user_id()?;
    // A short bundle identifier also fits macOS's native socket path limit.
    Ok(format!(
        "com.prompthub.fixture.r{}",
        &identity(base, &user)?[..32]
    ))
}

#[derive(Debug, Clone)]
pub(crate) struct RootIdentity {
    pub user: String,
    pub id: String,
}

impl RootIdentity {
    pub fn resolve(base: &Path) -> Result<Self, AppError> {
        let user = platform::user_id()?;
        Ok(Self {
            id: identity(base, &user)?,
            user,
        })
    }

    /// Serialize helper route selection until an offline owner closes its database.
    pub(crate) fn admit_helper(&self) -> Result<platform::Handle, AppError> {
        let gate = format!("{}.helper", self.id);
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if let Some(handle) = platform::try_acquire(&self.user, &gate).map_err(|error| {
                AppError::io(format!("Cannot acquire the helper admission lock: {error}"))
            })? {
                return Ok(handle);
            }
            if Instant::now() >= deadline {
                return Err(AppError::conflict(
                    "Another local helper is still busy. The request was not sent.",
                ));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    pub fn try_acquire(&self) -> Result<Option<Ownership>, AppError> {
        platform::try_acquire(&self.user, &self.id)
            .map(|handle| {
                handle.map(|_handle| Ownership {
                    _handle,
                    identity: self.clone(),
                })
            })
            .map_err(|error| {
                AppError::io(format!(
                    "Cannot acquire PromptHub database ownership: {error}"
                ))
            })
    }
}

pub fn try_acquire(base: &Path) -> Result<Option<Ownership>, AppError> {
    RootIdentity::resolve(base)?.try_acquire()
}
