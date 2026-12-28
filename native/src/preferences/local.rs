use prompthub_core::{commands::ensure_ready, error::AppError, state::AppState};
use std::io::Write;

/// Replace a small desktop preference beside the config pointer. Keep the
/// write lease through file sync and replacement.
pub(crate) fn write(
    state: &AppState,
    file: &'static str,
    data: &[u8],
    message: &'static str,
) -> Result<(), AppError> {
    ensure_ready(state)?;
    let _lease = state.admit(true)?;
    let path = state.config_path.with_file_name(file);
    let failure = |_| AppError::io(message);
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().unwrap()).map_err(failure)?;
    temp.write_all(data).map_err(failure)?;
    temp.as_file().sync_all().map_err(failure)?;
    temp.persist(path).map_err(|e| failure(e.error))?;
    Ok(())
}
