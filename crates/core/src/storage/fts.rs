//! Search_Engine: FTS5 full-text index over `prompts`, kept in sync by triggers.
//!
//! This module owns the `prompts_fts` FTS5 virtual table and the three sync
//! triggers (`prompts_ai`, `prompts_ad`, `prompts_au`) that mirror every prompt
//! mutation into the index. It implements the Search_Engine schema described in
//! the design document ("Data Models / Storage_Engine schema") and satisfies
//! Requirements 5.1 (index title, description, system_prompt, user_prompt, tags)
//! and 5.2 (the index updates inside the same transaction as the prompt write,
//! so a search submitted after the write reflects the change).
//!
//! ## Why an external-content table
//!
//! `prompts_fts` is declared with `content='prompts', content_rowid='rowid'`, so
//! the FTS index does not duplicate the indexed text — it reads it back from the
//! base `prompts` table via the implicit integer `rowid`. Although
//! `prompts.id` is a TEXT primary key, every ordinary (non-`WITHOUT ROWID`) table
//! still has an implicit integer `rowid`; the external-content table keys off
//! that `rowid`, not the TEXT primary key, so the TEXT id is irrelevant here. This
//! mirrors the reference implementation (`@prompthub/db`) and the design.
//!
//! ## Transaction semantics (Requirement 5.2)
//!
//! SQLite always executes `AFTER INSERT/UPDATE/DELETE` triggers within the same
//! transaction as the statement that fired them. Because the FTS rows are written
//! by these triggers, the index is updated atomically with the prompt mutation —
//! no separate write and no separate transaction is needed. A `prompt.search`
//! issued after a committed prompt write therefore always sees the change.
//!
//! ## `tags` indexing
//!
//! `prompts.tags` is stored as a JSON array of strings (e.g. `["alpha","beta"]`).
//! The raw JSON text is indexed as-is; the default FTS5 (`unicode61`) tokenizer
//! splits on punctuation, so the bracket/quote/comma characters become token
//! separators and each tag value becomes its own searchable token. Keyword
//! membership search over tags therefore works without parsing the JSON here.
//! Query construction (escaping operators, combining filters) is a later task.
//!
//! ## Initialization contract
//!
//! [`init_fts`] is the standalone entry point and must be called once, on the
//! same connection, immediately after [`crate::storage::init_schema`] has created
//! the base `prompts` table. Initialization keeps
//! the table and replaces its sync triggers. After the virtual table exists, if
//! `prompts` has rows and the FTS row count does not match the non-private
//! prompt count, non-private rows are inserted into the index. Private prompts
//! stay out of FTS. Triggers keep the index in sync for later writes.

use rusqlite::Connection;

use crate::error::AppError;

/// Creates the `prompts_fts` FTS5 virtual table and its sync triggers.
///
/// Executes the DDL in a single transaction so the table and all three triggers
/// are created atomically. When
/// `prompts` already has rows (schema upgrade of a non-empty library), a count
/// mismatch against the FTS index rebuilds from `is_private = 0` rows only.
///
/// Must be called on the same connection as (and immediately after)
/// [`crate::storage::init_schema`], so the `prompts` table the triggers reference
/// already exists.
pub fn init_fts(conn: &Connection) -> Result<(), AppError> {
    install_fts_schema(conn)
        .map_err(|e| AppError::internal(format!("failed to initialize FTS index: {e}")))?;
    rebuild_fts_if_stale(conn)
}

fn install_fts_schema(conn: &Connection) -> rusqlite::Result<()> {
    let tx = conn.unchecked_transaction()?;
    let exists: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='prompts_fts')",
        [],
        |row| row.get(0),
    )?;
    if exists && !has_expected_columns(&tx)? {
        tx.execute_batch(
            "DROP TRIGGER IF EXISTS prompts_ai;
             DROP TRIGGER IF EXISTS prompts_ad;
             DROP TRIGGER IF EXISTS prompts_au;
             DROP TABLE IF EXISTS prompts_fts;",
        )?;
    }
    tx.execute_batch(FTS_SETUP)?;
    for trigger in SYNC_TRIGGERS {
        tx.execute(trigger, [])?;
    }
    tx.commit()
}

/// Explicitly drops and recreates the 7-column external-content FTS5 table,
/// installs all sync triggers, and unconditionally repopulates active public
/// prompts inside an active migration transaction.
pub(crate) fn recreate_fts_in_tx(tx: &rusqlite::Transaction<'_>) -> Result<(), AppError> {
    tx.execute_batch(
        "DROP TRIGGER IF EXISTS prompts_ai;
         DROP TRIGGER IF EXISTS prompts_ad;
         DROP TRIGGER IF EXISTS prompts_au;
         DROP TABLE IF EXISTS prompts_fts;",
    )
    .map_err(|e| AppError::internal(format!("failed to drop legacy FTS index: {e}")))?;
    tx.execute_batch(FTS_SETUP)
        .map_err(|e| AppError::internal(format!("failed to create 7-column FTS index: {e}")))?;
    for trigger in SYNC_TRIGGERS {
        tx.execute(trigger, [])
            .map_err(|e| AppError::internal(format!("failed to install FTS sync trigger: {e}")))?;
    }
    tx.execute_batch(REPOPULATE_FTS_SQL)
        .map_err(|e| AppError::internal(format!("failed to repopulate FTS index: {e}")))?;
    Ok(())
}

const EXPECTED_FTS_COLUMNS: [&str; 7] = [
    "title",
    "description",
    "system_prompt",
    "user_prompt",
    "tags",
    "agents",
    "models",
];

/// Verify that `prompts_fts` exposes all 7 indexed columns in canonical order.
pub(crate) fn has_expected_columns(conn: &Connection) -> rusqlite::Result<bool> {
    let mut stmt = conn.prepare("PRAGMA table_info(prompts_fts)")?;
    let columns = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(columns.len() == EXPECTED_FTS_COLUMNS.len()
        && columns
            .iter()
            .zip(EXPECTED_FTS_COLUMNS.iter())
            .all(|(actual, expected)| actual == expected))
}

/// Verify that the desktop's actual trigger programs will maintain this index.
pub(crate) fn has_sync_triggers(conn: &Connection) -> rusqlite::Result<bool> {
    let mut lookup = conn.prepare(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema
         WHERE type='trigger' AND tbl_name='prompts' AND sql=?1)",
    )?;
    for trigger in SYNC_TRIGGERS {
        if !lookup.query_row([trigger], |row| row.get::<_, bool>(0))? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Rebuilds `prompts_fts` from current active non-private `prompts` when the index is
/// empty or its row count does not match. Uses an explicit `INSERT ... SELECT`
/// rather than FTS5 `rebuild`, which would index private or trashed bodies from the
/// external content table.
fn rebuild_fts_if_stale(conn: &Connection) -> Result<(), AppError> {
    let public_prompts: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM prompts WHERE is_private = 0 AND deleted_at IS NULL",
            [],
            |row| row.get(0),
        )
        .map_err(|e| AppError::internal(format!("failed to count prompts for FTS rebuild: {e}")))?;
    // External-content FTS5: `COUNT(*) FROM prompts_fts` reads the content
    // table, including private rows and rows that were never indexed. The
    // docsize shadow table counts documents actually in the index.
    let indexed: i64 = conn
        .query_row("SELECT COUNT(*) FROM prompts_fts_docsize", [], |row| {
            row.get(0)
        })
        .map_err(|e| AppError::internal(format!("failed to count FTS rows: {e}")))?;
    if indexed == public_prompts {
        return Ok(());
    }

    let tx = conn
        .unchecked_transaction()
        .map_err(|e| AppError::internal(format!("failed to start FTS rebuild: {e}")))?;
    tx.execute_batch(REPOPULATE_FTS_SQL)
        .map_err(|e| AppError::internal(format!("failed to rebuild FTS index: {e}")))?;
    tx.commit()
        .map_err(|e| AppError::internal(format!("failed to commit FTS rebuild: {e}")))?;
    Ok(())
}

const REPOPULATE_FTS_SQL: &str = r#"
INSERT INTO prompts_fts(prompts_fts) VALUES('delete-all');
INSERT INTO prompts_fts(rowid, title, description, system_prompt, user_prompt, tags, agents, models)
SELECT rowid, title, description, system_prompt, user_prompt, tags, agents, models
FROM prompts
WHERE is_private = 0 AND deleted_at IS NULL;
"#;

const FTS_SETUP: &str = r#"
-- FTS5 mirror of prompts (external content), kept in sync by the triggers below.
CREATE VIRTUAL TABLE IF NOT EXISTS prompts_fts USING fts5(
  title, description, system_prompt, user_prompt, tags, agents, models,
  content='prompts', content_rowid='rowid'
);

DROP TRIGGER IF EXISTS prompts_ai;
DROP TRIGGER IF EXISTS prompts_ad;
DROP TRIGGER IF EXISTS prompts_au;
"#;

// Keep these statements in the form SQLite stores in sqlite_schema.sql
// (no trailing semicolon), so preflight checks the same programs we install.
const SYNC_TRIGGERS: [&str; 3] = [
    r#"CREATE TRIGGER prompts_ai AFTER INSERT ON prompts BEGIN
  INSERT INTO prompts_fts(rowid, title, description, system_prompt, user_prompt, tags, agents, models)
  SELECT NEW.rowid, NEW.title, NEW.description, NEW.system_prompt, NEW.user_prompt, NEW.tags, NEW.agents, NEW.models
  WHERE NEW.is_private = 0 AND NEW.deleted_at IS NULL;
END"#,
    // External-content FTS5 needs the old values to remove a document.
    r#"CREATE TRIGGER prompts_ad AFTER DELETE ON prompts BEGIN
  INSERT INTO prompts_fts(prompts_fts, rowid, title, description, system_prompt, user_prompt, tags, agents, models)
  SELECT 'delete', OLD.rowid, OLD.title, OLD.description, OLD.system_prompt, OLD.user_prompt, OLD.tags, OLD.agents, OLD.models
  WHERE OLD.is_private = 0 AND OLD.deleted_at IS NULL;
END"#,
    // Skip the rewrite for usage-count-only updates (copy tracking).
    r#"CREATE TRIGGER prompts_au AFTER UPDATE ON prompts
WHEN NEW.title IS NOT OLD.title
  OR NEW.description IS NOT OLD.description
  OR NEW.system_prompt IS NOT OLD.system_prompt
  OR NEW.user_prompt IS NOT OLD.user_prompt
  OR NEW.tags IS NOT OLD.tags
  OR NEW.agents IS NOT OLD.agents
  OR NEW.models IS NOT OLD.models
  OR NEW.is_private IS NOT OLD.is_private
  OR NEW.deleted_at IS NOT OLD.deleted_at
BEGIN
  INSERT INTO prompts_fts(prompts_fts, rowid, title, description, system_prompt, user_prompt, tags, agents, models)
  SELECT 'delete', OLD.rowid, OLD.title, OLD.description, OLD.system_prompt, OLD.user_prompt, OLD.tags, OLD.agents, OLD.models
  WHERE OLD.is_private = 0 AND OLD.deleted_at IS NULL;
  INSERT INTO prompts_fts(rowid, title, description, system_prompt, user_prompt, tags, agents, models)
  SELECT NEW.rowid, NEW.title, NEW.description, NEW.system_prompt, NEW.user_prompt, NEW.tags, NEW.agents, NEW.models
  WHERE NEW.is_private = 0 AND NEW.deleted_at IS NULL;
END"#,
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::{create_memory_pool, init_schema};

    /// Inserts a prompt with the given id/title/user_prompt/tags. Other text
    /// columns are left NULL/default. Returns nothing; panics on failure.
    fn insert_prompt(conn: &Connection, id: &str, title: &str, user_prompt: &str, tags: &str) {
        conn.execute(
            "INSERT INTO prompts (id, title, user_prompt, tags, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, 0, 0)",
            rusqlite::params![id, title, user_prompt, tags],
        )
        .unwrap();
    }

    /// Counts FTS rows matching the given FTS5 query expression.
    fn match_count(conn: &Connection, query: &str) -> i64 {
        conn.query_row(
            "SELECT COUNT(*) FROM prompts_fts WHERE prompts_fts MATCH ?1",
            [query],
            |row| row.get(0),
        )
        .unwrap()
    }

    /// Builds an in-memory database with the base schema and the FTS index.
    fn setup() -> r2d2::PooledConnection<r2d2_sqlite::SqliteConnectionManager> {
        let pool = create_memory_pool().unwrap();
        let conn = pool.get().unwrap();
        init_schema(&conn).unwrap();
        init_fts(&conn).unwrap();
        conn
    }

    #[test]
    fn init_fts_creates_table_and_triggers() {
        let conn = setup();

        let table: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='prompts_fts'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(table, 1, "prompts_fts virtual table should exist");

        for trigger in ["prompts_ai", "prompts_ad", "prompts_au"] {
            let count: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='trigger' AND name=?1",
                    [trigger],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(count, 1, "trigger `{trigger}` should exist");
        }
    }

    #[test]
    fn init_fts_is_idempotent() {
        let conn = setup();
        // Running again must not error (table DDL is IF NOT EXISTS; triggers are replaced).
        init_fts(&conn).unwrap();
        init_fts(&conn).unwrap();

        let table: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name='prompts_fts'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(table, 1);
    }

    /// Builds an in-memory database with the base schema but without FTS, so
    /// rows can be inserted before [`init_fts`].
    fn setup_schema_only() -> r2d2::PooledConnection<r2d2_sqlite::SqliteConnectionManager> {
        let pool = create_memory_pool().unwrap();
        let conn = pool.get().unwrap();
        init_schema(&conn).unwrap();
        conn
    }

    #[test]
    fn init_fts_indexes_existing_non_private_prompts() {
        let conn = setup_schema_only();
        for i in 0..3 {
            conn.execute(
                "INSERT INTO prompts (id, title, user_prompt, tags, created_at, updated_at, is_private) \
                 VALUES (?1, ?2, 'body', '[]', 0, 0, 0)",
                rusqlite::params![format!("p{i}"), format!("Keyword{i} UniqueTerm")],
            )
            .unwrap();
        }
        conn.execute(
            "INSERT INTO prompts (id, title, user_prompt, tags, created_at, updated_at, is_private) \
             VALUES ('priv', 'SecretTerm', 'private body', '[]', 0, 0, 1)",
            [],
        )
        .unwrap();

        init_fts(&conn).unwrap();

        assert_eq!(match_count(&conn, "UniqueTerm"), 3);
        assert_eq!(match_count(&conn, "Keyword0"), 1);
        assert_eq!(match_count(&conn, "SecretTerm"), 0);
        let total: i64 = conn
            .query_row("SELECT COUNT(*) FROM prompts_fts_docsize", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(total, 3);
    }

    #[test]
    fn init_fts_rebuild_is_idempotent_with_existing_rows() {
        let conn = setup_schema_only();
        insert_prompt(&conn, "p1", "AlphaTerm", "body", "[]");
        init_fts(&conn).unwrap();
        init_fts(&conn).unwrap();
        assert_eq!(match_count(&conn, "AlphaTerm"), 1);
        let total: i64 = conn
            .query_row("SELECT COUNT(*) FROM prompts_fts_docsize", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(total, 1);
    }

    #[test]
    fn private_prompt_inserted_after_init_is_not_indexed() {
        let conn = setup();
        conn.execute(
            "INSERT INTO prompts (id, title, user_prompt, tags, created_at, updated_at, is_private) \
             VALUES ('priv', 'SecretTerm', 'private body', '[]', 0, 0, 1)",
            [],
        )
        .unwrap();
        assert_eq!(match_count(&conn, "SecretTerm"), 0);
    }

    #[test]
    fn insert_trigger_indexes_prompt() {
        let conn = setup();
        insert_prompt(&conn, "p1", "Dragon Slayer", "A heroic quest", "[]");

        assert_eq!(match_count(&conn, "Dragon"), 1, "title term should match");
        assert_eq!(
            match_count(&conn, "heroic"),
            1,
            "user_prompt term should match"
        );
        assert_eq!(
            match_count(&conn, "wombat"),
            0,
            "absent term should not match"
        );
    }

    #[test]
    fn match_is_case_insensitive() {
        let conn = setup();
        insert_prompt(&conn, "p1", "Dragon Slayer", "A heroic quest", "[]");

        // FTS5 unicode61 tokenizer lowercases, so MATCH is case-insensitive.
        assert_eq!(match_count(&conn, "dragon"), 1);
        assert_eq!(match_count(&conn, "DRAGON"), 1);
    }

    #[test]
    fn tags_json_tokens_are_searchable() {
        let conn = setup();
        insert_prompt(&conn, "p1", "Untitled", "body", r#"["alpha","beta"]"#);

        // The JSON punctuation is treated as token separators, so each tag value
        // is independently searchable.
        assert_eq!(match_count(&conn, "alpha"), 1, "tag value should match");
        assert_eq!(match_count(&conn, "beta"), 1, "tag value should match");
    }

    #[test]
    fn update_trigger_reindexes_changed_terms() {
        let conn = setup();
        insert_prompt(&conn, "p1", "Dragon Slayer", "A heroic quest", "[]");
        assert_eq!(match_count(&conn, "Dragon"), 1);

        conn.execute(
            "UPDATE prompts SET title = 'Phoenix Rising' WHERE id = 'p1'",
            [],
        )
        .unwrap();

        assert_eq!(match_count(&conn, "Phoenix"), 1, "new term should match");
        assert_eq!(
            match_count(&conn, "Dragon"),
            0,
            "old term should no longer match"
        );
    }

    #[test]
    fn delete_trigger_removes_from_index() {
        let conn = setup();
        insert_prompt(&conn, "p1", "Dragon Slayer", "A heroic quest", "[]");
        assert_eq!(match_count(&conn, "Dragon"), 1);

        conn.execute("DELETE FROM prompts WHERE id = 'p1'", [])
            .unwrap();

        assert_eq!(
            match_count(&conn, "Dragon"),
            0,
            "deleted prompt should not match"
        );
        let total: i64 = conn
            .query_row("SELECT COUNT(*) FROM prompts_fts", [], |row| row.get(0))
            .unwrap();
        assert_eq!(total, 0, "index should be empty after delete");
    }

    #[test]
    fn usage_count_only_update_does_not_reindex() {
        let conn = setup();
        insert_prompt(&conn, "p1", "Dragon Slayer", "A heroic quest", "[]");
        assert_eq!(match_count(&conn, "Dragon"), 1);
        let sql: String = conn
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type='trigger' AND name='prompts_au'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(sql.contains("WHEN"));
        assert!(!sql.contains("usage_count"));

        conn.execute(
            "UPDATE prompts SET usage_count = usage_count + 1 WHERE id = 'p1'",
            [],
        )
        .unwrap();
        assert_eq!(match_count(&conn, "Dragon"), 1);
        assert_eq!(match_count(&conn, "heroic"), 1);
    }

    #[test]
    fn search_reflects_write_within_same_connection() {
        // Read-after-write: a MATCH issued right after the committed insert sees
        // the new row, demonstrating the trigger-maintained sync (Req 5.2).
        let conn = setup();
        insert_prompt(&conn, "p1", "Searchable Term", "content", "[]");
        assert_eq!(match_count(&conn, "Searchable"), 1);
    }

    #[test]
    fn soft_delete_restore_and_rebuild_keep_fts_active_only() {
        let conn = setup_schema_only();
        conn.execute_batch(
            "INSERT INTO prompts (id, title, user_prompt, tags, created_at, updated_at, is_private, deleted_at) VALUES
             ('pub-active', 'ActiveToken', 'body', '[]', 0, 0, 0, NULL),
             ('pub-trashed', 'TrashedToken', 'body', '[]', 0, 0, 0, 100),
             ('priv-active', 'SecretActive', 'body', '[]', 0, 0, 1, NULL),
             ('priv-trashed', 'SecretTrashed', 'body', '[]', 0, 0, 1, 200);",
        )
        .unwrap();

        init_fts(&conn).unwrap();
        assert_eq!(match_count(&conn, "ActiveToken"), 1);
        assert_eq!(match_count(&conn, "TrashedToken"), 0);
        assert_eq!(match_count(&conn, "SecretActive"), 0);
        assert_eq!(match_count(&conn, "SecretTrashed"), 0);
        let docsize = |conn: &Connection| -> i64 {
            conn.query_row("SELECT COUNT(*) FROM prompts_fts_docsize", [], |row| {
                row.get(0)
            })
            .unwrap()
        };
        assert_eq!(docsize(&conn), 1);

        // Soft-deleting removes the row from FTS in the same transaction.
        conn.execute(
            "UPDATE prompts SET deleted_at = 300 WHERE id = 'pub-active'",
            [],
        )
        .unwrap();
        assert_eq!(match_count(&conn, "ActiveToken"), 0);
        assert_eq!(docsize(&conn), 0);

        // Mutating a trashed prompt must not re-index it.
        conn.execute(
            "UPDATE prompts SET title = 'StillHiddenToken' WHERE id = 'pub-active'",
            [],
        )
        .unwrap();
        assert_eq!(match_count(&conn, "StillHiddenToken"), 0);
        assert_eq!(docsize(&conn), 0);

        // Restoring re-indexes the row.
        conn.execute(
            "UPDATE prompts SET deleted_at = NULL WHERE id = 'pub-active'",
            [],
        )
        .unwrap();
        assert_eq!(match_count(&conn, "StillHiddenToken"), 1);
        assert_eq!(docsize(&conn), 1);

        // Permanently deleting a trashed row must leave docsize untouched.
        conn.execute("DELETE FROM prompts WHERE id = 'pub-trashed'", [])
            .unwrap();
        assert_eq!(docsize(&conn), 1);
    }

    #[test]
    fn seven_column_fts_indexes_and_reindexes_agents_and_models_only() {
        let conn = setup();
        let cols: Vec<String> = conn
            .prepare("PRAGMA table_info(prompts_fts)")
            .unwrap()
            .query_map([], |row| row.get::<_, String>(1))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(
            cols,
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

        conn.execute(
            "INSERT INTO prompts (id, title, user_prompt, tags, agents, models, created_at, updated_at) \
             VALUES ('p1', 'BaseTitle', 'body', '[]', '[\"Claude Code\"]', '[\"GPT-5.4\"]', 0, 0)",
            [],
        )
        .unwrap();
        assert_eq!(match_count(&conn, "Claude"), 1);
        assert_eq!(match_count(&conn, "\"GPT-5.4\""), 1);

        // Classification-only update (add/replace) must reindex via prompts_au WHEN guard.
        conn.execute(
            "UPDATE prompts SET agents = '[\"Antigravity\"]', models = '[\"DeepSeek R1\"]' WHERE id = 'p1'",
            [],
        )
        .unwrap();
        assert_eq!(match_count(&conn, "Claude"), 0);
        assert_eq!(match_count(&conn, "\"GPT-5.4\""), 0);
        assert_eq!(match_count(&conn, "Antigravity"), 1);
        assert_eq!(match_count(&conn, "DeepSeek"), 1);

        // Classification-only removal must clear removed classification tokens.
        conn.execute(
            "UPDATE prompts SET agents = '[]', models = '[]' WHERE id = 'p1'",
            [],
        )
        .unwrap();
        assert_eq!(match_count(&conn, "Antigravity"), 0);
        assert_eq!(match_count(&conn, "DeepSeek"), 0);
        assert_eq!(match_count(&conn, "BaseTitle"), 1);
    }
}
