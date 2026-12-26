//! Host capabilities and file operations shared by desktop shells.
use super::{ensure_ready, read_operation, write_operation};
use crate::error::AppError;
use crate::services::window::{self, PlatformCapabilities, PlatformFeature, RuntimePathsReport};
use crate::state::AppState;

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

pub fn cache_size(state: &AppState) -> Result<u64, AppError> {
    let _lease = read_operation(state)?;
    Ok(window::get_cache_size(&state.paths.data.join("cache")))
}

pub fn clear_cache(state: &AppState) -> Result<u64, AppError> {
    let _lease = write_operation(state)?;
    window::clear_cache(&state.paths.data.join("cache"))
}

pub fn runtime_paths(state: &AppState) -> Result<RuntimePathsReport, AppError> {
    ensure_ready(state)?;
    Ok(window::get_runtime_paths(&state.paths))
}

#[cfg(test)]
mod tests {
    use super::*;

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
