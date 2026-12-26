use std::sync::atomic::Ordering;

use crate::error::AppError;
use crate::services::sync::{
    self, BackupEntry, ConnectionTestResult, ExportResult, ExportScope, RestoreResult, S3Config,
    WebDavConfig,
};
use crate::state::AppState;

use super::{
    allow_private_network, ensure_ready, read_operation, write_operation, CommandRuntimeState,
};

pub async fn sync_webdav_test(
    config: WebDavConfig,
    state: &AppState,
) -> Result<ConnectionTestResult, AppError> {
    ensure_ready(state)?;
    sync::webdav_test(&config, allow_private_network(state)).await
}

pub async fn sync_s3_test(
    config: S3Config,
    state: &AppState,
) -> Result<ConnectionTestResult, AppError> {
    ensure_ready(state)?;
    sync::s3_test(&config, allow_private_network(state)).await
}

pub fn sync_export_zip(
    scope: ExportScope,
    state: &AppState,
    runtime: &CommandRuntimeState,
) -> Result<ExportResult, AppError> {
    write_operation(state).and_then(|_lease| {
        runtime.export_cancel.store(false, Ordering::Release);
        let dest = state
            .paths
            .backup
            .join(format!("export-{}.zip", crate::storage::time::now_millis()));
        sync::export_zip(&state.paths, &scope, &dest, &runtime.export_cancel)
    })
}

pub fn sync_export_cancel(state: &AppState, runtime: &CommandRuntimeState) -> Result<(), AppError> {
    ensure_ready(state).map(|_| {
        runtime.export_cancel.store(true, Ordering::Release);
    })
}

pub fn sync_backup_create(state: &AppState) -> Result<BackupEntry, AppError> {
    write_operation(state)
        .and_then(|_lease| sync::backup_create(&state.paths.data, &state.paths.backup))
}

pub fn sync_backup_list(state: &AppState) -> Result<Vec<BackupEntry>, AppError> {
    read_operation(state).and_then(|_lease| sync::backup_list(&state.paths.backup))
}

pub fn restore_backup(state: &AppState, id: &str) -> Result<RestoreResult, AppError> {
    super::data_path::replace_active(state, || {
        sync::backup_restore_for_handoff(&state.paths.data, &state.paths.backup, id)
    })
}

pub fn sync_backup_delete(id: String, state: &AppState) -> Result<(), AppError> {
    write_operation(state).and_then(|_lease| sync::backup_delete(&state.paths.backup, &id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::startup::{ensure_directories, resolve_runtime_paths, run_startup};
    use crate::error::ErrorCode;
    use crate::services::data_path;
    use tempfile::TempDir;

    #[test]
    fn backup_restore_unloads_pool_and_restores() {
        let tmp = TempDir::new().unwrap();
        let paths = resolve_runtime_paths(tmp.path());
        ensure_directories(&paths).unwrap();
        let state = AppState::new(paths);
        run_startup(&state).unwrap();

        let entry = sync::backup_create(&state.paths.data, &state.paths.backup).unwrap();
        std::fs::write(state.paths.data.join("marker.txt"), b"LIVE").unwrap();

        let result = restore_backup(&state, &entry.id).unwrap();
        assert!(result.restart_required);
        assert!(state.is_ready());
        assert!(state.pool.lock().unwrap().is_some());
        assert_eq!(
            state.access_phase(),
            crate::state::AccessPhase::PendingRestart
        );
        assert!(
            super::super::data_path::status(&state)
                .unwrap()
                .restart_required
        );
        assert!(super::super::conn(&state).is_err());
        assert!(super::super::read_conn(&state).is_ok());
        assert!(!state.paths.data.join("marker.txt").exists());
        assert!(data_path::database_path(&state.paths).is_file());
    }

    #[test]
    fn backup_restore_unknown_id_reopens_pool() {
        let tmp = TempDir::new().unwrap();
        let paths = resolve_runtime_paths(tmp.path());
        ensure_directories(&paths).unwrap();
        let state = AppState::new(paths);
        run_startup(&state).unwrap();

        let err = restore_backup(&state, "nope").unwrap_err();
        assert_eq!(err.code, ErrorCode::NotFound);
        assert!(state.is_ready());
        assert!(state.pool.lock().unwrap().is_some());
        assert!(data_path::database_path(&state.paths).is_file());
    }
}
