pub mod maintenance;

use std::path::PathBuf;

use crate::error::AppError;
use crate::services::data_path::{self, DataPathStatus};
use crate::state::AppState;

use super::ensure_ready;

fn known_recovery_locations(state: &AppState) -> Vec<PathBuf> {
    let mut locations = Vec::new();
    if let Some(parent) = state.paths.data.parent() {
        locations.push(parent.join("PromptHub"));
        locations.push(parent.join("prompthub"));
        locations.push(parent.join("data"));
    }
    if let Some(default) = state.config_path.parent() {
        locations.push(default.to_owned());
    }
    locations
}

pub fn data_path_get_status(state: &AppState) -> Result<DataPathStatus, AppError> {
    ensure_ready(state)?;
    let mut status = data_path::get_status(&state.paths.data, &state.config_path)?;
    if state.access_phase() == crate::state::AccessPhase::PendingRestart {
        status.restart_required = true;
    }
    Ok(status)
}

fn handoff_change(
    state: &AppState,
    target: &std::path::Path,
    action: &str,
    authorize: impl FnOnce() -> Result<(), AppError>,
) -> Result<(), AppError> {
    ensure_ready(state)?;
    let mut handoff = state.begin_handoff(std::time::Duration::from_secs(30))?;
    data_path::validate_fixed_roots(&state.paths, target)?;
    authorize()?;
    handoff.protect_mutation();
    match data_path::apply_confirmed_change(&state.paths.data, &state.config_path, target, action) {
        Ok(()) => {
            handoff.pending_restart();
            Ok(())
        }
        Err(failure) => {
            if failure.rollback_failed {
                handoff.fail_closed();
                state.set_init_error(failure.error.clone());
            } else {
                handoff.rollback_complete();
            }
            Err(failure.error)
        }
    }
}

/// Restore and recovery close the old pool only after every lease drains.
/// Reads reopen against the replaced library; all writers remain blocked.
fn replace_checked<T>(
    state: &AppState,
    authorize: impl FnOnce() -> Result<(), AppError>,
    replace: impl FnOnce() -> Result<T, data_path::TransitionFailure>,
) -> Result<T, AppError> {
    ensure_ready(state)?;
    let mut handoff = state.begin_handoff(std::time::Duration::from_secs(30))?;
    authorize()?;
    state.set_ready(false);
    if let Err(error) = state.take_pool().map(drop) {
        handoff.fail_closed();
        state.set_init_error(error.clone());
        return Err(error);
    }
    handoff.protect_mutation();
    match replace() {
        Ok(result) => {
            // Publication has completed. No subsequent error may reopen writes.
            handoff.pending_restart();
            // A replacement may have a different verifier. Retire both the
            // old key and all pending UI reads before admitting new readers.
            let reopen = data_path::validate_database_directory(&state.paths.data)
                .and_then(|_| super::open_readonly_pool(state))
                .and_then(|_| crate::services::security::lock(&state.encryption));
            match reopen {
                Ok(()) => {
                    state.set_ready(true);
                    Ok(result)
                }
                Err(mut error) => {
                    handoff.fail_closed();
                    error.message = format!(
                        "{}; preserve the replacement at {}",
                        error.message,
                        state.paths.data.display()
                    );
                    state.set_init_error(error.clone());
                    Err(error)
                }
            }
        }
        Err(failure) => {
            if failure.rollback_failed {
                handoff.fail_closed();
                state.set_init_error(failure.error.clone());
            } else {
                match data_path::validate_existing_database(&state.paths.data)
                    .and_then(|restored| {
                        crate::storage::open_existing_pool(
                            &data_path::database_path(&state.paths),
                            state.selected_database.as_ref().unwrap_or(&restored),
                        )
                    })
                    .and_then(|pool| state.set_pool(pool))
                {
                    Ok(()) => {
                        state.set_ready(true);
                        handoff.rollback_complete();
                    }
                    Err(error) => {
                        handoff.fail_closed();
                        let combined = AppError::new(
                            error.code,
                            format!(
                                "{}; reopen failed: {error}; preserve the original at {}",
                                failure.error,
                                state.paths.data.display()
                            ),
                        );
                        state.set_init_error(combined.clone());
                        return Err(combined);
                    }
                }
            }
            Err(failure.error)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::data_path::maintenance::{Action, Preview};
    use crate::commands::startup::{run_startup, state_from_base};
    use crate::commands::{conn, read_conn, write_operation};
    use crate::state::AccessPhase;
    use std::sync::{Arc, Barrier};
    use tempfile::TempDir;

    #[test]
    fn wal_handoff_waits_for_commit_and_rejects_later_writes() {
        let tmp = TempDir::new().unwrap();
        let state = Arc::new(state_from_base(&tmp.path().join("app")));
        run_startup(&state).unwrap();
        let target = tmp.path().join("target");
        let preview = Preview::path(&state, &target, false).unwrap();
        let accepted = Arc::new(Barrier::new(2));
        let release = Arc::new(Barrier::new(2));
        let writer_state = Arc::clone(&state);
        let started = Arc::clone(&accepted);
        let finish = Arc::clone(&release);
        let writer = std::thread::spawn(move || {
            let connection = conn(&writer_state).unwrap();
            connection.execute_batch("BEGIN IMMEDIATE; INSERT INTO prompts (id,title,user_prompt,created_at,updated_at) VALUES ('accepted','final','body',0,0)").unwrap();
            started.wait();
            finish.wait();
            connection.execute_batch("COMMIT").unwrap();
        });
        accepted.wait();
        let handoff_state = Arc::clone(&state);
        let handoff = std::thread::spawn(move || preview.confirm(&handoff_state, true));
        state.wait_for_quiescing();
        assert_eq!(conn(&state).unwrap_err().code_str(), "CONFLICT");
        assert!(read_conn(&state).is_err());
        assert!(!target.exists());
        release.wait();
        writer.join().unwrap();
        handoff.join().unwrap().unwrap();
        assert_eq!(state.access_phase(), AccessPhase::PendingRestart);
        assert!(state.is_ready());
        assert!(conn(&state).is_err());
        assert_eq!(
            read_conn(&state)
                .unwrap()
                .query_row("SELECT title FROM prompts WHERE id='accepted'", [], |r| {
                    r.get::<_, String>(0)
                })
                .unwrap(),
            "final"
        );
        let target_db = rusqlite::Connection::open(target.join("prompthub.db")).unwrap();
        assert_eq!(
            target_db
                .query_row("SELECT title FROM prompts WHERE id='accepted'", [], |r| {
                    r.get::<_, String>(0)
                })
                .unwrap(),
            "final"
        );
        data_path::validate_database_directory(&target).unwrap();
    }

    #[test]
    fn filesystem_operation_drains_and_pending_mutations_create_no_output() {
        let tmp = TempDir::new().unwrap();
        let state = Arc::new(state_from_base(&tmp.path().join("app")));
        run_startup(&state).unwrap();
        let lease = write_operation(&state).unwrap();
        let target = tmp.path().join("target");
        let preview = Preview::path(&state, &target, false).unwrap();
        let worker_state = Arc::clone(&state);
        let worker = std::thread::spawn(move || preview.confirm(&worker_state, true));
        state.wait_for_quiescing();
        std::fs::write(state.paths.data.join("completed-export.txt"), b"complete").unwrap();
        drop(lease);
        worker.join().unwrap().unwrap();
        assert_eq!(
            std::fs::read(target.join("completed-export.txt")).unwrap(),
            b"complete"
        );
        for name in ["media", "cache", "backup", "export"] {
            let output = state.paths.data.join(name);
            assert!(write_operation(&state)
                .map(|_lease| std::fs::write(&output, b"bad"))
                .is_err());
            assert!(!output.exists());
        }
    }

    #[test]
    fn pointer_failure_restores_writes_and_same_source() {
        let tmp = TempDir::new().unwrap();
        let mut state = state_from_base(&tmp.path().join("app"));
        run_startup(&state).unwrap();
        let target = tmp.path().join("target");
        let preview = Preview::path(&state, &target, false).unwrap();
        state.config_path = tmp.path().join("pointer-directory");
        std::fs::create_dir(&state.config_path).unwrap();
        assert_eq!(preview.confirm(&state, true).unwrap_err().code_str(), "IO");
        assert_eq!(
            preview.confirm(&state, true).unwrap_err().code_str(),
            "VALIDATION"
        );
        assert!(state.is_ready());
        assert_eq!(state.access_phase(), AccessPhase::Running);
        assert!(conn(&state).is_ok());
        assert!(!target.exists());
        data_path::validate_database_directory(&state.paths.data).unwrap();
    }

    #[test]
    fn failed_replacement_rollback_closes_readiness_and_admission() {
        let tmp = TempDir::new().unwrap();
        let state = state_from_base(&tmp.path().join("app"));
        run_startup(&state).unwrap();
        let result: Result<(), AppError> = replace_checked(
            &state,
            || Ok(()),
            || {
                Err(data_path::TransitionFailure {
                    error: AppError::io("rollback retained at fixture"),
                    rollback_failed: true,
                })
            },
        );
        assert!(result.is_err());
        assert!(!state.is_ready());
        assert_eq!(state.access_phase(), AccessPhase::FailedClosed);
        assert!(conn(&state).is_err());
        assert!(read_conn(&state).is_err());
        assert!(state.init_error().unwrap().contains("rollback retained"));
    }

    #[test]
    fn rollback_reopen_failure_retains_both_errors_and_the_recovery_location() {
        let tmp = TempDir::new().unwrap();
        let state = state_from_base(&tmp.path().join("app"));
        run_startup(&state).unwrap();
        let result: Result<(), AppError> = replace_checked(
            &state,
            || Ok(()),
            || {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let _pool = state.pool.lock().unwrap();
                    panic!("injected reopen failure");
                }));
                Err(AppError::io("snapshot copy failed").into())
            },
        );
        let error = result.unwrap_err();
        assert!(error.message.contains("snapshot copy failed"));
        assert!(error.message.contains("database pool lock is poisoned"));
        assert!(error
            .message
            .contains(&state.paths.data.display().to_string()));
        assert_eq!(state.init_failure().unwrap().message, error.message);
        assert_eq!(state.access_phase(), AccessPhase::FailedClosed);
        assert!(read_conn(&state).is_err());
        assert!(conn(&state).is_err());
    }

    #[test]
    fn replacement_pool_reopen_failure_keeps_data_and_admission_closed() {
        let tmp = TempDir::new().unwrap();
        let state = state_from_base(&tmp.path().join("app"));
        run_startup(&state).unwrap();
        let source_state = state_from_base(&tmp.path().join("source"));
        run_startup(&source_state).unwrap();
        conn(&source_state).unwrap().execute_batch(
            "INSERT INTO prompts (id,title,user_prompt,created_at,updated_at) VALUES ('replacement','Restored','body',0,0)",
        ).unwrap();
        let source = source_state.paths.data.clone();
        drop(source_state);
        std::fs::write(
            &state.config_path,
            serde_json::to_vec(
                &serde_json::json!({"dataPath":state.paths.data,"updatedAt":"fixture"}),
            )
            .unwrap(),
        )
        .unwrap();
        let pointer = std::fs::read(&state.config_path).unwrap();

        let result: Result<(), AppError> = replace_checked(
            &state,
            || Ok(()),
            || {
                data_path::replace_data_directory(&source, &state.paths.data)?;
                // The replacement is complete. Fail installation of the reopened
                // pool without changing the valid restored database.
                let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let _pool = state.pool.lock().unwrap();
                    panic!("injected pool installation failure");
                }));
                assert!(failure.is_err());
                Ok(())
            },
        );

        let error = result.unwrap_err();
        assert_eq!(error.code_str(), "INTERNAL");
        assert!(error.message.contains("database pool lock is poisoned"));
        assert!(!state.is_ready());
        assert_eq!(state.access_phase(), AccessPhase::FailedClosed);
        assert_eq!(state.init_failure().unwrap().message, error.message);
        assert!(conn(&state).is_err());
        assert!(read_conn(&state).is_err());
        assert_eq!(std::fs::read(&state.config_path).unwrap(), pointer);
        data_path::validate_database_directory(&state.paths.data).unwrap();
        let restored = rusqlite::Connection::open_with_flags(
            data_path::database_path(&state.paths),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        assert_eq!(
            restored
                .query_row(
                    "SELECT title FROM prompts WHERE id='replacement'",
                    [],
                    |r| { r.get::<_, String>(0) }
                )
                .unwrap(),
            "Restored"
        );
    }

    #[test]
    fn recovery_restore_and_apply_share_exclusive_admission() {
        let tmp = TempDir::new().unwrap();
        let state = state_from_base(&tmp.path().join("app"));
        run_startup(&state).unwrap();
        let source = tmp.path().join("source");
        run_startup(&state_from_base(&source)).unwrap();
        let backup = crate::commands::sync::sync_backup_create(&state).unwrap();
        let requests = [
            Preview::path(&state, &tmp.path().join("missing"), false).unwrap(),
            Preview::recovery(&state, &source.join("data"), true).unwrap(),
            Preview::backup(&state, &backup.id, Action::Restore).unwrap(),
        ];
        let _handoff = state.begin_handoff(std::time::Duration::ZERO).unwrap();
        let mut entered = false;
        let result: Result<(), AppError> = replace_checked(
            &state,
            || Ok(()),
            || {
                entered = true;
                Ok(())
            },
        );
        assert_eq!(result.unwrap_err().code_str(), "CONFLICT");
        assert!(!entered);
        for preview in requests {
            assert_eq!(
                preview.confirm(&state, true).unwrap_err().code_str(),
                "CONFLICT"
            );
        }
    }

    #[test]
    fn recovery_reopens_only_readonly_connections_and_preserves_default_pointer() {
        let tmp = TempDir::new().unwrap();
        let state = state_from_base(&tmp.path().join("app"));
        run_startup(&state).unwrap();
        let source_state = state_from_base(&tmp.path().join("source"));
        run_startup(&source_state).unwrap();
        let source = source_state.paths.data.clone();
        drop(source_state);
        std::fs::write(
            &state.config_path,
            serde_json::to_vec(
                &serde_json::json!({"dataPath":state.paths.data,"updatedAt":"fixture"}),
            )
            .unwrap(),
        )
        .unwrap();
        let pointer = std::fs::read(&state.config_path).unwrap();
        std::fs::write(source.join("data-path.json"), b"foreign").unwrap();
        Preview::recovery(&state, &source, true)
            .unwrap()
            .confirm(&state, true)
            .unwrap();
        assert!(state.is_ready());
        assert_eq!(state.access_phase(), AccessPhase::PendingRestart);
        assert!(data_path_get_status(&state).unwrap().restart_required);
        assert_eq!(std::fs::read(&state.config_path).unwrap(), pointer);
        assert!(read_conn(&state)
            .unwrap()
            .execute("UPDATE settings SET value='bad'", [])
            .is_err());
        assert!(conn(&state).is_err());
    }
}
