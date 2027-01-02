//! Desktop startup owns the root before resolving the data pointer. Directory
//! checks, database initialization and recovery must succeed before commands
//! become ready (Requirements 4.6, 23.1). Keep selection and startup failures
//! on the state and leave admission closed (Requirements 4.7, 23.3).
//!
//! An ordinary first run may create a missing default database. An explicit
//! existing-library launch instead binds validation to the selected file and
//! schema version through backup, migration and pool creation. Neither mode
//! falls back to the default after a pointer error. Runtime paths and database
//! location come from [`crate::services::data_path`] (Req 20.9, 23.2).

use crate::error::{AppError, LibraryFailure};
use crate::services::data_path;
use crate::services::sync;
use crate::state::AppState;
use crate::storage::{self, DbPool};

/// Acquire the root before creating a window, but defer all library access
/// until the renderer is available. No second process can inspect the pointer.
pub struct DesktopClaim {
    base: std::path::PathBuf,
    owner: crate::ownership::Ownership,
}

impl DesktopClaim {
    pub fn base(&self) -> &std::path::Path {
        &self.base
    }

    pub fn into_state(self) -> AppState {
        owned_state(&self.base, self.owner, false)
    }

    /// Keep ordinary root ownership, but never initialize a missing library.
    pub fn into_existing_state(self) -> AppState {
        owned_state(&self.base, self.owner, true)
    }
}

fn acquire(base: &std::path::Path) -> Result<crate::ownership::Ownership, AppError> {
    std::fs::create_dir_all(base)
        .map_err(|e| AppError::io(format!("Cannot create application-data root: {e}")))?;
    crate::ownership::try_acquire(base)?.ok_or_else(|| {
        AppError::conflict(
            "Another PromptHub process owns this library. Reopen PromptHub after it finishes.",
        )
        .with_library_failure(LibraryFailure::Owned)
    })
}

/// Only an explicit desktop launch may activate an existing window. An offline
/// helper also owns the root, but has no activation listener: fail closed.
pub fn claim_desktop(base: std::path::PathBuf) -> Result<Option<DesktopClaim>, AppError> {
    match acquire(&base) {
        Ok(owner) => Ok(Some(DesktopClaim { base, owner })),
        Err(error) if error.code == crate::error::ErrorCode::Conflict => {
            crate::helper::ipc::activate(&base).map_err(|_| error)?;
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// Construct state without initializing a database after an invalid selection.
pub fn state_from_base(base: &std::path::Path) -> AppState {
    match acquire(base) {
        Ok(owner) => owned_state(base, owner, false),
        Err(error) => {
            let state = AppState::default();
            state.set_init_error(error);
            state
        }
    }
}

fn owned_state(
    base: &std::path::Path,
    owner: crate::ownership::Ownership,
    existing_only: bool,
) -> AppState {
    let config = data_path::bootstrap_config_path(base);
    let selection = if existing_only {
        data_path::resolve_existing_startup_paths(base).map(|(paths, db)| (paths, Some(db)))
    } else {
        data_path::resolve_startup_paths(base).map(|paths| (paths, None))
    };
    match selection {
        Ok((paths, selected)) => {
            let mut state = AppState::with_root_owner(paths, config, Some(owner));
            state.selected_database = selected;
            state
        }
        Err(error) => {
            let state = AppState::with_root_owner(
                data_path::resolve_runtime_paths(base),
                config,
                Some(owner),
            );
            state.set_init_error(error);
            state
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Opening {
    Inspection,
    Backup,
    Pool,
}

/// Initialize the schema and FTS index only after validating the selected
/// database and backing up any upgrade (Requirements 4.6, 4.2, 5.1, 4.7).
fn initialize_storage_with(
    paths: &crate::state::RuntimePaths,
    selected: Option<&storage::ExistingDatabase>,
    mut before_open: impl FnMut(Opening),
) -> Result<DbPool, AppError> {
    let db_path = data_path::database_path(paths);
    let access = |error: AppError| error.with_library_failure(LibraryFailure::DatabaseAccess);
    let mut upgrade = None;
    if selected.is_some()
        || (db_path.is_file()
            && std::fs::metadata(&db_path)
                .map_err(|e| AppError::io(format!("failed to inspect database: {e}")))?
                .len()
                > 0)
    {
        let needs_migration = {
            before_open(Opening::Inspection);
            let conn = rusqlite::Connection::open_with_flags(
                &db_path,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
            )
            .map_err(|e| {
                AppError::io(format!("failed to inspect database version: {e}"))
                    .with_library_failure(LibraryFailure::DatabaseAccess)
            })?;
            if let Some(db) = selected {
                db.check(&db_path, &conn).map_err(access)?;
                db.version < storage::CURRENT_SCHEMA_VERSION
            } else {
                storage::needs_migration(&conn)?
            }
        };
        if needs_migration {
            before_open(Opening::Backup);
            upgrade = sync::backup_before_migration(&paths.data, &paths.backup, selected).map_err(
                |error| {
                    AppError::io(format!(
                        "schema migration requires a safety backup: {error}"
                    ))
                    .with_library_failure(LibraryFailure::Backup)
                },
            )?;
        }
    }

    before_open(Opening::Pool);
    let pool = if let Some(db) = selected {
        if let Some(backup) = upgrade {
            storage::upgrade_existing(&db_path, db, backup).map_err(access)?;
        }
        storage::open_existing_pool(&db_path, db)
    } else {
        storage::create_pool(&db_path)
    }
    .map_err(access)?;
    {
        let conn = pool
            .get()
            .map_err(|e| AppError::io(format!("failed to acquire database connection: {e}")))?;
        if let Some(db) = selected {
            db.current().check(&db_path, &conn).map_err(access)?;
        } else {
            storage::init_schema(&conn)?;
        }
        storage::fts::init_fts(&conn)?;
        crate::services::evaluation::finalize_interrupted_runs(&conn)?;
    }
    Ok(pool)
}

/// Runs the full startup sequence against `state`: ensure runtime directories,
/// open the pool, initialize the schema + FTS, then open the `ready` gate
/// (design "Application State and Startup Sequence").
///
/// On success the pool is installed and `ready` is set so commands may execute
/// (Requirement 4.6). On failure the `ready` gate stays closed, the fatal error
/// is recorded on the state for the desktop (Requirements 4.7, 23.3), and the
/// same error is returned to the caller for logging.
pub fn run_startup(state: &AppState) -> Result<(), AppError> {
    run_startup_with(state, |_| {})
}

fn run_startup_with(state: &AppState, before_open: impl FnMut(Opening)) -> Result<(), AppError> {
    if let Some(error) = state.init_failure() {
        return Err(error);
    }
    if let Err(error) = initialize(state, before_open) {
        crate::logging::event_to(
            &state.paths.log,
            crate::logging::Level::Error,
            "startup",
            match error.library_failure {
                Some(reason) => format!("startup failed: [{}] {reason:?}", error.code_str()),
                None => format!("startup failed: [{}]", error.code_str()),
            },
        );
        state.set_init_error(error.clone());
        return Err(error);
    }
    state.set_ready(true);
    Ok(())
}

/// The fallible body of [`run_startup`]: ensure dirs, open pool + schema, install
/// the pool. Kept separate so the `ready`/`init_error` bookkeeping lives in one
/// place.
fn initialize(state: &AppState, before_open: impl FnMut(Opening)) -> Result<(), AppError> {
    data_path::ensure_directories(&state.paths)?;
    let pool =
        initialize_storage_with(&state.paths, state.selected_database.as_ref(), before_open)?;
    state.set_pool(pool)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::data_path::maintenance::Preview;
    use crate::services::data_path::{database_path, ensure_directories, resolve_runtime_paths};
    use tempfile::TempDir;

    fn existing_state(base: &std::path::Path) -> AppState {
        claim_desktop(base.to_owned())
            .unwrap()
            .unwrap()
            .into_existing_state()
    }

    #[test]
    fn live_launch_never_bootstraps_but_ordinary_first_run_still_can() {
        let root = TempDir::new().unwrap();
        let state = existing_state(root.path());
        let error = run_startup(&state).unwrap_err();
        assert_eq!(error.library_failure, Some(LibraryFailure::MissingDatabase));
        assert!(!state.is_ready());
        assert!(!database_path(&state.paths).exists());
        assert!(!state.config_path.exists());
        drop(state);

        let state = state_from_base(root.path());
        run_startup(&state).unwrap();
        assert!(state.is_ready());
        assert!(database_path(&state.paths).is_file());
        assert!(!state.config_path.exists());
    }

    fn has_column(conn: &rusqlite::Connection, table: &str, col: &str) -> bool {
        let mut stmt = conn
            .prepare(&format!("PRAGMA table_info({table})"))
            .unwrap();
        let names: Vec<String> = stmt
            .query_map([], |row| row.get::<_, String>(1))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        names.iter().any(|name| name == col)
    }

    fn has_deleted_at(conn: &rusqlite::Connection) -> bool {
        has_column(conn, "prompts", "deleted_at")
    }

    fn seed_v9_five_col_fts(conn: &rusqlite::Connection) {
        conn.execute_batch(
            r#"
            CREATE VIRTUAL TABLE prompts_fts USING fts5(
              title, description, system_prompt, user_prompt, tags,
              content='prompts', content_rowid='rowid'
            );
            CREATE TRIGGER prompts_ai AFTER INSERT ON prompts BEGIN
              INSERT INTO prompts_fts(rowid, title, description, system_prompt, user_prompt, tags)
              SELECT NEW.rowid, NEW.title, NEW.description, NEW.system_prompt, NEW.user_prompt, NEW.tags
              WHERE NEW.is_private = 0 AND NEW.deleted_at IS NULL;
            END;
            CREATE TRIGGER prompts_ad AFTER DELETE ON prompts BEGIN
              INSERT INTO prompts_fts(prompts_fts, rowid, title, description, system_prompt, user_prompt, tags)
              SELECT 'delete', OLD.rowid, OLD.title, OLD.description, OLD.system_prompt, OLD.user_prompt, OLD.tags
              WHERE OLD.is_private = 0 AND OLD.deleted_at IS NULL;
            END;
            CREATE TRIGGER prompts_au AFTER UPDATE ON prompts
            WHEN NEW.title IS NOT OLD.title
              OR NEW.description IS NOT OLD.description
              OR NEW.system_prompt IS NOT OLD.system_prompt
              OR NEW.user_prompt IS NOT OLD.user_prompt
              OR NEW.tags IS NOT OLD.tags
              OR NEW.is_private IS NOT OLD.is_private
              OR NEW.deleted_at IS NOT OLD.deleted_at
            BEGIN
              INSERT INTO prompts_fts(prompts_fts, rowid, title, description, system_prompt, user_prompt, tags)
              SELECT 'delete', OLD.rowid, OLD.title, OLD.description, OLD.system_prompt, OLD.user_prompt, OLD.tags
              WHERE OLD.is_private = 0 AND OLD.deleted_at IS NULL;
              INSERT INTO prompts_fts(rowid, title, description, system_prompt, user_prompt, tags)
              SELECT NEW.rowid, NEW.title, NEW.description, NEW.system_prompt, NEW.user_prompt, NEW.tags
              WHERE NEW.is_private = 0 AND NEW.deleted_at IS NULL;
            END;
            INSERT INTO prompts_fts(rowid, title, description, system_prompt, user_prompt, tags)
            SELECT rowid, title, description, system_prompt, user_prompt, tags
            FROM prompts
            WHERE is_private = 0 AND deleted_at IS NULL;
            "#,
        )
        .unwrap();
    }

    fn seed_library_version(db: &std::path::Path, version: u32) {
        let conn = rusqlite::Connection::open(db).unwrap();
        storage::init_schema(&conn).unwrap();
        if version <= 9 {
            conn.execute_batch(
                "ALTER TABLE prompts DROP COLUMN agents;
                 ALTER TABLE prompts DROP COLUMN models;
                 ALTER TABLE prompt_versions DROP COLUMN agents;
                 ALTER TABLE prompt_versions DROP COLUMN models;",
            )
            .unwrap();
            assert!(!has_column(&conn, "prompts", "agents"));
            assert!(!has_column(&conn, "prompts", "models"));
            assert!(!has_column(&conn, "prompt_versions", "agents"));
            assert!(!has_column(&conn, "prompt_versions", "models"));
        }
        if version <= 8 {
            conn.execute_batch(
                "DROP INDEX IF EXISTS idx_prompts_deleted_at;
                 ALTER TABLE prompts DROP COLUMN deleted_at;",
            )
            .unwrap();
            assert!(
                !has_deleted_at(&conn),
                "historical v{version} fixture must not contain deleted_at"
            );
        }
        if version == 7 {
            conn.execute_batch("DROP TABLE prompt_usage_events; PRAGMA user_version = 7;")
                .unwrap();
        } else if version == 8 {
            conn.execute_batch("PRAGMA user_version = 8;").unwrap();
        } else if version == 9 {
            conn.execute_batch("PRAGMA user_version = 9;").unwrap();
        }
    }

    fn seed_library(db: &std::path::Path, old: bool) {
        seed_library_version(
            db,
            if old {
                7
            } else {
                storage::CURRENT_SCHEMA_VERSION
            },
        );
    }

    fn live_fixture_version(root: &std::path::Path, redirected: bool, version: u32) -> AppState {
        let mut data = root.join("data");
        std::fs::create_dir(&data).unwrap();
        if redirected {
            data = root.join("selected");
            std::fs::create_dir(&data).unwrap();
            let config = serde_json::json!({"dataPath": data, "updatedAt": "fixture"});
            std::fs::write(data_path::bootstrap_config_path(root), config.to_string()).unwrap();
        }
        seed_library_version(&data.join(data_path::DATABASE_FILE_NAME), version);
        let state = existing_state(root);
        assert!(state.init_failure().is_none());
        assert_eq!(state.paths.data, data);
        state
    }

    fn live_fixture(root: &std::path::Path, redirected: bool, old: bool) -> AppState {
        live_fixture_version(
            root,
            redirected,
            if old {
                7
            } else {
                storage::CURRENT_SCHEMA_VERSION
            },
        )
    }

    #[test]
    fn live_launch_rejects_substitution_before_inspection_backup_or_pool() {
        for redirected in [false, true] {
            for (boundary, replacement_old) in [
                (Opening::Pool, true),
                (Opening::Pool, false),
                (Opening::Inspection, true),
                (Opening::Inspection, false),
                (Opening::Backup, true),
                (Opening::Backup, false),
            ] {
                let root = TempDir::new().unwrap();
                let state = live_fixture(root.path(), redirected, boundary == Opening::Backup);
                let pointer = std::fs::read(&state.config_path).ok();
                let db = database_path(&state.paths);
                let replacement = root.path().join("other.db");
                seed_library(&replacement, replacement_old);
                let untouched = std::fs::read(&replacement).unwrap();
                let error = run_startup_with(&state, |step| {
                    if step == boundary {
                        std::fs::rename(&db, root.path().join("original.db")).unwrap();
                        std::fs::rename(&replacement, &db).unwrap();
                    }
                })
                .unwrap_err();
                assert_eq!(
                    error.library_failure,
                    Some(if boundary == Opening::Backup {
                        LibraryFailure::Backup
                    } else {
                        LibraryFailure::DatabaseAccess
                    })
                );
                assert!(!state.is_ready());
                assert!(state.pool.lock().unwrap().is_none());
                assert_eq!(std::fs::read(&db).unwrap(), untouched);
                assert!(sync::backup_list(&state.paths.backup).unwrap().is_empty());
                assert_eq!(std::fs::read(&state.config_path).ok(), pointer);
                assert_eq!(state.config_path.exists(), redirected);
                if redirected {
                    assert!(!root.path().join("data/prompthub.db").exists());
                }
            }
        }
    }

    #[test]
    fn live_launch_backup_does_not_authorize_another_v7_file() {
        reject_v7_substitute(false);
    }

    #[test]
    fn live_launch_backup_does_not_authorize_v7_overwritten_in_place() {
        reject_v7_substitute(true);
    }

    fn reject_v7_substitute(in_place: bool) {
        let root = TempDir::new().unwrap();
        let state = live_fixture(root.path(), false, true);
        let db = database_path(&state.paths);
        let substitute = root.path().join("other.db");
        seed_library(&substitute, true);
        let other = rusqlite::Connection::open(&substitute).unwrap();
        other
            .execute_batch("INSERT INTO settings (key, value) VALUES ('other', 'value')")
            .unwrap();
        drop(other);
        let error = run_startup_with(&state, |step| {
            if step == Opening::Pool {
                if in_place {
                    std::fs::write(&db, std::fs::read(&substitute).unwrap()).unwrap();
                } else {
                    std::fs::rename(&db, root.path().join("original.db")).unwrap();
                    std::fs::rename(&substitute, &db).unwrap();
                }
            }
        })
        .unwrap_err();
        assert_eq!(error.library_failure, Some(LibraryFailure::DatabaseAccess));
        assert!(!state.is_ready());
        let backups = sync::backup_list(&state.paths.backup).unwrap();
        assert_eq!(backups.len(), 1);
        let snapshot = state
            .paths
            .backup
            .join(&backups[0].id)
            .join("data/prompthub.db");
        for (path, expected) in [(snapshot, false), (db, true)] {
            let conn = rusqlite::Connection::open_with_flags(
                path,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
            )
            .unwrap();
            assert_eq!(storage::schema_version(&conn).unwrap(), 7);
            let other: bool = conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM settings WHERE key='other')",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(other, expected);
        }
    }

    #[test]
    fn live_launch_rejects_version_change_on_the_same_file() {
        let root = TempDir::new().unwrap();
        let state = live_fixture(root.path(), false, false);
        let db = database_path(&state.paths);
        let error = run_startup_with(&state, |step| {
            if step == Opening::Pool {
                seed_library(&db, true);
            }
        })
        .unwrap_err();
        assert_eq!(error.library_failure, Some(LibraryFailure::DatabaseAccess));
        assert!(!state.is_ready());
        let conn = rusqlite::Connection::open(&db).unwrap();
        assert_eq!(storage::schema_version(&conn).unwrap(), 7);
        assert!(sync::backup_list(&state.paths.backup).unwrap().is_empty());
    }

    #[test]
    fn live_launch_checks_wal_content_before_upgrading() {
        for changed in [false, true] {
            let root = TempDir::new().unwrap();
            let state = live_fixture(root.path(), true, true);
            let writer = rusqlite::Connection::open(database_path(&state.paths)).unwrap();
            writer
                .execute_batch(
                    "PRAGMA journal_mode = WAL; PRAGMA wal_autocheckpoint = 0;
                     INSERT INTO settings (key, value) VALUES ('wal', 'before');",
                )
                .unwrap();
            let result = run_startup_with(&state, |step| {
                if changed && step == Opening::Pool {
                    writer
                        .execute_batch("UPDATE settings SET value = 'after' WHERE key = 'wal'")
                        .unwrap();
                }
            });
            if changed {
                assert_eq!(
                    result.unwrap_err().library_failure,
                    Some(LibraryFailure::DatabaseAccess)
                );
                assert!(!state.is_ready());
                assert_eq!(storage::schema_version(&writer).unwrap(), 7);
            } else {
                result.unwrap();
                assert!(state.is_ready());
                assert_eq!(
                    storage::schema_version(&writer).unwrap(),
                    storage::CURRENT_SCHEMA_VERSION
                );
            }
            let backups = sync::backup_list(&state.paths.backup).unwrap();
            assert_eq!(backups.len(), 1);
            let saved = state
                .paths
                .backup
                .join(&backups[0].id)
                .join("data/prompthub.db");
            let reader = rusqlite::Connection::open_with_flags(
                saved,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
            )
            .unwrap();
            let value: String = reader
                .query_row("SELECT value FROM settings WHERE key = 'wal'", [], |row| {
                    row.get(0)
                })
                .unwrap();
            assert_eq!(value, "before");
            assert_eq!(storage::schema_version(&reader).unwrap(), 7);
        }
    }

    #[test]
    fn live_launch_upgrades_the_selected_library_after_a_v7_snapshot() {
        let root = TempDir::new().unwrap();
        let state = live_fixture(root.path(), true, true);
        run_startup(&state).unwrap();
        assert!(state.is_ready());
        let backups = sync::backup_list(&state.paths.backup).unwrap();
        assert_eq!(backups.len(), 1);
        let snapshot = state
            .paths
            .backup
            .join(&backups[0].id)
            .join("data/prompthub.db");
        let reader = rusqlite::Connection::open_with_flags(
            snapshot,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        assert_eq!(storage::schema_version(&reader).unwrap(), 7);
        let pool = state.pool.lock().unwrap();
        let writer = pool.as_ref().unwrap().get().unwrap();
        assert_eq!(
            storage::schema_version(&writer).unwrap(),
            storage::CURRENT_SCHEMA_VERSION
        );
        writer
            .execute_batch("DELETE FROM prompt_usage_events")
            .unwrap();
        assert!(has_deleted_at(&writer));
    }

    #[test]
    fn live_launch_upgrades_the_selected_library_after_a_v8_snapshot() {
        let root = TempDir::new().unwrap();
        let state = live_fixture_version(root.path(), true, 8);
        let db = database_path(&state.paths);
        {
            let conn = rusqlite::Connection::open(&db).unwrap();
            conn.execute(
                "INSERT INTO prompts (id, title, user_prompt, created_at, updated_at) VALUES ('v8p', 'V8', 'body', 1, 2)",
                [],
            )
            .unwrap();
        }
        run_startup(&state).unwrap();
        assert!(state.is_ready());
        let backups = sync::backup_list(&state.paths.backup).unwrap();
        assert_eq!(backups.len(), 1);
        let snapshot = state
            .paths
            .backup
            .join(&backups[0].id)
            .join("data/prompthub.db");
        let reader = rusqlite::Connection::open_with_flags(
            snapshot,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        assert_eq!(storage::schema_version(&reader).unwrap(), 8);
        assert!(!has_deleted_at(&reader));
        let pool = state.pool.lock().unwrap();
        let writer = pool.as_ref().unwrap().get().unwrap();
        assert_eq!(
            storage::schema_version(&writer).unwrap(),
            storage::CURRENT_SCHEMA_VERSION
        );
        assert!(has_deleted_at(&writer));
        let kept: (String, Option<i64>) = writer
            .query_row(
                "SELECT title, deleted_at FROM prompts WHERE id = 'v8p'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(kept, ("V8".to_string(), None));
    }

    #[test]
    fn live_launch_upgrades_populated_v9_with_synced_five_col_fts_and_passes_offline_preflight() {
        let root = TempDir::new().unwrap();
        let state = live_fixture_version(root.path(), true, 9);
        let db = database_path(&state.paths);
        {
            let conn = rusqlite::Connection::open(&db).unwrap();
            conn.execute_batch(
                "INSERT INTO prompts (id, title, description, system_prompt, user_prompt, tags, is_private, created_at, updated_at, deleted_at) VALUES
                 ('v9-pub', 'Populated V9 Active', 'searchable desc', 'sys', 'existing term', '[\"OrigTag\"]', 0, 1, 2, NULL),
                 ('v9-priv', 'Populated V9 Private', 'secret', 'sys', 'secret body', '[\"PrivTag\"]', 1, 1, 2, NULL),
                 ('v9-trash', 'Populated V9 Trashed', 'trashed', 'sys', 'trashed body', '[\"TrashTag\"]', 0, 1, 2, 100);
                 INSERT INTO prompt_versions (id, prompt_id, version, user_prompt, created_at)
                 VALUES ('v9-rev1', 'v9-pub', 1, 'existing term', 1);",
            )
            .unwrap();
            seed_v9_five_col_fts(&conn);
            let docsize_before: i64 = conn
                .query_row("SELECT COUNT(*) FROM prompts_fts_docsize", [], |r| r.get(0))
                .unwrap();
            assert_eq!(docsize_before, 1);
        }

        run_startup(&state).unwrap();
        assert!(state.is_ready());

        // Safety backup precondition: v9 snapshot preserved before upgrade.
        let backups = sync::backup_list(&state.paths.backup).unwrap();
        assert_eq!(backups.len(), 1);
        let snapshot = state
            .paths
            .backup
            .join(&backups[0].id)
            .join("data/prompthub.db");
        {
            let reader = rusqlite::Connection::open_with_flags(
                &snapshot,
                rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
            )
            .unwrap();
            assert_eq!(storage::schema_version(&reader).unwrap(), 9);
            assert!(!has_column(&reader, "prompts", "agents"));
            assert!(!has_column(&reader, "prompt_versions", "agents"));
            assert!(!storage::fts::has_expected_columns(&reader).unwrap());
        }

        {
            let pool = state.pool.lock().unwrap();
            let conn = pool.as_ref().unwrap().get().unwrap();
            assert_eq!(
                storage::schema_version(&conn).unwrap(),
                storage::CURRENT_SCHEMA_VERSION
            );
            assert!(has_column(&conn, "prompts", "agents"));
            assert!(has_column(&conn, "prompts", "models"));
            assert!(has_column(&conn, "prompt_versions", "agents"));
            assert!(has_column(&conn, "prompt_versions", "models"));
            assert!(storage::fts::has_expected_columns(&conn).unwrap());
            assert!(storage::fts::has_sync_triggers(&conn).unwrap());

            let kept: (String, String, String, String) = conn
                .query_row(
                    "SELECT title, tags, agents, models FROM prompts WHERE id = 'v9-pub'",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
                )
                .unwrap();
            assert_eq!(
                kept,
                (
                    "Populated V9 Active".to_string(),
                    r#"["OrigTag"]"#.to_string(),
                    "[]".to_string(),
                    "[]".to_string(),
                )
            );
            let rev_kept: (String, String) = conn
                .query_row(
                    "SELECT agents, models FROM prompt_versions WHERE id = 'v9-rev1'",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .unwrap();
            assert_eq!(rev_kept, ("[]".to_string(), "[]".to_string()));

            let count_match = |term: &str| -> i64 {
                conn.query_row(
                    "SELECT COUNT(*) FROM prompts_fts WHERE prompts_fts MATCH ?1",
                    [term],
                    |row| row.get(0),
                )
                .unwrap()
            };
            assert_eq!(count_match("Populated"), 1);
            assert_eq!(count_match("OrigTag"), 1);
            assert_eq!(count_match("Private"), 0);
            assert_eq!(count_match("Trashed"), 0);

            // Classification-only add and removal must reindex immediately.
            conn.execute(
                "UPDATE prompts SET agents = '[\"Claude Code\"]', models = '[\"GPT-5.4\"]' WHERE id = 'v9-pub'",
                [],
            )
            .unwrap();
            assert_eq!(count_match("Claude"), 1);
            assert_eq!(count_match("\"GPT-5.4\""), 1);

            conn.execute(
                "UPDATE prompts SET agents = '[]', models = '[]' WHERE id = 'v9-pub'",
                [],
            )
            .unwrap();
            assert_eq!(count_match("Claude"), 0);
            assert_eq!(count_match("\"GPT-5.4\""), 0);
            assert_eq!(count_match("Populated"), 1);
        }

        // Release desktop ownership and confirm offline helper preflight accepts the upgraded DB.
        drop(state);
        let (inspected_db, reader) = crate::helper::offline::inspect(root.path(), false).unwrap();
        assert_eq!(inspected_db, db);
        assert_eq!(
            storage::schema_version(&reader).unwrap(),
            storage::CURRENT_SCHEMA_VERSION
        );
    }

    #[test]
    fn live_launch_rolls_back_failed_v10_migration_and_preserves_v9_library() {
        let root = TempDir::new().unwrap();
        let state = live_fixture_version(root.path(), true, 9);
        let db = database_path(&state.paths);
        {
            let conn = rusqlite::Connection::open(&db).unwrap();
            conn.execute(
                "INSERT INTO prompts (id, title, user_prompt, tags, created_at, updated_at) VALUES ('v9p', 'KeptV9', 'body', '[\"Tag9\"]', 1, 2)",
                [],
            )
            .unwrap();
            seed_v9_five_col_fts(&conn);
        }
        let selected = state.selected_database.as_ref().unwrap();
        let backup =
            sync::backup_before_migration(&state.paths.data, &state.paths.backup, Some(selected))
                .unwrap()
                .unwrap();
        let err = storage::upgrade_existing_with_injected_failure_for_test(&db, selected, backup)
            .unwrap_err();
        assert!(err.message.contains("failed to apply schema migration 10"));
        let conn = rusqlite::Connection::open(&db).unwrap();
        assert_eq!(storage::schema_version(&conn).unwrap(), 9);
        assert!(!has_column(&conn, "prompts", "agents"));
        assert!(!has_column(&conn, "prompts", "models"));
        assert!(!has_column(&conn, "prompt_versions", "agents"));
        assert!(!has_column(&conn, "prompt_versions", "models"));
        assert!(!storage::fts::has_expected_columns(&conn).unwrap());
        let title_and_tags: (String, String) = conn
            .query_row(
                "SELECT title, tags FROM prompts WHERE id = 'v9p'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(
            title_and_tags,
            ("KeptV9".to_string(), r#"["Tag9"]"#.to_string())
        );
        let fts_hits: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM prompts_fts WHERE prompts_fts MATCH 'KeptV9'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(fts_hits, 1);
        assert_eq!(sync::backup_list(&state.paths.backup).unwrap().len(), 1);
    }

    #[test]
    fn live_launch_withdrawal_never_recreates_a_validated_database() {
        for redirected in [false, true] {
            for boundary in [Opening::Inspection, Opening::Backup, Opening::Pool] {
                let root = TempDir::new().unwrap();
                let state = live_fixture(root.path(), redirected, boundary == Opening::Backup);
                let default = root.path().join("data");
                let pointer = &state.config_path;
                let original = std::fs::read(pointer).ok();
                let db = database_path(&state.paths);
                let error = run_startup_with(&state, |step| {
                    if step == boundary {
                        assert!(crate::ownership::try_acquire(root.path())
                            .unwrap()
                            .is_none());
                        std::fs::remove_file(&db).unwrap();
                    }
                })
                .unwrap_err();
                let reason = if boundary == Opening::Backup {
                    LibraryFailure::Backup
                } else {
                    LibraryFailure::DatabaseAccess
                };
                assert_eq!(error.library_failure, Some(reason));
                assert_eq!(state.init_failure().unwrap().library_failure, Some(reason));
                assert!(!state.is_ready());
                assert!(state.pool.lock().unwrap().is_none());
                assert!(!db.exists());
                assert!(!default.join(data_path::DATABASE_FILE_NAME).exists());
                assert_eq!(std::fs::read(pointer).ok(), original);
                assert_eq!(pointer.exists(), redirected);
                assert!(sync::backup_list(&state.paths.backup).unwrap().is_empty());
            }
        }
    }

    #[test]
    fn initialize_storage_creates_database_and_schema() {
        let tmp = TempDir::new().unwrap();
        let paths = resolve_runtime_paths(tmp.path());
        ensure_directories(&paths).unwrap();

        let pool = initialize_storage_with(&paths, None, |_| {}).unwrap();
        assert!(database_path(&paths).exists());

        // Schema + FTS were applied: the base table and FTS table both exist.
        let conn = pool.get().unwrap();
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name IN ('prompts','prompts_fts')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(count, 2);
        assert_eq!(
            storage::schema_version(&conn).unwrap(),
            storage::CURRENT_SCHEMA_VERSION
        );
        assert!(sync::backup_list(&paths.backup).unwrap().is_empty());
    }

    #[test]
    fn initialize_storage_backs_up_existing_database_before_migration() {
        let tmp = TempDir::new().unwrap();
        let paths = resolve_runtime_paths(tmp.path());
        ensure_directories(&paths).unwrap();

        {
            let conn = rusqlite::Connection::open(database_path(&paths)).unwrap();
            conn.execute_batch(
                r#"
                CREATE TABLE prompts (
                  id TEXT PRIMARY KEY, title TEXT NOT NULL, description TEXT,
                  prompt_type TEXT NOT NULL DEFAULT 'text', system_prompt TEXT,
                  user_prompt TEXT NOT NULL, variables TEXT NOT NULL DEFAULT '[]',
                  tags TEXT NOT NULL DEFAULT '[]', folder_id TEXT,
                  images TEXT NOT NULL DEFAULT '[]', videos TEXT NOT NULL DEFAULT '[]',
                  is_favorite INTEGER NOT NULL DEFAULT 0, is_pinned INTEGER NOT NULL DEFAULT 0,
                  current_version INTEGER NOT NULL DEFAULT 0, usage_count INTEGER NOT NULL DEFAULT 0,
                  source TEXT, notes TEXT, last_ai_response TEXT,
                  created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
                );
                CREATE TABLE prompt_versions (
                  id TEXT PRIMARY KEY, prompt_id TEXT NOT NULL, version INTEGER NOT NULL,
                  system_prompt TEXT, user_prompt TEXT NOT NULL,
                  variables TEXT NOT NULL DEFAULT '[]', note TEXT, ai_response TEXT,
                  created_at INTEGER NOT NULL, UNIQUE(prompt_id, version)
                );
                INSERT INTO prompts (id,title,user_prompt,created_at,updated_at)
                  VALUES ('p1','T','U',0,0);
                INSERT INTO prompt_versions
                  (id,prompt_id,version,user_prompt,created_at)
                  VALUES ('v1','p1',1,'U',0);
                "#,
            )
            .unwrap();
        }

        let pool = initialize_storage_with(&paths, None, |_| {}).unwrap();
        let conn = pool.get().unwrap();
        assert_eq!(
            storage::schema_version(&conn).unwrap(),
            storage::CURRENT_SCHEMA_VERSION
        );
        assert_eq!(
            conn.query_row("SELECT title FROM prompts WHERE id = 'p1'", [], |row| {
                row.get::<_, String>(0)
            })
            .unwrap(),
            "T"
        );
        assert_eq!(sync::backup_list(&paths.backup).unwrap().len(), 1);
        let revision_title: String = conn
            .query_row(
                "SELECT title FROM prompt_versions WHERE id = 'v1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(revision_title, "T");
        let hits: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM prompts_fts WHERE prompts_fts MATCH 'T'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(hits, 1);
    }

    #[test]
    fn initialize_storage_rebuilds_fts_for_existing_prompts() {
        let tmp = TempDir::new().unwrap();
        let paths = resolve_runtime_paths(tmp.path());
        ensure_directories(&paths).unwrap();

        {
            let conn = rusqlite::Connection::open(database_path(&paths)).unwrap();
            storage::init_schema(&conn).unwrap();
            conn.execute(
                "INSERT INTO prompts (id, title, user_prompt, created_at, updated_at, is_private) \
                 VALUES ('p1', 'UniqueKeyword', 'body', 0, 0, 0)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO prompts (id, title, user_prompt, created_at, updated_at, is_private) \
                 VALUES ('priv', 'SecretTerm', 'private body', 0, 0, 1)",
                [],
            )
            .unwrap();
        }

        let pool = initialize_storage_with(&paths, None, |_| {}).unwrap();
        let conn = pool.get().unwrap();
        let hits: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM prompts_fts WHERE prompts_fts MATCH 'UniqueKeyword'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(hits, 1);
        let private_hits: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM prompts_fts WHERE prompts_fts MATCH 'SecretTerm'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(private_hits, 0);
        let indexed: i64 = conn
            .query_row("SELECT COUNT(*) FROM prompts_fts_docsize", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(indexed, 1);
    }

    #[test]
    fn initialize_storage_finalizes_leftover_running_rows() {
        let tmp = TempDir::new().unwrap();
        let paths = resolve_runtime_paths(tmp.path());
        ensure_directories(&paths).unwrap();

        {
            let conn = rusqlite::Connection::open(database_path(&paths)).unwrap();
            storage::init_schema(&conn).unwrap();
            conn.execute(
                "INSERT INTO prompts (id, title, user_prompt, created_at, updated_at)
                 VALUES ('p1', 'T', 'U', 0, 0)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO prompt_versions (id, prompt_id, version, user_prompt, created_at)
                 VALUES ('v1', 'p1', 1, 'U', 0)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO prompt_runs (id, prompt_revision_id, profile_revision_id, status, started_at)
                 VALUES ('r1', 'v1', 'profile', 'running', 0)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO test_sets (id, name, created_at, updated_at) VALUES ('ts1', 'S', 0, 0)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO evaluation_runs (id, test_set_id, prompt_revision_ids, profile_revision_ids, evaluator_ids, status, total_cells, started_at, runtime_version)
                 VALUES ('er1', 'ts1', '[]', '[]', '[]', 'running', 1, 0, 'evaluation-v1')",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO evaluation_cells (id, evaluation_run_id, prompt_revision_id, profile_revision_id, test_case_id, status, cache_key, sort_order)
                 VALUES ('c1', 'er1', 'v1', 'profile', 'case', 'running', 'k', 0)",
                [],
            )
            .unwrap();
        }

        let pool = initialize_storage_with(&paths, None, |_| {}).unwrap();
        let conn = pool.get().unwrap();
        let run_status: String = conn
            .query_row(
                "SELECT status FROM prompt_runs WHERE id = 'r1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let cell_status: String = conn
            .query_row(
                "SELECT status FROM evaluation_cells WHERE id = 'c1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_ne!(run_status, "running");
        assert_ne!(cell_status, "running");
    }

    #[test]
    fn run_startup_opens_the_ready_gate_and_installs_the_pool() {
        let tmp = TempDir::new().unwrap();
        let paths = resolve_runtime_paths(tmp.path());
        let state = AppState::new(paths);

        run_startup(&state).unwrap();

        assert!(state.is_ready());
        assert!(state.init_error().is_none());
        assert!(state.pool.lock().unwrap().is_some());
    }

    #[test]
    fn run_startup_records_fatal_error_and_keeps_gate_closed_on_failure() {
        // Make the data directory uncreatable by placing a file where the
        // application-data root must be.
        let tmp = TempDir::new().unwrap();
        let file = tmp.path().join("not-a-dir");
        std::fs::write(&file, b"x").unwrap();
        let paths = resolve_runtime_paths(&file);
        let state = AppState::new(paths);

        let err = run_startup(&state).unwrap_err();
        assert_eq!(err.code_str(), "IO");
        assert!(!state.is_ready());
        assert!(state.init_error().is_some());
        assert_eq!(
            state.init_failure().map(|error| error.code),
            Some(crate::error::ErrorCode::Io)
        );
        assert!(state.pool.lock().unwrap().is_none());
    }
    #[test]
    fn configured_selection_fails_before_default_database_creation() {
        for raw in [
            "{",
            "{\"dataPath\":\"relative\",\"updatedAt\":\"fixture\"}",
            "{\"dataPath\":\"\",\"updatedAt\":\"fixture\"}",
        ] {
            let tmp = TempDir::new().unwrap();
            let config = data_path::bootstrap_config_path(tmp.path());
            std::fs::create_dir_all(config.parent().unwrap()).unwrap();
            std::fs::write(&config, raw).unwrap();
            let state = state_from_base(tmp.path());
            assert!(run_startup(&state).is_err());
            assert!(!state.is_ready());
            assert!(state.pool.lock().unwrap().is_none());
            assert!(!database_path(&state.paths).exists());
            assert_eq!(std::fs::read_to_string(&config).unwrap(), raw);
        }
    }

    #[test]
    fn unavailable_or_unreadable_selection_does_not_create_replacement_library() {
        let tmp = TempDir::new().unwrap();
        let config = data_path::bootstrap_config_path(tmp.path());
        std::fs::create_dir_all(config.parent().unwrap()).unwrap();
        let missing = tmp.path().join("missing");
        std::fs::write(
            &config,
            serde_json::to_vec(&serde_json::json!({"dataPath":missing,"updatedAt":"fixture"}))
                .unwrap(),
        )
        .unwrap();
        let state = state_from_base(tmp.path());
        assert!(run_startup(&state).is_err());
        assert!(!missing.exists());
        assert!(!database_path(&state.paths).exists());
        drop(state);
        std::fs::remove_file(&config).unwrap();
        std::fs::create_dir(&config).unwrap();
        let state = state_from_base(tmp.path());
        assert_eq!(run_startup(&state).unwrap_err().code_str(), "IO");
        assert!(!database_path(&state.paths).exists());
    }

    #[test]
    fn restart_uses_last_selection_and_keeps_sibling_roots() {
        let tmp = TempDir::new().unwrap();
        let base = tmp.path().join("app");
        let mut state = state_from_base(&base);
        run_startup(&state).unwrap();
        let default_paths = state.paths.clone();
        let pointer = state.config_path.clone();
        for target in [
            tmp.path().join("one"),
            tmp.path().join("two"),
            default_paths.data.clone(),
        ] {
            Preview::path(&state, &target, target == default_paths.data)
                .unwrap()
                .confirm(&state, true)
                .unwrap();
            drop(state);
            state = state_from_base(&base);
            run_startup(&state).unwrap();
            assert_eq!(state.paths.data, target.canonicalize().unwrap());
            assert_eq!(state.config_path, pointer);
            assert_eq!(state.paths.media, default_paths.media);
            assert_eq!(state.paths.rule, default_paths.rule);
            assert_eq!(state.paths.backup, default_paths.backup);
            assert_eq!(state.paths.log, default_paths.log);
            assert!(
                !data_path::get_status(&state.paths.data, &pointer)
                    .unwrap()
                    .restart_required
            );
            let connection = crate::commands::read_conn(&state).unwrap();
            assert_eq!(
                std::path::Path::new(connection.path().unwrap())
                    .canonicalize()
                    .unwrap(),
                database_path(&state.paths).canonicalize().unwrap()
            );
        }
    }
}
