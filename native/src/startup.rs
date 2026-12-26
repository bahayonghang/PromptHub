use std::path::Path;
use std::sync::Arc;

use prompthub_core::commands::startup::{run_startup, state_from_base};
use prompthub_core::error::AppError;
use prompthub_core::state::AppState;

/// Open the library on a background thread. The returned state retains root ownership.
pub fn open(base: &Path) -> Result<Arc<AppState>, AppError> {
    let state = state_from_base(base);
    run_startup(&state)?;
    Ok(Arc::new(state))
}
