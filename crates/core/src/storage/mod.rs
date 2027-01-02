//! Storage_Engine: SQLite persistence for the desktop and helper.
//!
//! This module owns the SQLite connection pool and the fresh, desktop-only schema
//! defined in the design document ("Data Models / Storage_Engine schema"). It
//! provides:
//!
//! - [`create_pool`] / [`create_memory_pool`]: build an r2d2 pool whose
//!   connections are configured with the required PRAGMAs (`journal_mode=WAL`,
//!   `synchronous=NORMAL`, `foreign_keys=ON`, `busy_timeout`) via a connection
//!   customizer so every pooled connection is consistent (Requirements 4.1,
//!   4.10, 4.11).
//! - [`init_schema`]: execute every `CREATE TABLE IF NOT EXISTS` statement plus
//!   the supporting indexes, idempotently (Requirements 4.2, 4.6).
//!
//! Startup runs [`fts::init_fts`] after the base schema is ready.

pub mod mapping;
pub mod time;

#[cfg(test)]
pub mod proptest_roundtrip;

#[cfg(test)]
pub mod proptest_atomicity;

use r2d2::{CustomizeConnection, ManageConnection, Pool};
use r2d2_sqlite::SqliteConnectionManager;
use rusqlite::Connection;

use crate::error::AppError;

mod existing;
mod snapshot;

pub(crate) use existing::{validate_library_tables, ExistingDatabase};
pub mod fts;
pub use snapshot::snapshot_database;
pub(crate) use snapshot::{snapshot_checked, MigrationSnapshot};

/// The connection pool type used throughout the Storage_Engine.
///
/// Replaces the former `DbPool = ()` placeholder in [`crate::state`].
pub type DbPool = Pool<SqliteConnectionManager>;

/// Busy-timeout applied to every pooled connection, in milliseconds.
///
/// Gives writers up to this long to acquire the database lock before returning
/// `SQLITE_BUSY`, which smooths over brief contention between pooled connections
/// under WAL.
pub(crate) const BUSY_TIMEOUT_MS: u64 = 5_000;

/// Latest ordered schema migration understood by this binary.
pub const CURRENT_SCHEMA_VERSION: u32 = 10;

type MigrationHook = fn(&rusqlite::Transaction<'_>) -> Result<(), AppError>;

struct Migration {
    version: u32,
    sql: &'static str,
    after: Option<MigrationHook>,
}

const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        // Version 1 adopts the pre-migration desktop schema as the baseline.
        sql: "",
        after: None,
    },
    Migration {
        version: 2,
        sql: r#"
ALTER TABLE prompt_versions ADD COLUMN title TEXT NOT NULL DEFAULT '';
ALTER TABLE prompt_versions ADD COLUMN description TEXT;
ALTER TABLE prompt_versions ADD COLUMN prompt_type TEXT NOT NULL DEFAULT 'text';
ALTER TABLE prompt_versions ADD COLUMN tags TEXT NOT NULL DEFAULT '[]';
ALTER TABLE prompt_versions ADD COLUMN folder_id TEXT;
ALTER TABLE prompt_versions ADD COLUMN images TEXT NOT NULL DEFAULT '[]';
ALTER TABLE prompt_versions ADD COLUMN videos TEXT NOT NULL DEFAULT '[]';
ALTER TABLE prompt_versions ADD COLUMN is_favorite INTEGER NOT NULL DEFAULT 0;
ALTER TABLE prompt_versions ADD COLUMN is_pinned INTEGER NOT NULL DEFAULT 0;
ALTER TABLE prompt_versions ADD COLUMN source TEXT;
ALTER TABLE prompt_versions ADD COLUMN notes TEXT;
ALTER TABLE prompt_versions ADD COLUMN source_action TEXT NOT NULL DEFAULT 'manual';
ALTER TABLE prompt_versions ADD COLUMN parent_revision_id TEXT;

UPDATE prompt_versions
SET title = COALESCE((SELECT title FROM prompts WHERE prompts.id = prompt_versions.prompt_id), ''),
    description = (SELECT description FROM prompts WHERE prompts.id = prompt_versions.prompt_id),
    prompt_type = COALESCE((SELECT prompt_type FROM prompts WHERE prompts.id = prompt_versions.prompt_id), 'text'),
    tags = COALESCE((SELECT tags FROM prompts WHERE prompts.id = prompt_versions.prompt_id), '[]'),
    folder_id = (SELECT folder_id FROM prompts WHERE prompts.id = prompt_versions.prompt_id),
    images = COALESCE((SELECT images FROM prompts WHERE prompts.id = prompt_versions.prompt_id), '[]'),
    videos = COALESCE((SELECT videos FROM prompts WHERE prompts.id = prompt_versions.prompt_id), '[]'),
    is_favorite = COALESCE((SELECT is_favorite FROM prompts WHERE prompts.id = prompt_versions.prompt_id), 0),
    is_pinned = COALESCE((SELECT is_pinned FROM prompts WHERE prompts.id = prompt_versions.prompt_id), 0),
    source = (SELECT source FROM prompts WHERE prompts.id = prompt_versions.prompt_id),
    notes = (SELECT notes FROM prompts WHERE prompts.id = prompt_versions.prompt_id);

CREATE INDEX IF NOT EXISTS idx_versions_parent ON prompt_versions(parent_revision_id);
        "#,
        after: None,
    },
    Migration {
        version: 3,
        sql: r#"
ALTER TABLE prompts ADD COLUMN is_private INTEGER NOT NULL DEFAULT 0;
ALTER TABLE prompt_versions ADD COLUMN is_private INTEGER NOT NULL DEFAULT 0;
"#,
        after: None,
    },
    Migration {
        version: 4,
        sql: r#"
ALTER TABLE prompts ADD COLUMN messages TEXT NOT NULL DEFAULT '[]';
ALTER TABLE prompt_versions ADD COLUMN messages TEXT NOT NULL DEFAULT '[]';

CREATE TABLE execution_profile_revisions (
  id TEXT PRIMARY KEY,
  profile_id TEXT NOT NULL,
  revision INTEGER NOT NULL,
  name TEXT NOT NULL,
  provider TEXT NOT NULL CHECK(provider IN ('mock','openai-compatible')),
  endpoint TEXT,
  model TEXT NOT NULL,
  parameters TEXT NOT NULL DEFAULT '{}',
  credential TEXT,
  created_at INTEGER NOT NULL,
  UNIQUE(profile_id, revision)
);

CREATE TABLE prompt_runs (
  id TEXT PRIMARY KEY,
  prompt_revision_id TEXT NOT NULL,
  profile_revision_id TEXT NOT NULL,
  test_case_id TEXT,
  inputs TEXT NOT NULL DEFAULT '{}',
  rendered_messages TEXT NOT NULL DEFAULT '[]',
  output TEXT,
  status TEXT NOT NULL CHECK(status IN ('running','success','error','cancelled')),
  error TEXT,
  started_at INTEGER NOT NULL,
  completed_at INTEGER,
  duration_ms INTEGER,
  usage TEXT,
  cache_key TEXT
);

CREATE TABLE test_sets (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);

CREATE TABLE test_cases (
  id TEXT PRIMARY KEY,
  test_set_id TEXT NOT NULL REFERENCES test_sets(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  inputs TEXT NOT NULL DEFAULT '{}',
  expected_output TEXT,
  annotations TEXT NOT NULL DEFAULT '{}',
  sort_order INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE evaluator_configs (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  kind TEXT NOT NULL CHECK(kind IN ('manual','exact','contains','regex','numeric')),
  config TEXT NOT NULL DEFAULT '{}',
  created_at INTEGER NOT NULL
);

CREATE TABLE evaluation_runs (
  id TEXT PRIMARY KEY,
  test_set_id TEXT NOT NULL,
  prompt_revision_ids TEXT NOT NULL,
  profile_revision_ids TEXT NOT NULL,
  evaluator_ids TEXT NOT NULL,
  status TEXT NOT NULL CHECK(status IN ('running','success','error','cancelled')),
  total_cells INTEGER NOT NULL,
  completed_cells INTEGER NOT NULL DEFAULT 0,
  failed_cells INTEGER NOT NULL DEFAULT 0,
  started_at INTEGER NOT NULL,
  completed_at INTEGER,
  runtime_version TEXT NOT NULL
);

CREATE TABLE evaluation_cells (
  id TEXT PRIMARY KEY,
  evaluation_run_id TEXT NOT NULL REFERENCES evaluation_runs(id) ON DELETE CASCADE,
  prompt_revision_id TEXT NOT NULL,
  profile_revision_id TEXT NOT NULL,
  test_case_id TEXT NOT NULL,
  prompt_run_id TEXT,
  status TEXT NOT NULL CHECK(status IN ('pending','running','success','error','cancelled','skipped')),
  cache_hit INTEGER NOT NULL DEFAULT 0,
  results TEXT NOT NULL DEFAULT '[]',
  error TEXT,
  cache_key TEXT NOT NULL,
  sort_order INTEGER NOT NULL
);

CREATE TABLE prompt_labels (
  prompt_id TEXT NOT NULL,
  label TEXT NOT NULL,
  prompt_revision_id TEXT NOT NULL,
  updated_at INTEGER NOT NULL,
  PRIMARY KEY(prompt_id, label)
);

CREATE TABLE prompt_label_history (
  id TEXT PRIMARY KEY,
  prompt_id TEXT NOT NULL,
  label TEXT NOT NULL,
  from_revision_id TEXT,
  to_revision_id TEXT NOT NULL,
  action TEXT NOT NULL CHECK(action IN ('move','rollback')),
  created_at INTEGER NOT NULL
);

CREATE INDEX idx_profile_revisions_profile ON execution_profile_revisions(profile_id, revision);
CREATE INDEX idx_prompt_runs_started ON prompt_runs(started_at DESC);
CREATE INDEX idx_prompt_runs_revision ON prompt_runs(prompt_revision_id, profile_revision_id);
CREATE INDEX idx_test_cases_set ON test_cases(test_set_id, sort_order);
CREATE INDEX idx_evaluation_runs_started ON evaluation_runs(started_at DESC);
CREATE INDEX idx_evaluation_cells_run ON evaluation_cells(evaluation_run_id, sort_order);
CREATE INDEX idx_evaluation_cells_cache ON evaluation_cells(cache_key, status);
CREATE INDEX idx_label_history_prompt ON prompt_label_history(prompt_id, label, created_at DESC);
"#,
        after: None,
    },
    Migration {
        version: 5,
        sql: r#"
CREATE TABLE prompt_type_definitions (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  normalized_name TEXT NOT NULL UNIQUE,
  base_kind TEXT NOT NULL CHECK(base_kind IN ('text','image','video')),
  created_at INTEGER NOT NULL
);

ALTER TABLE prompts ADD COLUMN type_definition_id TEXT REFERENCES prompt_type_definitions(id);
ALTER TABLE prompt_versions ADD COLUMN type_definition_id TEXT;
ALTER TABLE prompt_versions ADD COLUMN type_definition_name TEXT;
ALTER TABLE prompt_versions ADD COLUMN type_definition_base_kind TEXT CHECK(type_definition_base_kind IN ('text','image','video'));

CREATE INDEX idx_prompts_type_definition ON prompts(type_definition_id);
CREATE INDEX idx_versions_type_definition ON prompt_versions(type_definition_id);
"#,
        after: None,
    },
    Migration {
        version: 6,
        sql: r#"
CREATE TABLE IF NOT EXISTS prompt_references (
  id TEXT PRIMARY KEY,
  source_prompt_id TEXT NOT NULL REFERENCES prompts(id) ON DELETE CASCADE,
  target_prompt_id TEXT REFERENCES prompts(id) ON DELETE SET NULL,
  token_title TEXT NOT NULL,
  resolution TEXT NOT NULL CHECK(resolution IN ('resolved','missing','ambiguous')),
  created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_prompt_refs_source ON prompt_references(source_prompt_id);
CREATE INDEX IF NOT EXISTS idx_prompt_refs_target ON prompt_references(target_prompt_id);
"#,
        after: None,
    },
    Migration {
        version: 7,
        sql: r#"
CREATE TABLE IF NOT EXISTS test_sets (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS prompt_runs (
  id TEXT PRIMARY KEY,
  prompt_revision_id TEXT NOT NULL,
  profile_revision_id TEXT NOT NULL,
  test_case_id TEXT,
  inputs TEXT NOT NULL DEFAULT '{}',
  rendered_messages TEXT NOT NULL DEFAULT '[]',
  output TEXT,
  status TEXT NOT NULL CHECK(status IN ('running','success','error','cancelled')),
  error TEXT,
  started_at INTEGER NOT NULL,
  completed_at INTEGER,
  duration_ms INTEGER,
  usage TEXT,
  cache_key TEXT
);

CREATE TABLE IF NOT EXISTS evaluation_runs (
  id TEXT PRIMARY KEY,
  test_set_id TEXT NOT NULL,
  prompt_revision_ids TEXT NOT NULL,
  profile_revision_ids TEXT NOT NULL,
  evaluator_ids TEXT NOT NULL,
  status TEXT NOT NULL CHECK(status IN ('running','success','error','cancelled')),
  total_cells INTEGER NOT NULL,
  completed_cells INTEGER NOT NULL DEFAULT 0,
  failed_cells INTEGER NOT NULL DEFAULT 0,
  started_at INTEGER NOT NULL,
  completed_at INTEGER,
  runtime_version TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS evaluation_cells (
  id TEXT PRIMARY KEY,
  evaluation_run_id TEXT NOT NULL REFERENCES evaluation_runs(id) ON DELETE CASCADE,
  prompt_revision_id TEXT NOT NULL,
  profile_revision_id TEXT NOT NULL,
  test_case_id TEXT NOT NULL,
  prompt_run_id TEXT,
  status TEXT NOT NULL CHECK(status IN ('pending','running','success','error','cancelled','skipped')),
  cache_hit INTEGER NOT NULL DEFAULT 0,
  results TEXT NOT NULL DEFAULT '[]',
  error TEXT,
  cache_key TEXT NOT NULL,
  sort_order INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS prompt_labels (
  prompt_id TEXT NOT NULL,
  label TEXT NOT NULL,
  prompt_revision_id TEXT NOT NULL,
  updated_at INTEGER NOT NULL,
  PRIMARY KEY(prompt_id, label)
);

DELETE FROM prompt_labels
 WHERE prompt_id NOT IN (SELECT id FROM prompts)
    OR prompt_revision_id NOT IN (SELECT id FROM prompt_versions);
DELETE FROM prompt_runs
 WHERE prompt_revision_id NOT IN (SELECT id FROM prompt_versions);
DELETE FROM evaluation_cells
 WHERE evaluation_run_id IN (
   SELECT id FROM evaluation_runs WHERE test_set_id NOT IN (SELECT id FROM test_sets)
 )
    OR evaluation_run_id NOT IN (SELECT id FROM evaluation_runs);
DELETE FROM evaluation_runs
 WHERE test_set_id NOT IN (SELECT id FROM test_sets);

CREATE TABLE prompt_labels_v7 (
  prompt_id TEXT NOT NULL REFERENCES prompts(id) ON DELETE CASCADE,
  label TEXT NOT NULL,
  prompt_revision_id TEXT NOT NULL,
  updated_at INTEGER NOT NULL,
  PRIMARY KEY(prompt_id, label)
);
INSERT INTO prompt_labels_v7 SELECT * FROM prompt_labels;
DROP TABLE prompt_labels;
ALTER TABLE prompt_labels_v7 RENAME TO prompt_labels;

CREATE TABLE prompt_runs_v7 (
  id TEXT PRIMARY KEY,
  prompt_revision_id TEXT NOT NULL REFERENCES prompt_versions(id) ON DELETE CASCADE,
  profile_revision_id TEXT NOT NULL,
  test_case_id TEXT,
  inputs TEXT NOT NULL DEFAULT '{}',
  rendered_messages TEXT NOT NULL DEFAULT '[]',
  output TEXT,
  status TEXT NOT NULL CHECK(status IN ('running','success','error','cancelled')),
  error TEXT,
  started_at INTEGER NOT NULL,
  completed_at INTEGER,
  duration_ms INTEGER,
  usage TEXT,
  cache_key TEXT
);
INSERT INTO prompt_runs_v7 SELECT * FROM prompt_runs;
DROP TABLE prompt_runs;
ALTER TABLE prompt_runs_v7 RENAME TO prompt_runs;
CREATE INDEX IF NOT EXISTS idx_prompt_runs_started ON prompt_runs(started_at DESC);
CREATE INDEX IF NOT EXISTS idx_prompt_runs_revision ON prompt_runs(prompt_revision_id, profile_revision_id);

CREATE TABLE evaluation_runs_v7 (
  id TEXT PRIMARY KEY,
  test_set_id TEXT NOT NULL REFERENCES test_sets(id) ON DELETE CASCADE,
  prompt_revision_ids TEXT NOT NULL,
  profile_revision_ids TEXT NOT NULL,
  evaluator_ids TEXT NOT NULL,
  status TEXT NOT NULL CHECK(status IN ('running','success','error','cancelled')),
  total_cells INTEGER NOT NULL,
  completed_cells INTEGER NOT NULL DEFAULT 0,
  failed_cells INTEGER NOT NULL DEFAULT 0,
  started_at INTEGER NOT NULL,
  completed_at INTEGER,
  runtime_version TEXT NOT NULL
);
INSERT INTO evaluation_runs_v7 SELECT * FROM evaluation_runs;
CREATE TABLE evaluation_cells_v7 (
  id TEXT PRIMARY KEY,
  evaluation_run_id TEXT NOT NULL REFERENCES evaluation_runs_v7(id) ON DELETE CASCADE,
  prompt_revision_id TEXT NOT NULL,
  profile_revision_id TEXT NOT NULL,
  test_case_id TEXT NOT NULL,
  prompt_run_id TEXT,
  status TEXT NOT NULL CHECK(status IN ('pending','running','success','error','cancelled','skipped')),
  cache_hit INTEGER NOT NULL DEFAULT 0,
  results TEXT NOT NULL DEFAULT '[]',
  error TEXT,
  cache_key TEXT NOT NULL,
  sort_order INTEGER NOT NULL
);
INSERT INTO evaluation_cells_v7 SELECT * FROM evaluation_cells;
DROP TABLE evaluation_cells;
DROP TABLE evaluation_runs;
ALTER TABLE evaluation_runs_v7 RENAME TO evaluation_runs;
ALTER TABLE evaluation_cells_v7 RENAME TO evaluation_cells;
CREATE INDEX IF NOT EXISTS idx_evaluation_runs_started ON evaluation_runs(started_at DESC);
CREATE INDEX IF NOT EXISTS idx_evaluation_cells_run ON evaluation_cells(evaluation_run_id, sort_order);
CREATE INDEX IF NOT EXISTS idx_evaluation_cells_cache ON evaluation_cells(cache_key, status);
"#,
        after: None,
    },
    Migration {
        version: 8,
        // Usage history for the Dashboard trend: one row per `increment_usage`
        // call. Events cascade with their prompt; historical `usage_count`
        // totals are intentionally not backfilled.
        sql: r#"
CREATE TABLE IF NOT EXISTS prompt_usage_events (
  id TEXT PRIMARY KEY,
  prompt_id TEXT NOT NULL REFERENCES prompts(id) ON DELETE CASCADE,
  used_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_usage_events_used_at ON prompt_usage_events(used_at);
CREATE INDEX IF NOT EXISTS idx_usage_events_prompt ON prompt_usage_events(prompt_id, used_at);
"#,
        after: None,
    },
    Migration {
        version: 9,
        // Nullable soft-delete timestamp (epoch milliseconds) backing Trash.
        // Rows with `deleted_at IS NULL` belong to the Active Library.
        sql: "ALTER TABLE prompts ADD COLUMN deleted_at INTEGER;\nCREATE INDEX IF NOT EXISTS idx_prompts_deleted_at ON prompts(deleted_at);\n",
        after: None,
    },
    Migration {
        version: 10,
        // Public Target Agent and Target Model classification arrays on prompts
        // and revisions, plus explicit 7-column FTS5 virtual table recreation
        // and unconditional active-public repopulation.
        sql: r#"
ALTER TABLE prompts ADD COLUMN agents TEXT NOT NULL DEFAULT '[]';
ALTER TABLE prompts ADD COLUMN models TEXT NOT NULL DEFAULT '[]';
ALTER TABLE prompt_versions ADD COLUMN agents TEXT NOT NULL DEFAULT '[]';
ALTER TABLE prompt_versions ADD COLUMN models TEXT NOT NULL DEFAULT '[]';
"#,
        after: Some(fts::recreate_fts_in_tx),
    },
];

/// r2d2 connection customizer that applies the Storage_Engine PRAGMAs to every
/// connection the pool hands out.
///
/// Running these on acquisition (rather than once at pool creation) guarantees
/// each physical connection in the pool shares the same durability and
/// concurrency configuration.
#[derive(Debug)]
struct PragmaCustomizer;

impl CustomizeConnection<Connection, rusqlite::Error> for PragmaCustomizer {
    fn on_acquire(&self, conn: &mut Connection) -> Result<(), rusqlite::Error> {
        apply_pragmas(conn)
    }
}

/// Applies the required PRAGMAs to a single connection.
///
/// - `journal_mode=WAL`: write-ahead logging for read/write concurrency.
/// - `synchronous=NORMAL`: durable under WAL while avoiding an fsync per commit.
/// - `foreign_keys=ON`: enforce the `ON DELETE CASCADE`/`SET NULL` relationships.
/// - `busy_timeout`: wait briefly for locks instead of failing immediately.
///
/// `execute_batch` is used because `PRAGMA journal_mode = WAL` returns the
/// resulting mode as a result row; `execute_batch` runs the statements and
/// discards any rows, which `execute`/`pragma_update` do not reliably do across
/// rusqlite versions. (For an in-memory database WAL is unsupported and is left
/// as the default journal mode, which is expected.)
fn apply_pragmas(conn: &Connection) -> Result<(), rusqlite::Error> {
    conn.execute_batch(&format!(
        "PRAGMA journal_mode = WAL;\n\
         PRAGMA synchronous = NORMAL;\n\
         PRAGMA foreign_keys = ON;\n\
         PRAGMA busy_timeout = {BUSY_TIMEOUT_MS};"
    ))
}

/// Creates a connection pool backed by the SQLite database file at `db_path`.
///
/// The parent directory is expected to exist (the Data_Path_Manager creates the
/// runtime directories at startup). Each connection is configured with the
/// Storage_Engine PRAGMAs via [`PragmaCustomizer`].
pub fn create_pool(db_path: impl AsRef<std::path::Path>) -> Result<DbPool, AppError> {
    let manager = SqliteConnectionManager::file(db_path.as_ref());
    build_pool(manager)
}

fn existing_manager(path: &std::path::Path, selected: ExistingDatabase) -> SqliteConnectionManager {
    // r2d2 uses this same manager for replacements and later pool expansion.
    let expected_path = path.to_owned();
    SqliteConnectionManager::file(path)
        .with_flags(rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)
        .with_init(move |conn| {
            // SQLite can silently downgrade READ_WRITE when permissions change.
            if conn.is_readonly(rusqlite::MAIN_DB)? {
                return Err(rusqlite::Error::SqliteFailure(
                    rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_READONLY),
                    None,
                ));
            }
            selected.check(&expected_path, conn).map_err(|error| {
                rusqlite::Error::SqliteFailure(
                    rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_CANTOPEN),
                    Some(error.message),
                )
            })
        })
}

/// Only called after a verified backup. Never run fresh-schema initialization
/// on a live connection or allow the old version into a replacement pool.
pub(crate) fn upgrade_existing(
    path: &std::path::Path,
    selected: &ExistingDatabase,
    backup: MigrationSnapshot,
) -> Result<(), AppError> {
    upgrade_existing_with_migrations(path, selected, backup, MIGRATIONS)
}

fn upgrade_existing_with_migrations(
    path: &std::path::Path,
    selected: &ExistingDatabase,
    backup: MigrationSnapshot,
    migrations: &[Migration],
) -> Result<(), AppError> {
    let conn = existing_manager(path, selected.clone())
        .connect()
        .map_err(|e| AppError::io(format!("cannot open database for migration: {e}")))?;
    // Do not switch journal modes before verifying the snapshot. The pool
    // applies its normal WAL and synchronous settings after commit.
    conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 0;")
        .map_err(|e| AppError::io(format!("cannot configure database for migration: {e}")))?;
    let tx = conn
        .unchecked_transaction()
        .map_err(|e| AppError::io(format!("cannot begin live migration: {e}")))?;
    selected.check(path, &tx)?;
    backup.verify(&tx)?;
    migrate_from(migrations, selected.version, |migration| {
        selected
            .at_version(migration.version - 1)
            .check(path, &tx)?;
        apply_migration(&tx, migration)
    })?;
    tx.commit()
        .map_err(|e| AppError::io(format!("cannot commit live migration: {e}")))
}

#[cfg(test)]
pub(crate) fn upgrade_existing_with_injected_failure_for_test(
    path: &std::path::Path,
    selected: &ExistingDatabase,
    backup: MigrationSnapshot,
) -> Result<(), AppError> {
    let failing = [Migration {
        version: CURRENT_SCHEMA_VERSION,
        sql: "ALTER TABLE prompts ADD COLUMN agents TEXT NOT NULL DEFAULT '[]';\n\
              ALTER TABLE prompts ADD COLUMN models TEXT NOT NULL DEFAULT '[]';\n\
              ALTER TABLE prompt_versions ADD COLUMN agents TEXT NOT NULL DEFAULT '[]';\n\
              ALTER TABLE prompt_versions ADD COLUMN models TEXT NOT NULL DEFAULT '[]';\n\
              DROP TRIGGER IF EXISTS prompts_ai;\n\
              DROP TRIGGER IF EXISTS prompts_ad;\n\
              DROP TRIGGER IF EXISTS prompts_au;\n\
              DROP TABLE IF EXISTS prompts_fts;\n\
              THIS IS INVALID SQL;\n",
        after: None,
    }];
    upgrade_existing_with_migrations(path, selected, backup, &failing)
}

pub(crate) fn open_existing_pool(
    path: &std::path::Path,
    selected: &ExistingDatabase,
) -> Result<DbPool, AppError> {
    let manager = existing_manager(path, selected.current());
    // Surface a stale selection immediately, not after r2d2's retry timeout.
    manager
        .connect()
        .map_err(|e| AppError::io(format!("cannot reopen selected database: {e}")))?;
    build_pool(manager)
}

/// Creates an in-memory pool for tests and ephemeral use.
///
/// Uses a shared-cache in-memory database with a single connection so the schema
/// initialized on one checkout is visible to subsequent checkouts within the same
/// pool, which is convenient for unit tests.
pub fn create_memory_pool() -> Result<DbPool, AppError> {
    let manager = SqliteConnectionManager::memory();
    Pool::builder()
        .max_size(1)
        .connection_customizer(Box::new(PragmaCustomizer))
        .build(manager)
        .map_err(|e| AppError::io(format!("failed to build in-memory connection pool: {e}")))
}

/// Builds a pool from the given manager with the PRAGMA customizer attached.
fn build_pool(manager: SqliteConnectionManager) -> Result<DbPool, AppError> {
    Pool::builder()
        .connection_customizer(Box::new(PragmaCustomizer))
        .build(manager)
        .map_err(|e| AppError::io(format!("failed to build connection pool: {e}")))
}

/// Initializes the fresh, desktop-only schema on the given connection.
///
/// Executes every `CREATE TABLE IF NOT EXISTS` and `CREATE INDEX IF NOT EXISTS`
/// statement in a single batch, wrapped in a transaction so the schema is applied
/// atomically. Safe to call repeatedly: every statement is `IF NOT EXISTS`, so an
/// already-initialized database is left unchanged (Requirement 4.6).
///
/// The FTS5 virtual table and its sync triggers are intentionally *not* created
/// here; see [`fts::init_fts`].
pub fn init_schema(conn: &Connection) -> Result<(), AppError> {
    if schema_version(conn)? == 0 && !table_exists(conn, "prompts")? {
        let tx = conn
            .unchecked_transaction()
            .map_err(|e| AppError::internal(format!("failed to start schema creation: {e}")))?;
        tx.execute_batch(SCHEMA_SQL)
            .map_err(|e| AppError::internal(format!("failed to create schema: {e}")))?;
        tx.pragma_update(None, "user_version", CURRENT_SCHEMA_VERSION)
            .map_err(|e| AppError::internal(format!("failed to record schema version: {e}")))?;
        tx.commit()
            .map_err(|e| AppError::internal(format!("failed to commit schema creation: {e}")))?;
        return Ok(());
    }
    run_migrations(conn, MIGRATIONS)
}

fn table_exists(conn: &Connection, name: &str) -> Result<bool, AppError> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [name],
        |row| row.get(0),
    )
    .map_err(|e| AppError::internal(format!("failed to inspect schema tables: {e}")))
}

/// Returns the migration version recorded in SQLite's `user_version` pragma.
pub fn schema_version(conn: &Connection) -> Result<u32, AppError> {
    conn.query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(|e| AppError::internal(format!("failed to read schema version: {e}")))
}

/// Reports whether an existing database must be upgraded before use.
pub fn needs_migration(conn: &Connection) -> Result<bool, AppError> {
    Ok(schema_version(conn)? < CURRENT_SCHEMA_VERSION)
}

fn run_migrations(conn: &Connection, migrations: &[Migration]) -> Result<(), AppError> {
    migrate_from(migrations, schema_version(conn)?, |migration| {
        let tx = conn
            .unchecked_transaction()
            .map_err(|e| AppError::internal(format!("failed to start schema migration: {e}")))?;
        apply_migration(&tx, migration)?;
        tx.commit().map_err(|e| {
            AppError::internal(format!(
                "failed to commit schema migration {}: {e}",
                migration.version
            ))
        })
    })
}

fn migrate_from(
    migrations: &[Migration],
    mut current: u32,
    apply: impl Fn(&Migration) -> Result<(), AppError>,
) -> Result<(), AppError> {
    if current > CURRENT_SCHEMA_VERSION {
        return Err(AppError::validation(format!(
            "database schema version {current} is newer than supported version {CURRENT_SCHEMA_VERSION}"
        )));
    }

    for migration in migrations {
        if migration.version <= current {
            continue;
        }
        if migration.version != current + 1 {
            return Err(AppError::internal(format!(
                "schema migration sequence jumps from {current} to {}",
                migration.version
            )));
        }

        apply(migration)?;
        current = migration.version;
    }

    Ok(())
}

fn apply_migration(tx: &rusqlite::Transaction<'_>, migration: &Migration) -> Result<(), AppError> {
    tx.execute_batch(migration.sql).map_err(|e| {
        AppError::internal(format!(
            "failed to apply schema migration {}: {e}",
            migration.version
        ))
    })?;
    if let Some(after) = migration.after {
        after(tx)?;
    }
    tx.pragma_update(None, "user_version", migration.version)
        .map_err(|e| {
            AppError::internal(format!(
                "failed to record schema migration {}: {e}",
                migration.version
            ))
        })
}

/// The complete schema: every base table plus its supporting indexes.
///
/// Tables and column definitions are transcribed from the design document's
/// Storage_Engine schema section. The multi-user tables and
/// `owner_user_id`/`visibility` columns from the reference are intentionally
/// omitted (out of scope). `prompts.folder_id` uses `ON DELETE SET NULL` so
/// deleting a folder clears the association (Requirement 4.3); version tables use
/// `ON DELETE CASCADE` so deleting the parent removes history (Requirements 4.4,
/// 4.5). The FTS virtual table/triggers live in the Search_Engine module.
const SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS prompt_type_definitions (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  normalized_name TEXT NOT NULL UNIQUE,
  base_kind TEXT NOT NULL CHECK(base_kind IN ('text','image','video')),
  created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS folders (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  icon TEXT,
  parent_id TEXT REFERENCES folders(id) ON DELETE CASCADE,
  sort_order INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL,
  updated_at INTEGER
);

CREATE TABLE IF NOT EXISTS prompts (
  id TEXT PRIMARY KEY,
  title TEXT NOT NULL,
  description TEXT,
  prompt_type TEXT NOT NULL DEFAULT 'text' CHECK(prompt_type IN ('text','image','video')),
  type_definition_id TEXT REFERENCES prompt_type_definitions(id),
  system_prompt TEXT,
  user_prompt TEXT NOT NULL,
  messages TEXT NOT NULL DEFAULT '[]',
  variables TEXT NOT NULL DEFAULT '[]',
  tags TEXT NOT NULL DEFAULT '[]',
  folder_id TEXT REFERENCES folders(id) ON DELETE SET NULL,
  images TEXT NOT NULL DEFAULT '[]',
  videos TEXT NOT NULL DEFAULT '[]',
  is_favorite INTEGER NOT NULL DEFAULT 0,
  is_pinned INTEGER NOT NULL DEFAULT 0,
  is_private INTEGER NOT NULL DEFAULT 0,
  current_version INTEGER NOT NULL DEFAULT 0,
  usage_count INTEGER NOT NULL DEFAULT 0,
  source TEXT,
  notes TEXT,
  last_ai_response TEXT,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  deleted_at INTEGER,
  agents TEXT NOT NULL DEFAULT '[]',
  models TEXT NOT NULL DEFAULT '[]'
);

CREATE TABLE IF NOT EXISTS prompt_references (
  id TEXT PRIMARY KEY,
  source_prompt_id TEXT NOT NULL REFERENCES prompts(id) ON DELETE CASCADE,
  target_prompt_id TEXT REFERENCES prompts(id) ON DELETE SET NULL,
  token_title TEXT NOT NULL,
  resolution TEXT NOT NULL CHECK(resolution IN ('resolved','missing','ambiguous')),
  created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS prompt_versions (
  id TEXT PRIMARY KEY,
  prompt_id TEXT NOT NULL REFERENCES prompts(id) ON DELETE CASCADE,
  version INTEGER NOT NULL,
  system_prompt TEXT,
  user_prompt TEXT NOT NULL,
  messages TEXT NOT NULL DEFAULT '[]',
  variables TEXT NOT NULL DEFAULT '[]',
  title TEXT NOT NULL DEFAULT '',
  description TEXT,
  prompt_type TEXT NOT NULL DEFAULT 'text' CHECK(prompt_type IN ('text','image','video')),
  type_definition_id TEXT,
  type_definition_name TEXT,
  type_definition_base_kind TEXT CHECK(type_definition_base_kind IN ('text','image','video')),
  tags TEXT NOT NULL DEFAULT '[]',
  folder_id TEXT,
  images TEXT NOT NULL DEFAULT '[]',
  videos TEXT NOT NULL DEFAULT '[]',
  is_favorite INTEGER NOT NULL DEFAULT 0,
  is_pinned INTEGER NOT NULL DEFAULT 0,
  is_private INTEGER NOT NULL DEFAULT 0,
  source TEXT,
  notes TEXT,
  note TEXT,
  ai_response TEXT,
  source_action TEXT NOT NULL DEFAULT 'manual',
  parent_revision_id TEXT,
  created_at INTEGER NOT NULL,
  agents TEXT NOT NULL DEFAULT '[]',
  models TEXT NOT NULL DEFAULT '[]',
  UNIQUE(prompt_id, version)
);

CREATE TABLE IF NOT EXISTS settings (
  key TEXT PRIMARY KEY,
  value TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS rules (
  id TEXT PRIMARY KEY,
  scope TEXT NOT NULL CHECK(scope IN ('global','project')),
  platform_id TEXT NOT NULL,
  platform_name TEXT NOT NULL,
  platform_icon TEXT NOT NULL,
  platform_description TEXT NOT NULL,
  canonical_file_name TEXT NOT NULL,
  description TEXT NOT NULL,
  managed_path TEXT NOT NULL,
  target_path TEXT NOT NULL,
  project_root_path TEXT,
  sync_status TEXT NOT NULL CHECK(sync_status IN ('synced','target-missing','out-of-sync','sync-error')),
  current_version INTEGER NOT NULL DEFAULT 0,
  content_hash TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS rule_versions (
  id TEXT PRIMARY KEY,
  rule_id TEXT NOT NULL REFERENCES rules(id) ON DELETE CASCADE,
  version INTEGER NOT NULL,
  file_path TEXT NOT NULL,
  source TEXT NOT NULL CHECK(source IN ('manual-save','ai-rewrite','create')),
  created_at INTEGER NOT NULL,
  UNIQUE(rule_id, version)
);

CREATE TABLE IF NOT EXISTS execution_profile_revisions (
  id TEXT PRIMARY KEY,
  profile_id TEXT NOT NULL,
  revision INTEGER NOT NULL,
  name TEXT NOT NULL,
  provider TEXT NOT NULL CHECK(provider IN ('mock','openai-compatible')),
  endpoint TEXT,
  model TEXT NOT NULL,
  parameters TEXT NOT NULL DEFAULT '{}',
  credential TEXT,
  created_at INTEGER NOT NULL,
  UNIQUE(profile_id, revision)
);

CREATE TABLE IF NOT EXISTS prompt_runs (
  id TEXT PRIMARY KEY,
  prompt_revision_id TEXT NOT NULL REFERENCES prompt_versions(id) ON DELETE CASCADE,
  profile_revision_id TEXT NOT NULL,
  test_case_id TEXT,
  inputs TEXT NOT NULL DEFAULT '{}',
  rendered_messages TEXT NOT NULL DEFAULT '[]',
  output TEXT,
  status TEXT NOT NULL CHECK(status IN ('running','success','error','cancelled')),
  error TEXT,
  started_at INTEGER NOT NULL,
  completed_at INTEGER,
  duration_ms INTEGER,
  usage TEXT,
  cache_key TEXT
);

CREATE TABLE IF NOT EXISTS test_sets (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS test_cases (
  id TEXT PRIMARY KEY,
  test_set_id TEXT NOT NULL REFERENCES test_sets(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  inputs TEXT NOT NULL DEFAULT '{}',
  expected_output TEXT,
  annotations TEXT NOT NULL DEFAULT '{}',
  sort_order INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS evaluator_configs (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  kind TEXT NOT NULL CHECK(kind IN ('manual','exact','contains','regex','numeric')),
  config TEXT NOT NULL DEFAULT '{}',
  created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS evaluation_runs (
  id TEXT PRIMARY KEY,
  test_set_id TEXT NOT NULL REFERENCES test_sets(id) ON DELETE CASCADE,
  prompt_revision_ids TEXT NOT NULL,
  profile_revision_ids TEXT NOT NULL,
  evaluator_ids TEXT NOT NULL,
  status TEXT NOT NULL CHECK(status IN ('running','success','error','cancelled')),
  total_cells INTEGER NOT NULL,
  completed_cells INTEGER NOT NULL DEFAULT 0,
  failed_cells INTEGER NOT NULL DEFAULT 0,
  started_at INTEGER NOT NULL,
  completed_at INTEGER,
  runtime_version TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS evaluation_cells (
  id TEXT PRIMARY KEY,
  evaluation_run_id TEXT NOT NULL REFERENCES evaluation_runs(id) ON DELETE CASCADE,
  prompt_revision_id TEXT NOT NULL,
  profile_revision_id TEXT NOT NULL,
  test_case_id TEXT NOT NULL,
  prompt_run_id TEXT,
  status TEXT NOT NULL CHECK(status IN ('pending','running','success','error','cancelled','skipped')),
  cache_hit INTEGER NOT NULL DEFAULT 0,
  results TEXT NOT NULL DEFAULT '[]',
  error TEXT,
  cache_key TEXT NOT NULL,
  sort_order INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS prompt_labels (
  prompt_id TEXT NOT NULL REFERENCES prompts(id) ON DELETE CASCADE,
  label TEXT NOT NULL,
  prompt_revision_id TEXT NOT NULL,
  updated_at INTEGER NOT NULL,
  PRIMARY KEY(prompt_id, label)
);

CREATE TABLE IF NOT EXISTS prompt_label_history (
  id TEXT PRIMARY KEY,
  prompt_id TEXT NOT NULL,
  label TEXT NOT NULL,
  from_revision_id TEXT,
  to_revision_id TEXT NOT NULL,
  action TEXT NOT NULL CHECK(action IN ('move','rollback')),
  created_at INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS prompt_usage_events (
  id TEXT PRIMARY KEY,
  prompt_id TEXT NOT NULL REFERENCES prompts(id) ON DELETE CASCADE,
  used_at INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_prompts_folder   ON prompts(folder_id);
CREATE INDEX IF NOT EXISTS idx_prompts_updated  ON prompts(updated_at);
CREATE INDEX IF NOT EXISTS idx_prompts_favorite ON prompts(is_favorite);
CREATE INDEX IF NOT EXISTS idx_prompts_pinned   ON prompts(is_pinned);
CREATE INDEX IF NOT EXISTS idx_prompts_created  ON prompts(created_at);
CREATE INDEX IF NOT EXISTS idx_prompts_usage    ON prompts(usage_count);
CREATE INDEX IF NOT EXISTS idx_prompts_deleted_at ON prompts(deleted_at);
CREATE INDEX IF NOT EXISTS idx_versions_prompt  ON prompt_versions(prompt_id);
CREATE INDEX IF NOT EXISTS idx_versions_parent  ON prompt_versions(parent_revision_id);
CREATE INDEX IF NOT EXISTS idx_prompts_type_definition ON prompts(type_definition_id);
CREATE INDEX IF NOT EXISTS idx_versions_type_definition ON prompt_versions(type_definition_id);
CREATE INDEX IF NOT EXISTS idx_folders_parent   ON folders(parent_id);
CREATE INDEX IF NOT EXISTS idx_folders_sort     ON folders(sort_order);
CREATE INDEX IF NOT EXISTS idx_rules_scope      ON rules(scope);
CREATE INDEX IF NOT EXISTS idx_rules_platform   ON rules(platform_id);
CREATE INDEX IF NOT EXISTS idx_rule_versions_rule ON rule_versions(rule_id);
CREATE INDEX IF NOT EXISTS idx_profile_revisions_profile ON execution_profile_revisions(profile_id, revision);
CREATE INDEX IF NOT EXISTS idx_prompt_runs_started ON prompt_runs(started_at DESC);
CREATE INDEX IF NOT EXISTS idx_prompt_runs_revision ON prompt_runs(prompt_revision_id, profile_revision_id);
CREATE INDEX IF NOT EXISTS idx_test_cases_set ON test_cases(test_set_id, sort_order);
CREATE INDEX IF NOT EXISTS idx_evaluation_runs_started ON evaluation_runs(started_at DESC);
CREATE INDEX IF NOT EXISTS idx_evaluation_cells_run ON evaluation_cells(evaluation_run_id, sort_order);
CREATE INDEX IF NOT EXISTS idx_evaluation_cells_cache ON evaluation_cells(cache_key, status);
CREATE INDEX IF NOT EXISTS idx_label_history_prompt ON prompt_label_history(prompt_id, label, created_at DESC);
CREATE INDEX IF NOT EXISTS idx_prompt_refs_source ON prompt_references(source_prompt_id);
CREATE INDEX IF NOT EXISTS idx_prompt_refs_target ON prompt_references(target_prompt_id);
CREATE INDEX IF NOT EXISTS idx_usage_events_used_at ON prompt_usage_events(used_at);
CREATE INDEX IF NOT EXISTS idx_usage_events_prompt ON prompt_usage_events(prompt_id, used_at);

"#;

#[cfg(test)]
mod tests {
    use super::*;

    /// Expected base tables created by [`init_schema`].
    const EXPECTED_TABLES: &[&str] = &[
        "prompt_type_definitions",
        "folders",
        "prompts",
        "prompt_versions",
        "settings",
        "rules",
        "rule_versions",
        "execution_profile_revisions",
        "prompt_runs",
        "test_sets",
        "test_cases",
        "evaluator_configs",
        "evaluation_runs",
        "evaluation_cells",
        "prompt_labels",
        "prompt_label_history",
        "prompt_references",
        "prompt_usage_events",
    ];

    /// Expected indexes created by [`init_schema`].
    const EXPECTED_INDEXES: &[&str] = &[
        "idx_prompts_folder",
        "idx_prompts_updated",
        "idx_prompts_favorite",
        "idx_prompts_pinned",
        "idx_prompts_created",
        "idx_prompts_usage",
        "idx_prompts_deleted_at",
        "idx_versions_prompt",
        "idx_versions_parent",
        "idx_prompts_type_definition",
        "idx_versions_type_definition",
        "idx_folders_parent",
        "idx_folders_sort",
        "idx_rules_scope",
        "idx_rules_platform",
        "idx_rule_versions_rule",
        "idx_profile_revisions_profile",
        "idx_prompt_runs_started",
        "idx_prompt_runs_revision",
        "idx_test_cases_set",
        "idx_evaluation_runs_started",
        "idx_evaluation_cells_run",
        "idx_evaluation_cells_cache",
        "idx_label_history_prompt",
        "idx_prompt_refs_source",
        "idx_prompt_refs_target",
        "idx_usage_events_used_at",
        "idx_usage_events_prompt",
    ];

    fn fk_on_delete(conn: &Connection, table: &str, from: &str) -> String {
        let mut stmt = conn
            .prepare(&format!("PRAGMA foreign_key_list({table})"))
            .unwrap();
        let mapped = stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(3)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(6)?,
                ))
            })
            .unwrap();
        for row in mapped {
            let (column, parent, on_delete) = row.unwrap();
            if column == from {
                return format!("{parent}:{on_delete}");
            }
        }
        String::new()
    }

    /// Collects names from `sqlite_master` for the given object type.
    fn names_of_type(conn: &Connection, object_type: &str) -> Vec<String> {
        let mut stmt = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = ?1")
            .unwrap();
        let rows = stmt
            .query_map([object_type], |row| row.get::<_, String>(0))
            .unwrap();
        rows.map(Result::unwrap).collect()
    }

    #[test]
    fn init_schema_creates_all_expected_tables() {
        let pool = create_memory_pool().unwrap();
        let conn = pool.get().unwrap();
        init_schema(&conn).unwrap();

        let tables = names_of_type(&conn, "table");
        for expected in EXPECTED_TABLES {
            assert!(
                tables.iter().any(|t| t == expected),
                "expected table `{expected}` to exist; found: {tables:?}"
            );
        }
    }

    #[test]
    fn init_schema_creates_all_expected_indexes() {
        let pool = create_memory_pool().unwrap();
        let conn = pool.get().unwrap();
        init_schema(&conn).unwrap();

        let indexes = names_of_type(&conn, "index");
        for expected in EXPECTED_INDEXES {
            assert!(
                indexes.iter().any(|i| i == expected),
                "expected index `{expected}` to exist; found: {indexes:?}"
            );
        }
    }

    #[test]
    fn fresh_schema_does_not_create_retired_skill_tables_or_indexes() {
        let pool = create_memory_pool().unwrap();
        let conn = pool.get().unwrap();
        init_schema(&conn).unwrap();

        let tables = names_of_type(&conn, "table");
        assert!(!tables.iter().any(|name| name == "skills"));
        assert!(!tables.iter().any(|name| name == "skill_versions"));

        let indexes = names_of_type(&conn, "index");
        assert!(!indexes.iter().any(|name| name == "idx_skills_updated"));
        assert!(!indexes
            .iter()
            .any(|name| name == "idx_skill_versions_skill"));
    }

    #[test]
    fn init_schema_preserves_legacy_skill_rows() {
        let pool = create_memory_pool().unwrap();
        let conn = pool.get().unwrap();
        conn.execute_batch(
            r#"
            CREATE TABLE skills (id TEXT PRIMARY KEY, name TEXT NOT NULL);
            CREATE TABLE skill_versions (
              id TEXT PRIMARY KEY,
              skill_id TEXT NOT NULL REFERENCES skills(id) ON DELETE CASCADE,
              content TEXT
            );
            INSERT INTO skills (id, name) VALUES ('legacy-skill', 'Legacy');
            INSERT INTO skill_versions (id, skill_id, content)
              VALUES ('legacy-version', 'legacy-skill', '# Legacy');
            "#,
        )
        .unwrap();

        let skill_before: (String, String) = conn
            .query_row(
                "SELECT id, name FROM skills WHERE id = 'legacy-skill'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        let version_before: (String, String, String) = conn
            .query_row(
                r#"
                SELECT id, skill_id, content
                FROM skill_versions
                WHERE id = 'legacy-version'
                "#,
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();

        init_schema(&conn).unwrap();
        crate::services::prompt::create(
            &conn,
            crate::services::prompt::PromptCreate {
                title: "New prompt".into(),
                user_prompt: "Prompt content".into(),
                ..Default::default()
            },
        )
        .unwrap();

        let skill_after: (String, String) = conn
            .query_row(
                "SELECT id, name FROM skills WHERE id = 'legacy-skill'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();

        let version_after: (String, String, String) = conn
            .query_row(
                r#"
                SELECT id, skill_id, content
                FROM skill_versions
                WHERE id = 'legacy-version'
                "#,
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();

        assert_eq!(skill_after, skill_before);
        assert_eq!(version_after, version_before);
    }

    #[test]
    fn pragmas_enable_foreign_keys_wal_and_busy_timeout() {
        let pool = create_memory_pool().unwrap();
        let conn = pool.get().unwrap();

        let foreign_keys: i64 = conn
            .query_row("PRAGMA foreign_keys", [], |row| row.get(0))
            .unwrap();
        assert_eq!(foreign_keys, 1, "foreign_keys PRAGMA should be ON");

        let busy_timeout: i64 = conn
            .query_row("PRAGMA busy_timeout", [], |row| row.get(0))
            .unwrap();
        assert_eq!(busy_timeout, BUSY_TIMEOUT_MS as i64);

        // synchronous=NORMAL maps to integer 1.
        let synchronous: i64 = conn
            .query_row("PRAGMA synchronous", [], |row| row.get(0))
            .unwrap();
        assert_eq!(synchronous, 1, "synchronous PRAGMA should be NORMAL (1)");
    }

    #[test]
    fn init_schema_is_idempotent() {
        let pool = create_memory_pool().unwrap();
        let conn = pool.get().unwrap();
        init_schema(&conn).unwrap();
        // Running again must not error (every statement is IF NOT EXISTS).
        init_schema(&conn).unwrap();

        let tables = names_of_type(&conn, "table");
        assert!(tables.iter().any(|t| t == "prompts"));
        assert_eq!(schema_version(&conn).unwrap(), CURRENT_SCHEMA_VERSION);
    }

    #[test]
    fn migration_failure_rolls_back_step_and_preserves_existing_data() {
        let pool = create_memory_pool().unwrap();
        let conn = pool.get().unwrap();
        init_schema(&conn).unwrap();
        conn.execute(
            "INSERT INTO settings (key, value) VALUES ('kept', 'value')",
            [],
        )
        .unwrap();

        let failing = Migration {
            version: CURRENT_SCHEMA_VERSION + 1,
            sql: "CREATE TABLE should_roll_back (id TEXT); THIS IS INVALID SQL;",
            after: None,
        };
        let err = run_migrations(&conn, &[failing]).unwrap_err();
        assert!(err.message.contains("failed to apply schema migration"));
        assert_eq!(schema_version(&conn).unwrap(), CURRENT_SCHEMA_VERSION);
        assert_eq!(
            conn.query_row("SELECT value FROM settings WHERE key = 'kept'", [], |row| {
                row.get::<_, String>(0)
            })
            .unwrap(),
            "value"
        );
        assert_eq!(
            conn.query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'should_roll_back'",
                [],
                |row| row.get::<_, i64>(0),
            )
            .unwrap(),
            0
        );
    }

    #[test]
    fn foreign_key_cascade_deletes_prompt_versions() {
        let pool = create_memory_pool().unwrap();
        let conn = pool.get().unwrap();
        init_schema(&conn).unwrap();

        conn.execute(
            "INSERT INTO prompts (id, title, user_prompt, created_at, updated_at) \
             VALUES ('p1', 'T', 'U', 0, 0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO prompt_versions (id, prompt_id, version, user_prompt, created_at) \
             VALUES ('v1', 'p1', 1, 'U', 0)",
            [],
        )
        .unwrap();

        conn.execute("DELETE FROM prompts WHERE id = 'p1'", [])
            .unwrap();

        let remaining: i64 = conn
            .query_row("SELECT COUNT(*) FROM prompt_versions", [], |row| row.get(0))
            .unwrap();
        assert_eq!(remaining, 0, "deleting a prompt should cascade to versions");
    }

    #[test]
    fn deleting_folder_sets_prompt_folder_id_null() {
        let pool = create_memory_pool().unwrap();
        let conn = pool.get().unwrap();
        init_schema(&conn).unwrap();

        conn.execute(
            "INSERT INTO folders (id, name, created_at) VALUES ('f1', 'F', 0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO prompts (id, title, user_prompt, folder_id, created_at, updated_at) \
             VALUES ('p1', 'T', 'U', 'f1', 0, 0)",
            [],
        )
        .unwrap();

        conn.execute("DELETE FROM folders WHERE id = 'f1'", [])
            .unwrap();

        let folder_id: Option<String> = conn
            .query_row("SELECT folder_id FROM prompts WHERE id = 'p1'", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert!(
            folder_id.is_none(),
            "deleting a folder should clear the prompt's folder association"
        );
    }

    #[test]
    fn live_launch_reconnect_rejects_withdrawal_replacement_and_schema_drift() {
        let root = tempfile::tempdir().unwrap();
        let db = root.path().join("prompthub.db");
        let conn = Connection::open(&db).unwrap();
        init_schema(&conn).unwrap();
        drop(conn);
        let selected = crate::services::data_path::validate_existing_database(root.path()).unwrap();
        let manager = existing_manager(&db, selected);
        let writer = manager.connect().unwrap();
        writer
            .execute_batch("CREATE TABLE writable (id INTEGER);")
            .unwrap();
        drop(writer);
        let original = root.path().join("original.db");
        std::fs::rename(&db, &original).unwrap();
        assert!(manager.connect().is_err());
        assert!(!db.exists());
        std::fs::copy(&original, &db).unwrap();
        assert!(manager.connect().is_err(), "accepted a same-version copy");
        std::fs::remove_file(&db).unwrap();
        std::fs::rename(&original, &db).unwrap();
        let writer = manager.connect().unwrap();
        writer.execute_batch("PRAGMA user_version = 7").unwrap();
        drop(writer);
        assert!(manager.connect().is_err(), "accepted an older schema");
        let foreign = Connection::open(&db).unwrap();
        foreign
            .execute_batch(&format!(
                "DROP TABLE prompt_versions; PRAGMA user_version = {CURRENT_SCHEMA_VERSION};"
            ))
            .unwrap();
        drop(foreign);
        assert!(manager.connect().is_err(), "accepted a foreign schema");
    }

    #[test]
    fn create_pool_on_temp_file_initializes_schema() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("prompthub.db");
        let pool = create_pool(&db_path).unwrap();
        let conn = pool.get().unwrap();
        init_schema(&conn).unwrap();
        let tables = names_of_type(&conn, "table");
        for expected in EXPECTED_TABLES {
            assert!(
                tables.iter().any(|t| t == expected),
                "expected table `{expected}` in file-backed db"
            );
        }
        assert!(db_path.exists(), "database file should have been created");
    }

    #[test]
    fn schema_v5_upgrade_is_additive_and_idempotent() {
        let pool = create_memory_pool().unwrap();
        let conn = pool.get().unwrap();
        conn.execute_batch(
            r#"
            CREATE TABLE prompts (
              id TEXT PRIMARY KEY,
              title TEXT NOT NULL,
              description TEXT,
              prompt_type TEXT NOT NULL,
              system_prompt TEXT,
              user_prompt TEXT NOT NULL,
              tags TEXT NOT NULL DEFAULT '[]',
              is_private INTEGER NOT NULL DEFAULT 0,
              created_at INTEGER NOT NULL,
              updated_at INTEGER NOT NULL
            );
            CREATE TABLE prompt_versions (
              id TEXT PRIMARY KEY,
              prompt_id TEXT NOT NULL,
              version INTEGER NOT NULL,
              prompt_type TEXT NOT NULL,
              user_prompt TEXT NOT NULL,
              created_at INTEGER NOT NULL
            );
            INSERT INTO prompts (id,title,prompt_type,user_prompt,created_at,updated_at) VALUES ('p1','Legacy','text','exact bytes',1,2);
            INSERT INTO prompt_versions VALUES ('v1','p1',1,'text','exact bytes',1);
            PRAGMA user_version = 4;
            "#,
        )
        .unwrap();

        run_migrations(&conn, MIGRATIONS).unwrap();
        run_migrations(&conn, MIGRATIONS).unwrap();

        assert_eq!(schema_version(&conn).unwrap(), CURRENT_SCHEMA_VERSION);
        let tables = names_of_type(&conn, "table");
        assert!(tables.iter().any(|name| name == "prompt_references"));
        let prompt: (String, String, Option<String>) = conn
            .query_row(
                "SELECT title,user_prompt,type_definition_id FROM prompts WHERE id='p1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(prompt, ("Legacy".into(), "exact bytes".into(), None));
        let revision: (String, Option<String>, Option<String>) = conn
            .query_row(
                "SELECT user_prompt,type_definition_name,type_definition_base_kind FROM prompt_versions WHERE id='v1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(revision, ("exact bytes".into(), None, None));
        assert!(names_of_type(&conn, "table")
            .iter()
            .any(|name| name == "prompt_type_definitions"));
    }

    #[test]
    fn schema_v7_upgrade_cleans_orphans_and_adds_foreign_keys() {
        let pool = create_memory_pool().unwrap();
        let conn = pool.get().unwrap();
        conn.execute_batch(
            r#"
            CREATE TABLE prompts (
              id TEXT PRIMARY KEY,
              title TEXT NOT NULL,
              description TEXT,
              system_prompt TEXT,
              user_prompt TEXT NOT NULL,
              tags TEXT NOT NULL DEFAULT '[]',
              is_private INTEGER NOT NULL DEFAULT 0,
              created_at INTEGER NOT NULL,
              updated_at INTEGER NOT NULL
            );
            CREATE TABLE prompt_versions (
              id TEXT PRIMARY KEY,
              prompt_id TEXT NOT NULL,
              version INTEGER NOT NULL,
              user_prompt TEXT NOT NULL,
              created_at INTEGER NOT NULL
            );
            CREATE TABLE test_sets (
              id TEXT PRIMARY KEY,
              name TEXT NOT NULL,
              created_at INTEGER NOT NULL,
              updated_at INTEGER NOT NULL
            );
            CREATE TABLE prompt_runs (
              id TEXT PRIMARY KEY,
              prompt_revision_id TEXT NOT NULL,
              profile_revision_id TEXT NOT NULL,
              test_case_id TEXT,
              inputs TEXT NOT NULL DEFAULT '{}',
              rendered_messages TEXT NOT NULL DEFAULT '[]',
              output TEXT,
              status TEXT NOT NULL CHECK(status IN ('running','success','error','cancelled')),
              error TEXT,
              started_at INTEGER NOT NULL,
              completed_at INTEGER,
              duration_ms INTEGER,
              usage TEXT,
              cache_key TEXT
            );
            CREATE TABLE evaluation_runs (
              id TEXT PRIMARY KEY,
              test_set_id TEXT NOT NULL,
              prompt_revision_ids TEXT NOT NULL,
              profile_revision_ids TEXT NOT NULL,
              evaluator_ids TEXT NOT NULL,
              status TEXT NOT NULL CHECK(status IN ('running','success','error','cancelled')),
              total_cells INTEGER NOT NULL,
              completed_cells INTEGER NOT NULL DEFAULT 0,
              failed_cells INTEGER NOT NULL DEFAULT 0,
              started_at INTEGER NOT NULL,
              completed_at INTEGER,
              runtime_version TEXT NOT NULL
            );
            CREATE TABLE evaluation_cells (
              id TEXT PRIMARY KEY,
              evaluation_run_id TEXT NOT NULL,
              prompt_revision_id TEXT NOT NULL,
              profile_revision_id TEXT NOT NULL,
              test_case_id TEXT NOT NULL,
              prompt_run_id TEXT,
              status TEXT NOT NULL CHECK(status IN ('pending','running','success','error','cancelled','skipped')),
              cache_hit INTEGER NOT NULL DEFAULT 0,
              results TEXT NOT NULL DEFAULT '[]',
              error TEXT,
              cache_key TEXT NOT NULL,
              sort_order INTEGER NOT NULL
            );
            CREATE TABLE prompt_labels (
              prompt_id TEXT NOT NULL,
              label TEXT NOT NULL,
              prompt_revision_id TEXT NOT NULL,
              updated_at INTEGER NOT NULL,
              PRIMARY KEY(prompt_id, label)
            );
            INSERT INTO prompts (id,title,user_prompt,created_at,updated_at) VALUES ('p1','Kept','body',1,2);
            INSERT INTO prompt_versions VALUES ('v1','p1',1,'body',1);
            INSERT INTO test_sets VALUES ('ts1','Set',1,1);
            INSERT INTO prompt_labels VALUES ('p1','candidate','v1',1);
            INSERT INTO prompt_labels VALUES ('missing-prompt','candidate','v1',1);
            INSERT INTO prompt_runs VALUES ('run-ok','v1','profile',NULL,'{}','[]',NULL,'success',NULL,1,NULL,NULL,NULL,NULL);
            INSERT INTO prompt_runs VALUES ('run-orphan','missing-rev','profile',NULL,'{}','[]',NULL,'success',NULL,1,NULL,NULL,NULL,NULL);
            INSERT INTO evaluation_runs VALUES ('er-ok','ts1','[]','[]','[]','success',0,0,0,1,NULL,'evaluation-v1');
            INSERT INTO evaluation_runs VALUES ('er-orphan','missing-set','[]','[]','[]','success',0,0,0,1,NULL,'evaluation-v1');
            INSERT INTO evaluation_cells VALUES ('cell-ok','er-ok','v1','profile','case',NULL,'success',0,'[]',NULL,'k',0);
            INSERT INTO evaluation_cells VALUES ('cell-orphan','er-orphan','v1','profile','case',NULL,'success',0,'[]',NULL,'k',0);
            INSERT INTO evaluation_cells VALUES ('cell-missing-run','missing-run','v1','profile','case',NULL,'success',0,'[]',NULL,'k',0);
            PRAGMA user_version = 6;
            "#,
        )
        .unwrap();

        run_migrations(&conn, MIGRATIONS).unwrap();
        run_migrations(&conn, MIGRATIONS).unwrap();

        assert_eq!(schema_version(&conn).unwrap(), CURRENT_SCHEMA_VERSION);
        let labels: i64 = conn
            .query_row("SELECT COUNT(*) FROM prompt_labels", [], |row| row.get(0))
            .unwrap();
        assert_eq!(labels, 1);
        let runs: i64 = conn
            .query_row("SELECT COUNT(*) FROM prompt_runs", [], |row| row.get(0))
            .unwrap();
        assert_eq!(runs, 1);
        let eval_runs: i64 = conn
            .query_row("SELECT COUNT(*) FROM evaluation_runs", [], |row| row.get(0))
            .unwrap();
        assert_eq!(eval_runs, 1);
        let cells: i64 = conn
            .query_row("SELECT COUNT(*) FROM evaluation_cells", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(cells, 1);
        assert_eq!(
            fk_on_delete(&conn, "prompt_labels", "prompt_id"),
            "prompts:CASCADE"
        );
        assert_eq!(
            fk_on_delete(&conn, "prompt_runs", "prompt_revision_id"),
            "prompt_versions:CASCADE"
        );
        assert_eq!(
            fk_on_delete(&conn, "evaluation_runs", "test_set_id"),
            "test_sets:CASCADE"
        );
        assert_eq!(
            fk_on_delete(&conn, "evaluation_cells", "evaluation_run_id"),
            "evaluation_runs:CASCADE"
        );

        conn.execute("DELETE FROM prompts WHERE id = 'p1'", [])
            .unwrap();
        let labels_after: i64 = conn
            .query_row("SELECT COUNT(*) FROM prompt_labels", [], |row| row.get(0))
            .unwrap();
        assert_eq!(labels_after, 0);
        conn.execute("DELETE FROM prompt_versions WHERE id = 'v1'", [])
            .unwrap();
        let runs_after: i64 = conn
            .query_row("SELECT COUNT(*) FROM prompt_runs", [], |row| row.get(0))
            .unwrap();
        assert_eq!(runs_after, 0);
        conn.execute("DELETE FROM test_sets WHERE id = 'ts1'", [])
            .unwrap();
        let eval_after: i64 = conn
            .query_row("SELECT COUNT(*) FROM evaluation_runs", [], |row| row.get(0))
            .unwrap();
        let cells_after: i64 = conn
            .query_row("SELECT COUNT(*) FROM evaluation_cells", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(eval_after, 0);
        assert_eq!(cells_after, 0);
    }

    #[test]
    fn schema_v8_upgrade_adds_prompt_usage_events_and_preserves_data() {
        let pool = create_memory_pool().unwrap();
        let conn = pool.get().unwrap();
        conn.execute_batch(
            r#"
            CREATE TABLE prompts (
              id TEXT PRIMARY KEY,
              title TEXT NOT NULL,
              description TEXT,
              system_prompt TEXT,
              user_prompt TEXT NOT NULL,
              tags TEXT NOT NULL DEFAULT '[]',
              is_private INTEGER NOT NULL DEFAULT 0,
              usage_count INTEGER NOT NULL DEFAULT 0,
              created_at INTEGER NOT NULL,
              updated_at INTEGER NOT NULL
            );
            CREATE TABLE prompt_versions (
              id TEXT PRIMARY KEY,
              prompt_id TEXT NOT NULL,
              version INTEGER NOT NULL,
              user_prompt TEXT NOT NULL,
              created_at INTEGER NOT NULL
            );
            INSERT INTO prompts (id,title,user_prompt,usage_count,created_at,updated_at) VALUES ('p1','Kept','body',7,1,2);
            PRAGMA user_version = 7;
            "#,
        )
        .unwrap();

        run_migrations(&conn, MIGRATIONS).unwrap();
        // A second run is a no-op once the database is current.
        run_migrations(&conn, MIGRATIONS).unwrap();

        assert_eq!(schema_version(&conn).unwrap(), CURRENT_SCHEMA_VERSION);
        let tables = names_of_type(&conn, "table");
        assert!(tables.iter().any(|name| name == "prompt_usage_events"));
        let indexes = names_of_type(&conn, "index");
        assert!(indexes
            .iter()
            .any(|name| name == "idx_usage_events_used_at"));
        assert!(indexes.iter().any(|name| name == "idx_usage_events_prompt"));
        assert_eq!(
            fk_on_delete(&conn, "prompt_usage_events", "prompt_id"),
            "prompts:CASCADE"
        );

        // Pre-existing data is preserved untouched by the upgrade.
        let prompt: (String, i64) = conn
            .query_row(
                "SELECT title, usage_count FROM prompts WHERE id = 'p1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(prompt, ("Kept".to_string(), 7));

        // Usage events cascade with their prompt.
        conn.execute(
            "INSERT INTO prompt_usage_events (id, prompt_id, used_at) VALUES ('e1', 'p1', 1)",
            [],
        )
        .unwrap();
        conn.execute("DELETE FROM prompts WHERE id = 'p1'", [])
            .unwrap();
        let remaining: i64 = conn
            .query_row("SELECT COUNT(*) FROM prompt_usage_events", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(
            remaining, 0,
            "deleting a prompt should cascade to its usage events"
        );
    }

    #[test]
    fn delete_prompt_cascades_prompt_labels() {
        let pool = create_memory_pool().unwrap();
        let conn = pool.get().unwrap();
        init_schema(&conn).unwrap();
        conn.execute(
            "INSERT INTO prompts (id, title, user_prompt, created_at, updated_at) \
             VALUES ('p1', 'T', 'U', 0, 0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO prompt_versions (id, prompt_id, version, user_prompt, created_at) \
             VALUES ('v1', 'p1', 1, 'U', 0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO prompt_labels (prompt_id, label, prompt_revision_id, updated_at) \
             VALUES ('p1', 'candidate', 'v1', 0)",
            [],
        )
        .unwrap();

        conn.execute("DELETE FROM prompts WHERE id = 'p1'", [])
            .unwrap();
        let remaining: i64 = conn
            .query_row("SELECT COUNT(*) FROM prompt_labels", [], |row| row.get(0))
            .unwrap();
        assert_eq!(remaining, 0);
    }

    #[test]
    fn delete_test_set_cascades_evaluation_runs() {
        // Policy: evaluation_runs.test_set_id ON DELETE CASCADE. Deleting a test
        // set removes its evaluation_runs; evaluation_cells follow via the
        // existing evaluation_run_id CASCADE.
        let pool = create_memory_pool().unwrap();
        let conn = pool.get().unwrap();
        init_schema(&conn).unwrap();
        conn.execute(
            "INSERT INTO test_sets (id, name, created_at, updated_at) VALUES ('ts1', 'Set', 0, 0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO evaluation_runs (id, test_set_id, prompt_revision_ids, profile_revision_ids, evaluator_ids, status, total_cells, started_at, runtime_version) \
             VALUES ('er1', 'ts1', '[]', '[]', '[]', 'success', 0, 0, 'evaluation-v1')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO evaluation_cells (id, evaluation_run_id, prompt_revision_id, profile_revision_id, test_case_id, status, cache_key, sort_order) \
             VALUES ('c1', 'er1', 'rev', 'profile', 'case', 'success', 'k', 0)",
            [],
        )
        .unwrap();

        conn.execute("DELETE FROM test_sets WHERE id = 'ts1'", [])
            .unwrap();
        let runs: i64 = conn
            .query_row("SELECT COUNT(*) FROM evaluation_runs", [], |row| row.get(0))
            .unwrap();
        let cells: i64 = conn
            .query_row("SELECT COUNT(*) FROM evaluation_cells", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(runs, 0);
        assert_eq!(cells, 0);
    }

    #[test]
    fn delete_prompt_cascades_prompt_runs_through_versions() {
        // Policy: prompt_runs.prompt_revision_id ON DELETE CASCADE. Deleting a
        // prompt removes prompt_versions (existing prompt_id CASCADE), which
        // then removes prompt_runs.
        let pool = create_memory_pool().unwrap();
        let conn = pool.get().unwrap();
        init_schema(&conn).unwrap();
        conn.execute(
            "INSERT INTO prompts (id, title, user_prompt, created_at, updated_at) \
             VALUES ('p1', 'T', 'U', 0, 0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO prompt_versions (id, prompt_id, version, user_prompt, created_at) \
             VALUES ('v1', 'p1', 1, 'U', 0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO prompt_runs (id, prompt_revision_id, profile_revision_id, status, started_at) \
             VALUES ('r1', 'v1', 'profile', 'success', 0)",
            [],
        )
        .unwrap();

        conn.execute("DELETE FROM prompts WHERE id = 'p1'", [])
            .unwrap();
        let remaining: i64 = conn
            .query_row("SELECT COUNT(*) FROM prompt_runs", [], |row| row.get(0))
            .unwrap();
        assert_eq!(remaining, 0);
    }

    #[test]
    fn schema_v9_upgrade_adds_deleted_at_and_index_and_preserves_data() {
        let pool = create_memory_pool().unwrap();
        let conn = pool.get().unwrap();
        conn.execute_batch(
            r#"
            CREATE TABLE prompts (
              id TEXT PRIMARY KEY,
              title TEXT NOT NULL,
              description TEXT,
              system_prompt TEXT,
              user_prompt TEXT NOT NULL,
              tags TEXT NOT NULL DEFAULT '[]',
              is_private INTEGER NOT NULL DEFAULT 0,
              usage_count INTEGER NOT NULL DEFAULT 0,
              created_at INTEGER NOT NULL,
              updated_at INTEGER NOT NULL
            );
            CREATE TABLE prompt_versions (
              id TEXT PRIMARY KEY,
              prompt_id TEXT NOT NULL,
              version INTEGER NOT NULL,
              user_prompt TEXT NOT NULL,
              created_at INTEGER NOT NULL
            );
            INSERT INTO prompts (id,title,user_prompt,usage_count,created_at,updated_at) VALUES ('p1','Kept','body',7,1,2);
            PRAGMA user_version = 8;
            "#,
        )
        .unwrap();

        run_migrations(&conn, MIGRATIONS).unwrap();
        run_migrations(&conn, MIGRATIONS).unwrap();

        assert_eq!(schema_version(&conn).unwrap(), CURRENT_SCHEMA_VERSION);
        let indexes = names_of_type(&conn, "index");
        assert!(indexes.iter().any(|name| name == "idx_prompts_deleted_at"));
        let row: (String, i64, Option<i64>) = conn
            .query_row(
                "SELECT title, usage_count, deleted_at FROM prompts WHERE id = 'p1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(row, ("Kept".to_string(), 7, None));
    }

    #[test]
    fn schema_v10_upgrade_recreates_seven_column_fts_even_when_v9_docsize_matched() {
        let pool = create_memory_pool().unwrap();
        let conn = pool.get().unwrap();
        conn.execute_batch(
            r#"
            CREATE TABLE prompts (
              id TEXT PRIMARY KEY,
              title TEXT NOT NULL,
              description TEXT,
              prompt_type TEXT NOT NULL DEFAULT 'text',
              system_prompt TEXT,
              user_prompt TEXT NOT NULL,
              tags TEXT NOT NULL DEFAULT '[]',
              is_private INTEGER NOT NULL DEFAULT 0,
              usage_count INTEGER NOT NULL DEFAULT 0,
              created_at INTEGER NOT NULL,
              updated_at INTEGER NOT NULL,
              deleted_at INTEGER
            );
            CREATE TABLE prompt_versions (
              id TEXT PRIMARY KEY,
              prompt_id TEXT NOT NULL,
              version INTEGER NOT NULL,
              user_prompt TEXT NOT NULL,
              created_at INTEGER NOT NULL
            );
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
            WHEN NEW.title IS NOT OLD.title OR NEW.tags IS NOT OLD.tags OR NEW.is_private IS NOT OLD.is_private OR NEW.deleted_at IS NOT OLD.deleted_at
            BEGIN
              INSERT INTO prompts_fts(prompts_fts, rowid, title, description, system_prompt, user_prompt, tags)
              SELECT 'delete', OLD.rowid, OLD.title, OLD.description, OLD.system_prompt, OLD.user_prompt, OLD.tags
              WHERE OLD.is_private = 0 AND OLD.deleted_at IS NULL;
              INSERT INTO prompts_fts(rowid, title, description, system_prompt, user_prompt, tags)
              SELECT NEW.rowid, NEW.title, NEW.description, NEW.system_prompt, NEW.user_prompt, NEW.tags
              WHERE NEW.is_private = 0 AND NEW.deleted_at IS NULL;
            END;
            INSERT INTO prompts (id, title, description, system_prompt, user_prompt, tags, is_private, created_at, updated_at, deleted_at) VALUES
              ('pub1', 'Legacy Alpha Title', 'keep desc', 'sys', 'body alpha', '["KeepTag","MixedCase"]', 0, 1, 2, NULL),
              ('priv1', 'Secret Beta Title', 'secret', 'sys', 'secret body', '["PrivTag"]', 1, 1, 2, NULL),
              ('trash1', 'Trashed Gamma Title', 'trashed', 'sys', 'trashed body', '["TrashTag"]', 0, 1, 2, 100);
            INSERT INTO prompt_versions (id, prompt_id, version, user_prompt, created_at)
              VALUES ('v1', 'pub1', 1, 'body alpha', 1);
            PRAGMA user_version = 9;
            "#,
        )
        .unwrap();

        // Precondition: populated v9 DB already has a synchronized 5-column FTS index.
        let docsize_before: i64 = conn
            .query_row("SELECT COUNT(*) FROM prompts_fts_docsize", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(docsize_before, 1);

        run_migrations(&conn, MIGRATIONS).unwrap();
        run_migrations(&conn, MIGRATIONS).unwrap();

        assert_eq!(schema_version(&conn).unwrap(), 10);
        let fts_cols: Vec<String> = conn
            .prepare("PRAGMA table_info(prompts_fts)")
            .unwrap()
            .query_map([], |row| row.get::<_, String>(1))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            fts_cols,
            vec![
                "title",
                "description",
                "system_prompt",
                "user_prompt",
                "tags",
                "agents",
                "models",
            ]
        );
        assert!(fts::has_sync_triggers(&conn).unwrap());

        // Existing rows keep titles and tags untouched and default agents/models to '[]'.
        let row: (String, String, String, String) = conn
            .query_row(
                "SELECT title, tags, agents, models FROM prompts WHERE id = 'pub1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .unwrap();
        assert_eq!(
            row,
            (
                "Legacy Alpha Title".to_string(),
                r#"["KeepTag","MixedCase"]"#.to_string(),
                "[]".to_string(),
                "[]".to_string(),
            )
        );
        let ver_row: (String, String) = conn
            .query_row(
                "SELECT agents, models FROM prompt_versions WHERE id = 'v1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(ver_row, ("[]".to_string(), "[]".to_string()));

        // Existing searchable term still matches; private & trashed stay excluded.
        let count_match = |q: &str| -> i64 {
            conn.query_row(
                "SELECT COUNT(*) FROM prompts_fts WHERE prompts_fts MATCH ?1",
                [q],
                |row| row.get(0),
            )
            .unwrap()
        };
        assert_eq!(count_match("Alpha"), 1);
        assert_eq!(count_match("KeepTag"), 1);
        assert_eq!(count_match("Secret"), 0);
        assert_eq!(count_match("Trashed"), 0);

        // Classification-only update adds and removes tokens via upgraded triggers.
        conn.execute(
            "UPDATE prompts SET agents = '[\"Codex\"]', models = '[\"Claude Opus 4.6\"]' WHERE id = 'pub1'",
            [],
        )
        .unwrap();
        assert_eq!(count_match("Codex"), 1);
        assert_eq!(count_match("Opus"), 1);
        conn.execute(
            "UPDATE prompts SET agents = '[]', models = '[]' WHERE id = 'pub1'",
            [],
        )
        .unwrap();
        assert_eq!(count_match("Codex"), 0);
        assert_eq!(count_match("Opus"), 0);

        // Private and trashed classification updates never enter FTS.
        conn.execute(
            "UPDATE prompts SET agents = '[\"PrivateOnlyAgent\"]' WHERE id = 'priv1'",
            [],
        )
        .unwrap();
        conn.execute(
            "UPDATE prompts SET agents = '[\"TrashedOnlyAgent\"]' WHERE id = 'trash1'",
            [],
        )
        .unwrap();
        assert_eq!(count_match("PrivateOnlyAgent"), 0);
        assert_eq!(count_match("TrashedOnlyAgent"), 0);
        let docsize_after: i64 = conn
            .query_row("SELECT COUNT(*) FROM prompts_fts_docsize", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(docsize_after, 1);
    }
}
