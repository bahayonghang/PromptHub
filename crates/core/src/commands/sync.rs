use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};

use crate::error::AppError;
use crate::services::sync::{
    self, BackupEntry, ConnectionTestResult, ExportResult, ExportScope, RestoreResult, S3Config,
    WebDavConfig,
};
use crate::state::{AppState, OperationLease, RuntimePaths};

use super::{
    allow_private_network, ensure_ready, read_operation, write_operation, CommandRuntimeState,
};

pub async fn sync_webdav_test(
    config: WebDavConfig,
    state: &AppState,
) -> Result<ConnectionTestResult, AppError> {
    let _lease = read_operation(state)?;
    sync::webdav_test(&config, allow_private_network(state)).await
}

pub async fn sync_s3_test(
    config: S3Config,
    state: &AppState,
) -> Result<ConnectionTestResult, AppError> {
    let _lease = read_operation(state)?;
    sync::s3_test(&config, allow_private_network(state)).await
}

/// A handle addresses only the originating operation, never a later retry.
#[derive(Clone)]
pub struct ExportCancellation(Weak<AtomicBool>);

impl ExportCancellation {
    pub fn cancel(&self) {
        if let Some(flag) = self.0.upgrade() {
            flag.store(true, Ordering::Release);
        }
    }
}

pub struct ExportJob {
    paths: RuntimePaths,
    scope: ExportScope,
    cancel: Arc<AtomicBool>,
    _lease: OperationLease,
}

impl ExportJob {
    pub fn cancellation(&self) -> ExportCancellation {
        ExportCancellation(Arc::downgrade(&self.cancel))
    }

    /// Move the admitted job to a blocking worker, including its lease.
    pub fn run(self) -> Result<ExportResult, AppError> {
        let dest = self.paths.backup.join(format!(
            "export-{}-{}.zip",
            crate::storage::time::now_millis(),
            uuid::Uuid::new_v4()
        ));
        sync::export_zip(&self.paths, &self.scope, &dest, &self.cancel)
    }
}

/// Reserve before dispatch so even immediate cancellation reaches this job.
/// Only the job owns a strong reference between calls; dropping it frees the slot.
pub fn begin_export(
    scope: ExportScope,
    state: &AppState,
    runtime: &CommandRuntimeState,
) -> Result<ExportJob, AppError> {
    let lease = write_operation(state)?;
    let mut slot = crate::logging::lock_mutex(&runtime.export_cancel, "active export")?;
    if slot.strong_count() != 0 {
        return Err(AppError::conflict("an export is already running"));
    }
    let cancel = Arc::new(AtomicBool::new(false));
    *slot = Arc::downgrade(&cancel);
    Ok(ExportJob {
        paths: state.paths.clone(),
        scope,
        cancel,
        _lease: lease,
    })
}

pub fn sync_export_zip(
    scope: ExportScope,
    state: &AppState,
    runtime: &CommandRuntimeState,
) -> Result<ExportResult, AppError> {
    begin_export(scope, state, runtime)?.run()
}

pub fn sync_export_cancel(state: &AppState, runtime: &CommandRuntimeState) -> Result<(), AppError> {
    ensure_ready(state)?;
    let slot = crate::logging::lock_mutex(&runtime.export_cancel, "active export")?;
    ExportCancellation(slot.clone()).cancel();
    Ok(())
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

    #[tokio::test]
    async fn transfer_pending_probe_keeps_lease_until_the_request_is_dropped() {
        use crate::commands::settings::settings_update;
        use std::time::Duration;

        let tmp = TempDir::new().unwrap();
        let paths = resolve_runtime_paths(tmp.path());
        ensure_directories(&paths).unwrap();
        let state = AppState::new(paths);
        run_startup(&state).unwrap();
        settings_update(&serde_json::json!({"allowPrivateNetwork": true}), &state).unwrap();
        let peer = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let config = WebDavConfig {
            url: format!("http://{}", peer.local_addr().unwrap()),
            ..Default::default()
        };
        let mut request = Box::pin(sync_webdav_test(config, &state));
        tokio::select! {
            _ = &mut request => panic!("probe returned before receiving a reply"),
            result = peer.accept() => {
                let (_socket, _) = result.unwrap();
                assert!(state.begin_handoff(Duration::ZERO).is_err());
            }
            _ = tokio::time::sleep(Duration::from_secs(2)) => panic!("probe did not reach peer"),
        }
        drop(request);
        drop(state.begin_handoff(Duration::ZERO).unwrap());
    }

    #[test]
    fn transfer_s3_options_survive_a_partial_update_and_restart() {
        use crate::commands::settings::{settings_get, settings_update};
        use serde_json::json;

        let tmp = TempDir::new().unwrap();
        let paths = resolve_runtime_paths(tmp.path());
        ensure_directories(&paths).unwrap();
        let state = AppState::new(paths.clone());
        run_startup(&state).unwrap();
        let sync = json!({
            "enabled": false, "provider": "s3", "bucket": "archive",
            "endpoint": "https://storage.invalid", "region": "test-region",
            "username": "identity", "remotePath": "weekly", "autoSync": false
        });
        settings_update(&json!({"sync": sync}), &state).unwrap();
        settings_update(&json!({"language": "ja"}), &state).unwrap();
        drop(state);
        let reopened = AppState::new(paths);
        run_startup(&reopened).unwrap();
        let saved = settings_get(&reopened).unwrap();
        assert_eq!(saved.language, "ja");
        assert_eq!(serde_json::to_value(saved.sync).unwrap(), sync);
    }

    #[test]
    fn transfer_every_nonempty_scope_contains_only_selected_bytes() {
        use std::io::Read;

        let tmp = TempDir::new().unwrap();
        let paths = resolve_runtime_paths(tmp.path());
        ensure_directories(&paths).unwrap();
        let state = AppState::new(paths);
        run_startup(&state).unwrap();
        let runtime = CommandRuntimeState::default();
        let markers = [
            ("data", &state.paths.data, b"structured".as_slice()),
            ("media", &state.paths.media, b"\0media\xff".as_slice()),
            ("rule", &state.paths.rule, b"rule".as_slice()),
        ];
        for (_, dir, bytes) in markers {
            std::fs::write(dir.join("marker"), bytes).unwrap();
        }
        for retired in ["skill", "skills"] {
            let dir = tmp.path().join(retired);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("retired"), b"not selected").unwrap();
        }
        for mask in 1..8 {
            let scope = ExportScope {
                data: mask & 1 != 0,
                media: mask & 2 != 0,
                rule: mask & 4 != 0,
            };
            let result = sync_export_zip(scope, &state, &runtime).unwrap();
            assert!(!result.canceled);
            let file = std::fs::File::open(result.file_path.unwrap()).unwrap();
            let mut zip = zip::ZipArchive::new(file).unwrap();
            let flags = [scope.data, scope.media, scope.rule];
            for entry in zip.file_names() {
                assert!(markers
                    .iter()
                    .zip(flags)
                    .any(|((category, _, _), selected)| {
                        selected && entry.split('/').next() == Some(*category)
                    }));
            }
            for ((category, _, expected), selected) in markers.into_iter().zip(flags) {
                if selected {
                    let mut bytes = Vec::new();
                    zip.by_name(&format!("{category}/marker"))
                        .unwrap()
                        .read_to_end(&mut bytes)
                        .unwrap();
                    assert_eq!(bytes, expected);
                }
            }
        }
    }

    #[test]
    fn transfer_export_holds_admission_through_cancellation_and_final_write() {
        use std::time::Duration;

        let tmp = TempDir::new().unwrap();
        let paths = resolve_runtime_paths(tmp.path());
        ensure_directories(&paths).unwrap();
        let state = AppState::new(paths);
        run_startup(&state).unwrap();
        let runtime = CommandRuntimeState::default();
        let scope = ExportScope {
            rule: true,
            ..Default::default()
        };
        std::fs::write(state.paths.rule.join("active"), b"rule").unwrap();
        let first = begin_export(scope, &state, &runtime).unwrap();
        let stale_cancel = first.cancellation();
        assert_eq!(
            sync_export_zip(scope, &state, &runtime).unwrap_err().code,
            ErrorCode::Conflict
        );
        std::thread::scope(|threads| {
            let waiter = threads.spawn(|| state.begin_handoff(Duration::from_secs(5)).unwrap());
            state.wait_for_quiescing();
            sync_export_cancel(&state, &runtime).unwrap();
            assert!(!waiter.is_finished());
            let outcome = first.run().unwrap();
            assert!(outcome.canceled && outcome.file_path.is_none());
            let handoff = waiter.join().unwrap();
            assert_eq!(
                sync_export_zip(scope, &state, &runtime).unwrap_err().code,
                ErrorCode::Conflict
            );
            assert_eq!(std::fs::read_dir(&state.paths.backup).unwrap().count(), 0);
            drop(handoff);
        });

        let retry = begin_export(scope, &state, &runtime).unwrap();
        stale_cancel.cancel();
        std::thread::scope(|threads| {
            let waiter = threads.spawn(|| {
                let _exclusive = state.begin_handoff(Duration::from_secs(5)).unwrap();
                let zip = std::fs::read_dir(&state.paths.backup)
                    .unwrap()
                    .next()
                    .unwrap()
                    .unwrap()
                    .path();
                let archive = zip::ZipArchive::new(std::fs::File::open(zip).unwrap()).unwrap();
                assert_eq!(archive.file_names().collect::<Vec<_>>(), ["rule/active"]);
            });
            state.wait_for_quiescing();
            let outcome = retry.run().unwrap();
            assert!(!outcome.canceled && outcome.file_path.is_some());
            waiter.join().unwrap();
        });
        let cancelled = begin_export(scope, &state, &runtime).unwrap();
        cancelled.cancellation().cancel();
        assert!(cancelled.run().unwrap().canceled);
        drop(state.begin_handoff(Duration::ZERO).unwrap());
    }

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
