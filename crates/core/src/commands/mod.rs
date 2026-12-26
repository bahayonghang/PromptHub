//! Typed application operations. Each operation owns admission through completion.

pub mod dashboard;
pub mod data_path;
pub mod evaluation;
pub mod folder;
pub mod media;
pub mod portable;
pub mod prompt;
pub mod prompt_copy;
pub mod prompt_type;
pub mod rules;
pub mod security;
pub mod settings;
pub mod startup;
pub mod sync;
pub mod system;
pub mod version;

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, Weak};

use r2d2::PooledConnection;
use r2d2_sqlite::SqliteConnectionManager;

use crate::error::AppError;
use crate::services::data_path::ConfirmTokenRegistry;
use crate::state::{AppState, OperationLease};

/// Process-local authorization for media selection, export and handoff requests.
#[derive(Default)]
pub struct CommandRuntimeState {
    export_cancel: Mutex<Weak<AtomicBool>>,
    selected_media_paths: Mutex<HashSet<PathBuf>>,
    confirm_tokens: Mutex<ConfirmTokenRegistry>,
}

pub fn ensure_ready(state: &AppState) -> Result<(), AppError> {
    if state.is_ready() {
        Ok(())
    } else {
        Err(state
            .init_failure()
            .unwrap_or_else(|| AppError::internal("backend is not ready")))
    }
}

// Capture before connection admission: waiting for a pool slot must not let an
// earlier request borrow the authority of a later unlock.
struct Publication<'a> {
    state: &'a AppState,
    admitted: crate::state::AuthorizationSnapshot,
}

impl<'a> Publication<'a> {
    fn capture(state: &'a AppState) -> Result<Self, AppError> {
        Ok(Self {
            state,
            admitted: state.authorization_snapshot()?,
        })
    }

    fn finish<T>(&self, value: T) -> Result<T, AppError> {
        let mut accepted = None;
        self.state
            .publish_if_current(self.admitted, || accepted = Some(value))?;
        accepted.ok_or_else(|| AppError::unauthorized("library access changed during the request"))
    }
}

fn with_access<T>(
    state: &AppState,
    operation: impl FnOnce() -> Result<T, AppError>,
) -> Result<T, AppError> {
    let publication = Publication::capture(state)?;
    publication.finish(operation()?)
}

// Acquire the connection first, then serialize key selection, mutation and
// result construction with revocation. Never wait for a pool slot under the key lock.
fn write_with_access<T>(
    state: &AppState,
    operation: impl FnOnce(&rusqlite::Connection, Option<&[u8]>) -> Result<T, AppError>,
) -> Result<T, AppError> {
    let admitted = state.authorization_snapshot()?;
    let connection = conn(state)?;
    state.with_admitted_key(admitted, |key| operation(&connection, key))
}

pub(crate) fn allow_private_network(state: &AppState) -> bool {
    read_conn(state)
        .ok()
        .and_then(|conn| crate::services::settings::get(&conn).ok())
        .and_then(|settings| settings.allow_private_network)
        .unwrap_or(false)
}

pub(crate) fn write_operation(state: &AppState) -> Result<OperationLease, AppError> {
    ensure_ready(state)?;
    state.admit(true)
}

pub(crate) fn read_operation(state: &AppState) -> Result<OperationLease, AppError> {
    ensure_ready(state)?;
    state.admit(false)
}

// Field order closes the connection before admission observes completion.
#[derive(Debug)]
pub(crate) struct CommandConnection {
    connection: ConnectionHandle,
    _lease: OperationLease,
}

#[derive(Debug)]
enum ConnectionHandle {
    Pooled(PooledConnection<SqliteConnectionManager>),
    ReadOnly(rusqlite::Connection),
}

impl std::ops::Deref for CommandConnection {
    type Target = rusqlite::Connection;
    fn deref(&self) -> &Self::Target {
        match &self.connection {
            ConnectionHandle::Pooled(conn) => conn,
            ConnectionHandle::ReadOnly(conn) => conn,
        }
    }
}

pub(crate) fn conn(state: &AppState) -> Result<CommandConnection, AppError> {
    let lease = write_operation(state)?;
    connection(state, lease)
}

pub(crate) fn read_conn(state: &AppState) -> Result<CommandConnection, AppError> {
    let lease = read_operation(state)?;
    connection(state, lease)
}

fn connection(state: &AppState, lease: OperationLease) -> Result<CommandConnection, AppError> {
    let connection = if lease.read_only {
        let conn = rusqlite::Connection::open_with_flags(
            crate::services::data_path::database_path(&state.paths),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .map_err(|e| AppError::io(format!("failed to open readonly database: {e}")))?;
        conn.busy_timeout(std::time::Duration::from_secs(5))
            .map_err(|e| AppError::io(format!("failed to set database timeout: {e}")))?;
        ConnectionHandle::ReadOnly(conn)
    } else {
        let pool = crate::logging::lock_mutex(&state.pool, "database pool")?
            .clone()
            .ok_or_else(|| AppError::internal("database pool is not initialized"))?;
        ConnectionHandle::Pooled(
            pool.get()
                .map_err(|e| AppError::io(format!("failed to acquire database connection: {e}")))?,
        )
    };
    Ok(CommandConnection {
        connection,
        _lease: lease,
    })
}

pub(crate) fn open_readonly_pool(state: &AppState) -> Result<(), AppError> {
    let manager =
        SqliteConnectionManager::file(crate::services::data_path::database_path(&state.paths))
            .with_flags(rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY);
    let pool = r2d2::Pool::builder()
        .build(manager)
        .map_err(|e| AppError::io(format!("failed to reopen readonly pool: {e}")))?;
    state.set_pool(pool)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::startup::{
        database_path, ensure_directories, resolve_runtime_paths, run_startup,
    };
    use crate::error::ErrorCode;
    use tempfile::TempDir;

    #[test]
    fn ensure_ready_without_init_error_is_internal() {
        let state = AppState::default();
        let err = ensure_ready(&state).unwrap_err();
        assert_eq!(err.code, ErrorCode::Internal);
        assert_eq!(err.message, "backend is not ready");
    }

    #[test]
    fn ensure_ready_preserves_startup_io_code() {
        let tmp = TempDir::new().unwrap();
        let file = tmp.path().join("not-a-dir");
        std::fs::write(&file, b"x").unwrap();
        let paths = resolve_runtime_paths(&file);
        let state = AppState::new(paths);
        let err = run_startup(&state).unwrap_err();
        assert_eq!(err.code, ErrorCode::Io);
        let ready_err = ensure_ready(&state).unwrap_err();
        assert_eq!(ready_err.code, ErrorCode::Io);
        assert_eq!(ready_err.code_str(), "IO");
        assert_eq!(ready_err.message, err.message);
    }

    #[test]
    fn startup_failure_writes_log_without_secrets() {
        let tmp = TempDir::new().unwrap();
        let paths = resolve_runtime_paths(tmp.path());
        ensure_directories(&paths).unwrap();
        std::fs::create_dir_all(database_path(&paths)).unwrap();
        let state = AppState::new(paths.clone());
        let err = run_startup(&state).unwrap_err();
        assert_eq!(err.code, ErrorCode::Io);
        let body = std::fs::read_to_string(paths.log.join(crate::logging::LOG_FILE_NAME)).unwrap();
        assert!(body.contains("ERROR startup"));
        assert!(body.contains("startup failed"));
        assert!(body.contains("[IO] DatabaseAccess"));
        assert!(!body.contains(&err.message));
        assert!(!body.contains(tmp.path().to_str().unwrap()));
        assert!(!body.contains("password="));
        assert!(!body.contains("Authorization:"));
        assert!(!body.contains("DEK:"));
        assert!(!body.contains("token="));
        let ready_err = ensure_ready(&state).unwrap_err();
        assert_eq!(ready_err.code, ErrorCode::Io);
        assert_eq!(ready_err.message, err.message);
    }
    #[test]
    fn failed_pool_acquisition_releases_operation_lease() {
        let state = AppState::default();
        state.set_ready(true);
        assert!(conn(&state).is_err());
        assert!(state.begin_handoff(std::time::Duration::ZERO).is_ok());
    }

    #[test]
    fn pending_reads_cannot_write_and_hidden_writers_never_enter_services() {
        let tmp = TempDir::new().unwrap();
        let state = crate::commands::startup::state_from_base(tmp.path());
        run_startup(&state).unwrap();
        let prompt = crate::services::prompt::create(
            &conn(&state).unwrap(),
            crate::services::prompt::PromptCreate {
                title: "Keep".into(),
                user_prompt: "body".into(),
                ..Default::default()
            },
        )
        .unwrap();
        state
            .begin_handoff(std::time::Duration::ZERO)
            .unwrap()
            .pending_restart();
        let read = read_conn(&state).unwrap();
        assert!(read.execute("UPDATE prompts SET title='bad'", []).is_err());
        assert_eq!(
            crate::services::prompt::get(&read, &prompt.id)
                .unwrap()
                .title,
            "Keep"
        );
        assert!(crate::services::settings::get(&read).is_ok());
        assert!(crate::services::version::list(&read, &prompt.id).is_ok());
        assert!(crate::services::evaluation::list_runs(&read, &state.encryption).is_ok());
        assert!(crate::services::prompt::copy(
            &read,
            &prompt.id,
            &std::collections::HashMap::new()
        )
        .is_ok());
        for _ in [
            "rules.scan",
            "security.unlock",
            "prompt.incrementUsage",
            "settings.update",
        ] {
            let mut entered = false;
            let result = conn(&state).map(|_| {
                entered = true;
            });
            assert_eq!(result.unwrap_err().code_str(), "CONFLICT");
            assert!(!entered);
        }
    }
}
