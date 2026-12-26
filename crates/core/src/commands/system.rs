//! Host capabilities and file operations shared by desktop shells.
use super::{ensure_ready, read_operation, write_operation};
use crate::error::AppError;
use crate::services::window::{self, PlatformCapabilities, PlatformFeature, RuntimePathsReport};
use crate::state::{AppState, AuthorizationSnapshot};

pub fn require_capability(
    state: &AppState,
    capabilities: PlatformCapabilities,
    feature: PlatformFeature,
) -> Result<(), AppError> {
    ensure_ready(state)?;
    if !capabilities.is_available(feature) {
        return Err(window::capability_unavailable_error(feature));
    }
    Ok(())
}

enum CacheAccess {
    Read,
    Write(Option<AuthorizationSnapshot>),
}

fn with_cache(
    state: &AppState,
    access: CacheAccess,
    operation: impl FnOnce(&window::CacheDirectory) -> Result<u64, AppError>,
) -> Result<u64, AppError> {
    let _lease = match access {
        CacheAccess::Read => read_operation(state)?,
        CacheAccess::Write(_) => write_operation(state)?,
    };
    if let CacheAccess::Write(Some(snapshot)) = access {
        if snapshot != state.authorization_snapshot()? {
            return Err(AppError::unauthorized(
                "The library changed during confirmation",
            ));
        }
    }
    let Some(cache) = window::CacheDirectory::open(state.paths.data.join("cache"))? else {
        return Ok(0);
    };
    operation(&cache)
}

pub fn cache_size(state: &AppState) -> Result<u64, AppError> {
    with_cache(state, CacheAccess::Read, |cache| Ok(cache.size()))
}

/// The Runtime Bridge reports bytes freed (Req 20.8).
pub fn clear_cache(state: &AppState) -> Result<u64, AppError> {
    with_cache(state, CacheAccess::Write(None), |cache| {
        let freed = cache.size();
        cache.clear()?;
        Ok(freed)
    })
}

/// A delayed confirmation is bound to its library. Refresh the remaining
/// byte count before releasing either the directory guard or the write lease.
pub fn clear_cache_confirmed(
    state: &AppState,
    confirmation: AuthorizationSnapshot,
) -> Result<u64, AppError> {
    with_cache(state, CacheAccess::Write(Some(confirmation)), |cache| {
        cache.clear()?;
        Ok(cache.size())
    })
}

pub fn runtime_paths(state: &AppState) -> Result<RuntimePathsReport, AppError> {
    ensure_ready(state)?;
    Ok(window::get_runtime_paths(&state.paths))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::RuntimePaths;
    use std::{fs, time::Duration};

    fn cache_library() -> (tempfile::TempDir, AppState) {
        let root = tempfile::tempdir().unwrap();
        let state = AppState::new(RuntimePaths {
            data: root.path().to_owned(),
            ..Default::default()
        });
        state.set_ready(true);
        (root, state)
    }

    #[cfg(any(windows, unix))]
    #[test]
    fn cache_commands_reject_redirected_directories_without_touching_the_target() {
        let (root, state) = cache_library();
        let outside = root.path().join("outside");
        fs::create_dir(&outside).unwrap();
        let protected = outside.join("keep");
        fs::write(&protected, b"keep").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&outside, root.path().join("cache")).unwrap();
        #[cfg(windows)]
        assert!(std::process::Command::new("cmd.exe")
            .args(["/d", "/c", "mklink", "/J", "cache", "outside"])
            .current_dir(root.path())
            .output()
            .unwrap()
            .status
            .success());

        let consent = state.authorization_snapshot().unwrap();
        for result in [
            cache_size(&state),
            clear_cache(&state),
            clear_cache_confirmed(&state, consent),
        ] {
            assert_eq!(result.unwrap_err().code_str(), "VALIDATION");
        }
        assert_eq!(fs::read(protected).unwrap(), b"keep");
    }

    #[test]
    fn missing_cache_is_empty_and_never_created() {
        let (root, state) = cache_library();
        assert_eq!(cache_size(&state).unwrap(), 0);
        assert_eq!(clear_cache(&state).unwrap(), 0);
        assert!(!root.path().join("cache").exists());
    }

    #[test]
    fn cache_operations_hold_admission_and_pin_the_windows_directory_until_completion() {
        let (root, state) = cache_library();
        let dir = root.path().join("cache");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("entry"), b"live").unwrap();
        let consent = state.authorization_snapshot().unwrap();
        for access in [
            CacheAccess::Read,
            CacheAccess::Write(None),
            CacheAccess::Write(Some(consent)),
        ] {
            let bytes = with_cache(&state, access, |cache| {
                assert!(state.begin_handoff(Duration::ZERO).is_err());
                #[cfg(windows)]
                assert!(fs::rename(&dir, root.path().join("swapped")).is_err());
                Ok(cache.size())
            })
            .unwrap();
            assert_eq!(bytes, 4);
        }
        state
            .begin_handoff(Duration::ZERO)
            .unwrap()
            .pending_restart();
        assert_eq!(clear_cache(&state).unwrap_err().code_str(), "CONFLICT");
        assert_eq!(cache_size(&state).unwrap(), 4);
        fs::rename(dir, root.path().join("released")).unwrap();
    }

    #[test]
    fn cache_confirmation_expires_after_lock_and_immediate_unlock() {
        let (root, state) = cache_library();
        let dir = root.path().join("cache");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("entry"), b"keep").unwrap();
        state
            .encryption
            .lock()
            .unwrap()
            .replace_key(Some(vec![1; 32]));
        let consent = state.authorization_snapshot().unwrap();
        state.encryption.lock().unwrap().replace_key(None);
        state
            .encryption
            .lock()
            .unwrap()
            .replace_key(Some(vec![1; 32]));

        let error = clear_cache_confirmed(&state, consent).unwrap_err();
        assert_eq!(error.code_str(), "UNAUTHORIZED");
        assert_eq!(cache_size(&state).unwrap(), 4);
        let current = state.authorization_snapshot().unwrap();
        assert_eq!(clear_cache_confirmed(&state, current).unwrap(), 0);
        assert_eq!(fs::read_dir(dir).unwrap().count(), 0);
    }

    #[test]
    fn cache_clear_reports_freed_bytes_and_preserves_the_directory() {
        let (root, state) = cache_library();
        let dir = root.path().join("cache");
        fs::create_dir_all(dir.join("sub")).unwrap();
        fs::write(dir.join("a.bin"), [0u8; 10]).unwrap();
        fs::write(dir.join("sub/b.bin"), [0u8; 25]).unwrap();
        assert_eq!(cache_size(&state).unwrap(), 35);
        assert_eq!(clear_cache(&state).unwrap(), 35);
        assert_eq!(fs::read_dir(dir).unwrap().count(), 0);
        assert_eq!(cache_size(&state).unwrap(), 0);
    }

    #[test]
    fn admission_precedes_capability_denial() {
        let state = AppState::default();
        let require =
            |available| require_capability(&state, available, PlatformFeature::Notifications);
        assert_eq!(
            require(PlatformCapabilities::ALL_AVAILABLE)
                .unwrap_err()
                .code_str(),
            "INTERNAL"
        );
        state.set_ready(true);
        assert_eq!(
            require(PlatformCapabilities::NONE_AVAILABLE)
                .unwrap_err()
                .code_str(),
            "CAPABILITY_UNAVAILABLE"
        );
        require(PlatformCapabilities::ALL_AVAILABLE).unwrap();
    }
}
