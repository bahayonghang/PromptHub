//! Data_Path_Manager: per-user directory resolution (Req 23.2) and the
//! configurable data directory (Requirement 19.3–19.10).
//!
//! The selected directory contains SQLite data. Media, rules, backups and logs
//! remain in fixed sibling roots. Which
//! directory is active is recorded in a small JSON *config file*
//! (`{ dataPath, updatedAt }`, mirroring the Reference_App's `data-path.json`).
//! The running process resolves the active directory once at startup, so a
//! configured change only takes effect after a restart — every mutating operation
//! here therefore reports `restartRequired` (19.3, 19.5, 19.8).
//!
//! Responsibilities:
//!
//! - [`resolve_runtime_paths`] / [`database_path`] / [`ensure_directories`]: the
//!   single source of truth for the five per-user runtime subdirectories (data,
//!   media, rule, backup, log) under the platform's application-data root
//!   and the SQLite database path within the data directory, plus the
//!   create-and-verify-writable startup contract (23.2, 23.3, 20.9). The startup
//!   sequence and the Window_Manager's runtime-paths report reuse these so the
//!   resolved set is identical everywhere.
//! - [`get_path`] / [`get_status`]: report the active data directory and whether a
//!   configured change is pending a restart (19.3).
//! - [`preview_change`]: a **read-only** report for a target path — existence,
//!   whether it already holds PromptHub data, whether it is the active directory,
//!   and a recommended action of exactly `migrate` or `switch` (19.4, Property 39).
//! - [`apply_change`]: perform `migrate | switch | overwrite` and report
//!   restart-required (19.5). An unknown action is rejected with `VALIDATION` and
//!   the active directory is left unchanged (19.10).
//! - [`recovery_scan`] / [`recovery_preview`] / [`recovery_apply`]: discover
//!   recoverable PromptHub data in known locations, preview a candidate, and
//!   recover it (19.6–19.8).
//!
//! ## Failure atomicity (19.9)
//!
//! Operations stage a consistent SQLite snapshot in a sibling directory.
//! Per-entry promotion preserves data-path.json and retains old entries until
//! validation and pointer publication succeed. Returned errors restore the
//! target; failed rollback retains named recovery paths and closes admission.
//! The source is read-only. This contract does not promise crash atomicity (19.9).
//!
//! ## Testability / dependency injection
//!
//! Every function takes its filesystem locations as arguments — the active data
//! directory, the config-file path, the set of known recovery locations — rather
//! than reaching into [`crate::state::AppState`] or a live Tauri window. The unit
//! tests below drive the module entirely with [`tempfile`] trees; the
//! Command_Layer (task 17.1) supplies the resolved runtime paths.
#![allow(dead_code)]

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{AppError, LibraryFailure};
use crate::state::RuntimePaths;
use crate::storage::time::{millis_to_iso8601, now_millis};

// ===========================================================================
// Runtime directory resolution (Req 23.2, 20.9)
// ===========================================================================
//
// The Data_Path_Manager is the single source of truth for *where* the
// application's per-user directories live: the six runtime subdirectories under
// the platform's application-data root, and the SQLite database within the data
// directory. The startup sequence ([`crate::commands::startup`]) re-exports these
// and the Window_Manager's `get_runtime_paths` report (Req 20.9) reuses
// [`database_path`], so the resolved set is identical everywhere (Req 23.2).

/// File name of the SQLite database within the data directory.
pub const DATABASE_FILE_NAME: &str = "prompthub.db";

/// Resolves the five per-user runtime directories beneath the application-data
/// root `base` (Req 23.2).
///
/// Each directory is a distinct child of `base`, mirroring the [`RuntimePaths`]
/// fields: `data`, `media`, `rule`, `backup`, `log`. The SQLite database
/// lives at `<data>/prompthub.db` (see [`database_path`]).
pub fn resolve_runtime_paths(base: &Path) -> RuntimePaths {
    RuntimePaths {
        data: base.join("data"),
        media: base.join("media"),
        rule: base.join("rule"),
        backup: base.join("backup"),
        log: base.join("log"),
    }
}

/// Returns the SQLite database file path within the resolved data directory.
pub fn database_path(paths: &RuntimePaths) -> PathBuf {
    paths.data.join(DATABASE_FILE_NAME)
}

/// The labelled runtime directories, in a stable order for deterministic error
/// reporting.
fn directory_entries(paths: &RuntimePaths) -> [(&'static str, &Path); 5] {
    [
        ("data", paths.data.as_path()),
        ("media", paths.media.as_path()),
        ("rule", paths.rule.as_path()),
        ("backup", paths.backup.as_path()),
        ("log", paths.log.as_path()),
    ]
}

/// Creates each runtime directory if absent and verifies it is writable
/// (Req 23.2, 23.3).
///
/// For every directory: it is created (with parents) if it does not exist, then a
/// probe file is written and removed to confirm write access. A failure to create
/// or write returns an `IO` error whose message identifies the affected directory
/// (Req 23.3); no existing data is modified.
pub fn ensure_directories(paths: &RuntimePaths) -> Result<(), AppError> {
    for (label, dir) in directory_entries(paths) {
        ensure_writable_dir(label, dir).map_err(|error| match label {
            "backup" => error.with_library_failure(LibraryFailure::BackupDirectoryUnavailable),
            "data" => error.with_library_failure(LibraryFailure::DirectoryUnavailable),
            _ => error,
        })?;
    }
    Ok(())
}

/// Creates `dir` if needed and confirms it is writable by writing then removing a
/// probe file. The error identifies the affected directory by `label` and path
/// (Req 23.3).
fn ensure_writable_dir(label: &str, dir: &Path) -> Result<(), AppError> {
    fs::create_dir_all(dir).map_err(|e| {
        AppError::io(format!(
            "failed to create {label} directory `{}`: {e}",
            dir.display()
        ))
    })?;

    let probe = dir.join(format!(".prompthub-write-test-{}", uuid::Uuid::new_v4()));
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .map_err(|e| {
            AppError::io(format!(
                "{label} directory `{}` is not writable: {e}",
                dir.display()
            ))
        })?;
    // Best-effort cleanup; a leftover empty probe must never fail startup.
    let _ = fs::remove_file(&probe);
    Ok(())
}

/// Marker entries whose presence in a directory indicates it holds PromptHub
/// data. Ported from the Reference_App's `DATA_MARKERS`
/// (`apps/desktop/src/main/data-path.ts`) plus the unified database file.
const DATA_MARKERS: &[&str] = &[
    "data",
    "config",
    "backups",
    "logs",
    "images",
    "videos",
    "rules",
    "shortcuts.json",
    "shortcut-mode.json",
    "prompthub.db",
    "data/prompthub.db",
];

/// Recommended action when the target already holds PromptHub data: adopt it
/// without copying (19.4).
const ACTION_SWITCH: &str = "switch";
/// Recommended action when the target holds no PromptHub data: copy the current
/// data into it (19.4).
const ACTION_MIGRATE: &str = "migrate";
/// Apply action replacing the target's data with the current data (19.5).
const ACTION_OVERWRITE: &str = "overwrite";

// ===========================================================================
// Config file
// ===========================================================================

/// Persisted data-path configuration (`{ dataPath, updatedAt }`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DataPathConfig {
    /// Absolute path of the configured data directory.
    data_path: String,
    /// ISO_8601 timestamp of when the configuration was last written.
    updated_at: String,
}

/// Only an absent pointer means the default layout. Invalid pointers fail closed.
pub(crate) fn read_configured_path(config_path: &Path) -> Result<Option<PathBuf>, AppError> {
    let raw = match fs::read_to_string(config_path) {
        Ok(raw) => raw,
        Err(e)
            if e.kind() == std::io::ErrorKind::NotFound
                && fs::symlink_metadata(config_path)
                    .is_err_and(|stat| stat.kind() == std::io::ErrorKind::NotFound) =>
        {
            return Ok(None)
        }
        Err(e) => {
            return Err(
                AppError::io(format!("failed to read data-path config: {e}"))
                    .with_library_failure(LibraryFailure::UnreadablePointer),
            )
        }
    };
    let parsed: DataPathConfig = serde_json::from_str(&raw).map_err(|e| {
        AppError::validation(format!("invalid data-path config: {e}"))
            .with_library_failure(LibraryFailure::InvalidPointer)
    })?;
    let path = PathBuf::from(parsed.data_path);
    if !path.is_absolute() {
        return Err(
            AppError::validation("configured data directory must be absolute")
                .with_library_failure(LibraryFailure::InvalidPointer),
        );
    }
    Ok(Some(path))
}

pub fn bootstrap_config_path(base: &Path) -> PathBuf {
    base.join("data").join("data-path.json")
}

/// Resolve the pointer before any database creation or migration.
pub fn resolve_startup_paths(base: &Path) -> Result<RuntimePaths, AppError> {
    let mut paths = resolve_runtime_paths(base);
    if let Some(selected) = selected_directory(base)? {
        validate_usable_directory(&selected)?;
        paths.data = selected;
    } else {
        // No pointer opts into the default location, not into converting an
        // unrelated SQLite file found there. Only a missing file is fresh.
        match fs::symlink_metadata(database_path(&paths)) {
            Ok(_) => validate_database_directory(&paths.data)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                return Err(
                    AppError::io(format!("cannot inspect default database: {e}"))
                        .with_library_failure(LibraryFailure::DatabaseAccess),
                )
            }
        }
    }
    Ok(paths)
}

/// An explicit live launch requires a writable library even without a pointer.
pub(crate) fn resolve_existing_startup_paths(base: &Path) -> Result<RuntimePaths, AppError> {
    let mut paths = resolve_runtime_paths(base);
    if let Some(selected) = selected_directory(base)? {
        paths.data = selected;
    } else if !paths.data.try_exists().map_err(|e| {
        AppError::io(format!("cannot inspect default directory: {e}"))
            .with_library_failure(LibraryFailure::DirectoryUnavailable)
    })? {
        return Err(AppError::validation("PromptHub database is missing")
            .with_library_failure(LibraryFailure::MissingDatabase));
    }
    validate_usable_directory(&paths.data)?;
    Ok(paths)
}

/// Read only the stable pointer. Desktop startup and an offline owner apply
/// different schema and initialization policies after selecting the same path.
pub(crate) fn selected_directory(base: &Path) -> Result<Option<PathBuf>, AppError> {
    if !base.is_absolute() {
        return Err(AppError::validation(
            "platform application-data directory must be absolute",
        ));
    }
    let selected = read_configured_path(&bootstrap_config_path(base))?;
    let paths = resolve_runtime_paths(base);
    validate_fixed_roots(&paths, selected.as_deref().unwrap_or(&paths.data))?;
    Ok(selected)
}

pub(crate) fn validate_fixed_roots(paths: &RuntimePaths, target: &Path) -> Result<(), AppError> {
    let resolve = |path: &Path| {
        canonical_target(path)
            .map_err(|error| error.with_library_failure(LibraryFailure::DirectoryUnavailable))
    };
    let target = resolve(target)?;
    for root in [&paths.media, &paths.rule, &paths.backup, &paths.log] {
        let root = resolve(root)?;
        if target.starts_with(&root) || root.starts_with(&target) {
            return Err(AppError::validation(
                "selected data directory overlaps a fixed runtime directory",
            )
            .with_library_failure(LibraryFailure::InvalidPointer));
        }
    }
    Ok(())
}

/// Validate identity, version and integrity with SQLite read-only flags.
/// Never initialize a missing or foreign database as part of selection.
pub fn validate_database_directory(dir: &Path) -> Result<(), AppError> {
    if !dir.is_absolute() || !dir.is_dir() {
        return Err(AppError::validation(format!(
            "data directory is unavailable: {}",
            dir.display()
        ))
        .with_library_failure(LibraryFailure::DirectoryUnavailable));
    }
    let db = dir.join(DATABASE_FILE_NAME);
    if !fs::symlink_metadata(&db).is_ok_and(|meta| meta.is_file()) {
        return Err(AppError::validation(format!(
            "PromptHub database is missing: {}",
            db.display()
        ))
        .with_library_failure(LibraryFailure::MissingDatabase));
    }
    let conn =
        rusqlite::Connection::open_with_flags(&db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|e| {
                AppError::validation(format!("failed to read selected database: {e}"))
                    .with_library_failure(LibraryFailure::DatabaseAccess)
            })?;
    validate_database(&conn)
}

pub(crate) fn validate_database(conn: &rusqlite::Connection) -> Result<(), AppError> {
    let invalid = |message| {
        AppError::validation(message).with_library_failure(LibraryFailure::CorruptDatabase)
    };
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(|e| invalid(format!("invalid selected database: {e}")))?;
    if !(0..=crate::storage::CURRENT_SCHEMA_VERSION as i64).contains(&version) {
        return Err(AppError::validation(format!(
            "unsupported selected database version: {version}"
        ))
        .with_library_failure(if version < 0 {
            LibraryFailure::CorruptDatabase
        } else {
            LibraryFailure::NewerDatabase
        }));
    }
    for (table, columns) in [
        (
            "prompts",
            &["id", "title", "user_prompt", "created_at", "updated_at"][..],
        ),
        (
            "prompt_versions",
            &["id", "prompt_id", "version", "created_at"][..],
        ),
    ] {
        let mut statement = conn
            .prepare(&format!("PRAGMA table_info({table})"))
            .map_err(|e| invalid(format!("invalid database identity: {e}")))?;
        let names = statement
            .query_map([], |r| r.get::<_, String>(1))
            .map_err(|e| invalid(format!("invalid database identity: {e}")))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| invalid(format!("invalid database identity: {e}")))?;
        if columns
            .iter()
            .any(|column| !names.iter().any(|name| name == column))
        {
            return Err(AppError::validation(
                "selected database is not a supported PromptHub library",
            )
            .with_library_failure(LibraryFailure::ForeignDatabase));
        }
    }
    let mut statement = conn
        .prepare("PRAGMA integrity_check")
        .map_err(|e| invalid(format!("database integrity check failed: {e}")))?;
    let results = statement
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(|e| invalid(format!("database integrity check failed: {e}")))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| invalid(format!("database integrity check failed: {e}")))?;
    if results != ["ok"] {
        return Err(invalid(format!(
            "database integrity check failed: {}",
            results.join("; ")
        )));
    }
    Ok(())
}

/// Check write access without changing database bytes or initializing storage.
fn validate_usable_directory(dir: &Path) -> Result<(), AppError> {
    validate_database_directory(dir)?;
    fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(dir.join(DATABASE_FILE_NAME))
        .map_err(|e| {
            AppError::io(format!("selected database is not writable: {e}"))
                .with_library_failure(LibraryFailure::DatabaseAccess)
        })?;
    ensure_writable_dir("selected data", dir)
        .map_err(|error| error.with_library_failure(LibraryFailure::DirectoryUnavailable))
}

/// Flush a unique sibling file, validate JSON, then replace the pointer.
fn write_configured_path(config_path: &Path, target: &Path) -> Result<(), AppError> {
    let parent = config_path
        .parent()
        .ok_or_else(|| AppError::validation("config parent is missing"))?;
    fs::create_dir_all(parent)
        .map_err(|e| AppError::io(format!("failed to create config directory: {e}")))?;
    let tmp = parent.join(format!(".data-path-{}.tmp", uuid::Uuid::new_v4()));
    let result = (|| {
        let config = DataPathConfig {
            data_path: path_string(target),
            updated_at: millis_to_iso8601(now_millis()),
        };
        let bytes =
            serde_json::to_vec_pretty(&config).map_err(|e| AppError::internal(e.to_string()))?;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .map_err(|e| AppError::io(format!("failed to stage data-path config: {e}")))?;
        file.write_all(&bytes)
            .and_then(|_| file.sync_all())
            .map_err(|e| AppError::io(format!("failed to flush data-path config: {e}")))?;
        drop(file);
        if read_configured_path(&tmp)?.as_deref() != Some(target) {
            return Err(AppError::validation(
                "staged data-path config does not match the target",
            ));
        }
        fs::rename(&tmp, config_path)
            .map_err(|e| AppError::io(format!("failed to publish data-path config: {e}")))
    })();
    if result.is_err() {
        cleanup_owned(&tmp);
    }
    result
}

// ===========================================================================
// Path helpers
// ===========================================================================

/// Returns `true` when `a` and `b` refer to the same location. Canonicalizes when
/// both exist (resolving symlinks/`..`), otherwise compares the paths directly.
fn same_path(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => a == b,
    }
}

/// Renders a path as an owned `String` for the wire.
fn path_string(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// Returns `true` when `path` is `root` or a descendant of `root`.
fn path_is_prefix(root: &Path, path: &Path) -> bool {
    let root: Vec<_> = root.components().collect();
    let path: Vec<_> = path.components().collect();
    path.starts_with(&root)
}

fn is_under_runtime_paths(canonical: &Path, paths: &RuntimePaths) -> bool {
    directory_entries(paths).into_iter().any(|(_, root)| {
        root.canonicalize()
            .ok()
            .is_some_and(|root_c| path_is_prefix(&root_c, canonical))
    })
}

/// Canonicalizes an existing `path` and requires it to sit under a RuntimePaths
/// root (data/media/rule/backup/log). Missing paths return `NOT_FOUND`; paths
/// outside the roots return `VALIDATION`.
pub fn ensure_existing_under_runtime_paths(
    path: &Path,
    paths: &RuntimePaths,
) -> Result<PathBuf, AppError> {
    let canonical = path
        .canonicalize()
        .map_err(|_| AppError::not_found(format!("path `{}` does not exist", path.display())))?;
    if is_under_runtime_paths(&canonical, paths) {
        Ok(canonical)
    } else {
        Err(AppError::validation(format!(
            "path `{}` is outside the allowed application directories",
            path.display()
        )))
    }
}

/// Resolves `path` even when the final file does not exist yet, then requires
/// the resolved location to sit under a RuntimePaths root. Used for export
/// destinations that the caller is about to create.
pub fn ensure_destination_under_runtime_paths(
    path: &Path,
    paths: &RuntimePaths,
) -> Result<PathBuf, AppError> {
    let resolved = soft_canonicalize(path)?;
    if is_under_runtime_paths(&resolved, paths) {
        Ok(resolved)
    } else {
        Err(AppError::validation(format!(
            "destination `{}` is outside the allowed application directories",
            path.display()
        )))
    }
}

/// Canonicalizes the longest existing prefix of `path` and rejoins missing
/// components. Rejects `.` / `..` in the missing suffix so a non-existent
/// destination cannot walk out of an allowed root.
pub(crate) fn canonical_target(path: &Path) -> Result<PathBuf, AppError> {
    soft_canonicalize(path)
}

fn soft_canonicalize(path: &Path) -> Result<PathBuf, AppError> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|e| AppError::io(format!("failed to resolve current directory: {e}")))?
            .join(path)
    };

    let mut cursor = absolute.as_path();
    let mut missing = Vec::new();
    while !cursor.exists() {
        match cursor.file_name() {
            Some(name) => {
                missing.push(name.to_os_string());
                cursor = cursor
                    .parent()
                    .ok_or_else(|| AppError::validation("destination path is invalid"))?;
            }
            None => return Err(AppError::validation("destination path is invalid")),
        }
    }

    let mut canonical = cursor
        .canonicalize()
        .map_err(|_| AppError::not_found(format!("path `{}` does not exist", path.display())))?;
    for name in missing.into_iter().rev() {
        if name == "." || name == ".." {
            return Err(AppError::validation(
                "destination path must not contain `.` or `..` after the existing prefix",
            ));
        }
        canonical.push(name);
    }
    Ok(canonical)
}

/// Kind of one-time confirm token issued by a data-path preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConfirmKind {
    /// Token from `data.previewChange`, consumed by `data.applyChange`.
    Change,
    /// Token from `data.recoveryPreview`, consumed by `data.recoveryApply`.
    Recovery,
}

/// In-memory one-time tokens that bind a preview to a later apply.
#[derive(Debug, Default)]
pub struct ConfirmTokenRegistry {
    tokens: HashMap<(ConfirmKind, String), String>,
}

impl ConfirmTokenRegistry {
    /// Issues a fresh token for `(kind, path)`, replacing any previous token
    /// for that pair.
    pub fn issue(&mut self, kind: ConfirmKind, path: &Path) -> String {
        let token = uuid::Uuid::new_v4().to_string();
        self.tokens.insert((kind, path_string(path)), token.clone());
        token
    }

    /// Consumes `token` for `(kind, path)`. Missing, wrong, or reused tokens
    /// return `VALIDATION`.
    pub fn consume(&mut self, kind: ConfirmKind, path: &Path, token: &str) -> Result<(), AppError> {
        if token.is_empty() {
            return Err(AppError::validation("confirm token is required"));
        }
        let key = (kind, path_string(path));
        match self.tokens.get(&key) {
            Some(issued) if issued == token => {
                self.tokens.remove(&key);
                Ok(())
            }
            _ => Err(AppError::validation(
                "confirm token is invalid or has already been used",
            )),
        }
    }
}

// ===========================================================================
// Data inspection (read-only)
// ===========================================================================

/// Kind of a discovered marker entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MarkerKind {
    /// A regular file.
    File,
    /// A directory.
    Directory,
    /// Anything else (symlink, device, …).
    Other,
}

/// A PromptHub data marker discovered inside an inspected directory (19.4, 19.7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataMarker {
    /// The marker name (e.g. `data`, `prompthub.db`).
    pub name: String,
    /// Absolute path of the marker.
    pub path: String,
    /// Whether the marker is a file, directory, or other.
    pub kind: MarkerKind,
}

/// Discovers the PromptHub data markers present directly under `dir`.
///
/// Pure read-only inspection — performs no writes. Returns an empty vector when
/// `dir` does not exist or holds no markers.
pub(crate) fn discover_markers(dir: &Path) -> Vec<DataMarker> {
    let mut markers = Vec::new();
    if !dir.is_dir() {
        return markers;
    }
    for name in DATA_MARKERS {
        let marker_path = dir.join(name);
        let kind = match fs::symlink_metadata(&marker_path) {
            Ok(meta) if meta.is_dir() => MarkerKind::Directory,
            Ok(meta) if meta.is_file() => MarkerKind::File,
            Ok(_) => MarkerKind::Other,
            Err(_) => continue,
        };
        markers.push(DataMarker {
            name: (*name).to_string(),
            path: path_string(&marker_path),
            kind,
        });
    }
    markers
}

// ===========================================================================
// get_path / get_status (19.3)
// ===========================================================================

/// Active data-path status (19.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DataPathStatus {
    /// The data directory the running process is currently using.
    pub active_path: String,
    /// The configured data directory, when one is recorded and differs from
    /// `active_path` (i.e. a change awaiting restart).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub configured_path: Option<String>,
    /// Whether a restart is required to adopt a configured change.
    pub restart_required: bool,
}

/// Returns the active data directory (19.3).
pub fn get_path(active_data_dir: &Path) -> Result<String, AppError> {
    Ok(path_string(active_data_dir))
}

/// Returns the active data directory and whether a configured change is pending a
/// restart (19.3).
///
/// `restart_required` is `true` when the config file records a data path that
/// differs from the active directory — meaning the change will take effect on the
/// next launch.
pub fn get_status(active_data_dir: &Path, config_path: &Path) -> Result<DataPathStatus, AppError> {
    let configured = read_configured_path(config_path)?;
    let restart_required = configured
        .as_deref()
        .is_some_and(|configured| !same_path(configured, active_data_dir));
    let configured_path = if restart_required {
        configured.as_deref().map(path_string)
    } else {
        None
    };
    Ok(DataPathStatus {
        active_path: path_string(active_data_dir),
        configured_path,
        restart_required,
    })
}

// ===========================================================================
// preview_change (19.4)
// ===========================================================================

/// Read-only preview of a data-path change (19.4, Property 39).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewResult {
    /// The target path that was previewed.
    pub target_path: String,
    /// Whether the target path exists.
    pub exists: bool,
    /// Whether the target already contains PromptHub data.
    pub has_prompt_hub_data: bool,
    /// Whether the target is the active data directory.
    pub is_current: bool,
    /// Recommended action: `migrate` (target empty) or `switch` (target has data).
    pub recommended_action: String,
    /// PromptHub data markers found at the target.
    pub markers: Vec<DataMarker>,
    /// One-time token required by the matching `data.applyChange`.
    pub confirm_token: String,
}

/// Reports the state of `target` for a prospective data-path change, **without
/// modifying** the target or the active data directory (19.4, Property 39).
///
/// The recommended action is `switch` when the target already holds PromptHub
/// data (adopt it as-is) and `migrate` otherwise (copy the current data into it).
pub fn preview_change(
    active_data_dir: &Path,
    target: &Path,
    tokens: &mut ConfirmTokenRegistry,
) -> Result<PreviewResult, AppError> {
    let exists = target.exists();
    let markers = discover_markers(target);
    let has_prompt_hub_data = !markers.is_empty();
    let is_current = same_path(target, active_data_dir);
    let recommended_action = if has_prompt_hub_data {
        ACTION_SWITCH
    } else {
        ACTION_MIGRATE
    };
    Ok(PreviewResult {
        target_path: path_string(target),
        exists,
        has_prompt_hub_data,
        is_current,
        recommended_action: recommended_action.to_string(),
        markers,
        confirm_token: tokens.issue(ConfirmKind::Change, target),
    })
}

// ===========================================================================
// apply_change (19.5, 19.9, 19.10)
// ===========================================================================

/// Result of an apply or recovery operation (19.5, 19.8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyResult {
    /// Whether a restart is required to complete the change (always `true`).
    pub restart_required: bool,
    /// The newly configured data directory.
    pub configured_path: String,
}

/// Applies a data-path change with `action` ∈ {`migrate`, `switch`, `overwrite`}
/// and reports restart-required (19.5).
///
/// - `migrate` / `overwrite`: copy the current data into `target`, then record
///   `target` as the configured data path. Both move the current data into the
///   target; `overwrite` is the user's explicit choice to replace data already
///   present there.
/// - `switch`: adopt `target` as the configured data path without copying.
///
/// An action outside that set is rejected with `VALIDATION`, leaving the active
/// directory unchanged (19.10). On any failure the active directory is left
/// unchanged with no partial state (19.9).
pub fn apply_change(
    active_data_dir: &Path,
    config_path: &Path,
    target: &Path,
    action: &str,
    confirm_token: &str,
    tokens: &mut ConfirmTokenRegistry,
) -> Result<ApplyResult, AppError> {
    tokens.consume(ConfirmKind::Change, target, confirm_token)?;
    apply_confirmed_change(active_data_dir, config_path, target, action)
        .map_err(|failure| failure.error)
}

/// Called only after the command drains all accepted content operations.
pub(crate) fn apply_confirmed_change(
    source: &Path,
    config: &Path,
    target: &Path,
    action: &str,
) -> Result<ApplyResult, TransitionFailure> {
    apply_with_hook(source, config, target, action, &mut |_| Ok(()))
}

fn apply_with_hook(
    source: &Path,
    config: &Path,
    target: &Path,
    action: &str,
    hook: &mut dyn FnMut(TransitionStep) -> Result<(), AppError>,
) -> Result<ApplyResult, TransitionFailure> {
    validate_change(source, config, target, action)?;
    if action == ACTION_SWITCH {
        validate_usable_directory(target)?;
    }
    let mut replacement = if action == ACTION_SWITCH {
        None
    } else {
        Some(Replacement::stage(source, target, hook)?)
    };
    let result = (|| {
        if let Some(replacement) = &mut replacement {
            replacement.promote()?;
        }
        hook(TransitionStep::Promoted)?;
        validate_usable_directory(target)?;
        hook(TransitionStep::Publish)?;
        write_configured_path(config, target)
    })();
    if let Err(error) = result {
        return Err(rollback_failure(replacement.as_mut(), error, hook));
    }
    if let Some(replacement) = replacement {
        replacement.commit();
    }
    Ok(ApplyResult {
        restart_required: true,
        configured_path: path_string(target),
    })
}

pub(crate) fn validate_change(
    source: &Path,
    config: &Path,
    target: &Path,
    action: &str,
) -> Result<(), AppError> {
    if ![ACTION_MIGRATE, ACTION_OVERWRITE, ACTION_SWITCH].contains(&action) {
        return Err(AppError::validation(format!(
            "unknown data-path action {action}; expected migrate, switch, or overwrite"
        )));
    }
    validate_separate_paths(source, target)?;
    let target_identity = soft_canonicalize(target)?;
    let config_identity = soft_canonicalize(config)?;
    if config_identity.starts_with(&target_identity)
        && config_identity.parent() != Some(target_identity.as_path())
    {
        return Err(AppError::validation(
            "target contains the bootstrap directory and fixed runtime roots",
        ));
    }
    if action == ACTION_SWITCH {
        validate_database_directory(target)?;
    } else {
        validate_database_directory(source)?;
    }
    Ok(())
}

// ===========================================================================
// Recovery (19.6, 19.7, 19.8)
// ===========================================================================

/// A recoverable PromptHub data source discovered by [`recovery_scan`] (19.6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoverySource {
    /// Absolute path of the candidate source directory.
    pub path: String,
    /// PromptHub data markers found at the source.
    pub markers: Vec<DataMarker>,
}

/// Searches `known_locations` for recoverable PromptHub data, returning the
/// candidate sources without modifying anything (19.6).
///
/// A location qualifies when it holds PromptHub data and is not the active data
/// directory. Returns an empty list when nothing recoverable is found. Duplicate
/// locations (resolving to the same directory) are reported once.
pub fn recovery_scan(
    active_data_dir: &Path,
    known_locations: &[PathBuf],
) -> Result<Vec<RecoverySource>, AppError> {
    let mut sources: Vec<RecoverySource> = Vec::new();
    for location in known_locations {
        if same_path(location, active_data_dir) {
            continue;
        }
        if sources
            .iter()
            .any(|s| same_path(Path::new(&s.path), location))
        {
            continue;
        }
        let markers = discover_markers(location);
        if !markers.is_empty() {
            sources.push(RecoverySource {
                path: path_string(location),
                markers,
            });
        }
    }
    Ok(sources)
}

/// Read-only preview of a recovery candidate's recoverable contents (19.7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryPreview {
    /// Absolute path of the candidate source.
    pub source_path: String,
    /// Whether the source exists.
    pub exists: bool,
    /// Whether the source contains recoverable PromptHub data.
    pub has_prompt_hub_data: bool,
    /// PromptHub data markers found at the source.
    pub markers: Vec<DataMarker>,
    /// One-time token required by the matching `data.recoveryApply`.
    pub confirm_token: String,
}

/// Reports the recoverable contents of `source` without modifying current data
/// (19.7).
pub fn recovery_preview(
    source: &Path,
    tokens: &mut ConfirmTokenRegistry,
) -> Result<RecoveryPreview, AppError> {
    let markers = discover_markers(source);
    Ok(RecoveryPreview {
        source_path: path_string(source),
        exists: source.exists(),
        has_prompt_hub_data: !markers.is_empty(),
        markers,
        confirm_token: tokens.issue(ConfirmKind::Recovery, source),
    })
}

/// Recovers data from `source` into the active data directory and reports
/// restart-required (19.8).
///
/// `source` must contain recoverable PromptHub data, otherwise the request is
/// rejected with `VALIDATION` and nothing is changed. The recovery copies the
/// source into the active data directory using the same staged promotion as
/// [`apply_change`], so a failure leaves the active directory unchanged with no
/// partial state (19.9).
pub fn recovery_apply(
    active_data_dir: &Path,
    source: &Path,
    confirm_token: &str,
    tokens: &mut ConfirmTokenRegistry,
) -> Result<ApplyResult, AppError> {
    tokens.consume(ConfirmKind::Recovery, source, confirm_token)?;
    replace_data_directory(source, active_data_dir).map_err(|failure| failure.error)?;
    Ok(ApplyResult {
        restart_required: true,
        configured_path: path_string(active_data_dir),
    })
}

/// A failed rollback must keep command admission closed.
#[derive(Debug)]
pub(crate) struct TransitionFailure {
    pub error: AppError,
    pub rollback_failed: bool,
}
impl From<AppError> for TransitionFailure {
    fn from(error: AppError) -> Self {
        Self {
            error,
            rollback_failed: false,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TransitionStep {
    Snapshot,
    Promoted,
    Publish,
    Rollback,
}

pub(crate) fn validate_separate_paths(source: &Path, target: &Path) -> Result<(), AppError> {
    if !source.is_absolute() || !target.is_absolute() {
        return Err(AppError::validation("data directories must be absolute"));
    }
    let source = soft_canonicalize(source)?;
    let target = soft_canonicalize(target)?;
    if source.starts_with(&target) || target.starts_with(&source) {
        return Err(AppError::validation(
            "source and target data directories must not overlap",
        ));
    }
    Ok(())
}

fn cleanup_owned(path: &Path) {
    let result = if path.is_dir() {
        fs::remove_dir_all(path)
    } else {
        fs::remove_file(path)
    };
    if let Err(error) = result {
        if error.kind() != std::io::ErrorKind::NotFound {
            crate::logging::event(
                crate::logging::Level::Error,
                "data-path",
                format!("cleanup retained {}: {error}", path.display()),
            );
        }
    }
}

/// Per-entry promotion always preserves the root bootstrap pointer.
/// Old entries remain in backup until validation and pointer publication finish.
struct Replacement {
    target: PathBuf,
    staging: PathBuf,
    backup: PathBuf,
    target_existed: bool,
    old_entries: Vec<std::ffi::OsString>,
    new_entries: Vec<std::ffi::OsString>,
}

impl Replacement {
    fn stage(
        source: &Path,
        target: &Path,
        hook: &mut dyn FnMut(TransitionStep) -> Result<(), AppError>,
    ) -> Result<Self, AppError> {
        validate_separate_paths(source, target)?;
        validate_database_directory(source)?;
        let parent = target
            .parent()
            .ok_or_else(|| AppError::validation("target directory needs a parent"))?;
        fs::create_dir_all(parent)
            .map_err(|e| AppError::io(format!("failed to create target parent: {e}")))?;
        let id = uuid::Uuid::new_v4();
        let staging = parent.join(format!(".prompthub-staging-{id}"));
        let backup = parent.join(format!(".prompthub-backup-{id}"));
        fs::create_dir(&staging)
            .map_err(|e| AppError::io(format!("failed to create staging: {e}")))?;
        let result = (|| {
            crate::services::sync::snapshot_data_directory(source, &staging)?;
            hook(TransitionStep::Snapshot)?;
            validate_database_directory(&staging)
        })();
        if let Err(error) = result {
            cleanup_owned(&staging);
            return Err(error);
        }
        Ok(Self {
            target: target.to_owned(),
            staging,
            backup,
            target_existed: target.exists(),
            old_entries: vec![],
            new_entries: vec![],
        })
    }

    fn promote(&mut self) -> Result<(), AppError> {
        fs::create_dir(&self.backup)
            .map_err(|e| AppError::io(format!("failed to create rollback directory: {e}")))?;
        fs::create_dir_all(&self.target)
            .map_err(|e| AppError::io(format!("failed to create target: {e}")))?;
        for name in entry_names(&self.target)? {
            if name == "data-path.json" {
                continue;
            }
            fs::rename(self.target.join(&name), self.backup.join(&name)).map_err(|e| {
                AppError::io(format!(
                    "failed to preserve target entry {}: {e}",
                    self.target.join(&name).display()
                ))
            })?;
            self.old_entries.push(name);
        }
        for name in entry_names(&self.staging)? {
            fs::rename(self.staging.join(&name), self.target.join(&name)).map_err(|e| {
                AppError::io(format!(
                    "failed to promote target entry {}: {e}",
                    self.target.join(&name).display()
                ))
            })?;
            self.new_entries.push(name);
        }
        Ok(())
    }

    fn rollback(&mut self) -> Result<(), AppError> {
        for name in self.new_entries.iter().rev() {
            fs::rename(self.target.join(name), self.staging.join(name)).map_err(|e| {
                AppError::io(format!(
                    "cannot undo target entry {}: {e}; rollback retained at {}",
                    self.target.join(name).display(),
                    self.backup.display()
                ))
            })?;
        }
        for name in self.old_entries.iter().rev() {
            fs::rename(self.backup.join(name), self.target.join(name)).map_err(|e| {
                AppError::io(format!(
                    "cannot restore target entry {}: {e}; rollback retained at {}",
                    self.target.join(name).display(),
                    self.backup.display()
                ))
            })?;
        }
        if !self.target_existed && self.target.is_dir() {
            fs::remove_dir(&self.target).map_err(|e| {
                AppError::io(format!(
                    "cannot remove new target {}: {e}",
                    self.target.display()
                ))
            })?;
        }
        cleanup_owned(&self.backup);
        cleanup_owned(&self.staging);
        Ok(())
    }

    fn commit(self) {
        cleanup_owned(&self.backup);
        cleanup_owned(&self.staging);
    }
}

fn entry_names(dir: &Path) -> Result<Vec<std::ffi::OsString>, AppError> {
    let mut names = fs::read_dir(dir)
        .map_err(|e| AppError::io(format!("cannot read {}: {e}", dir.display())))?
        .map(|entry| entry.map(|e| e.file_name()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| AppError::io(format!("cannot read directory entry: {e}")))?;
    names.sort();
    Ok(names)
}

fn rollback_failure(
    replacement: Option<&mut Replacement>,
    error: AppError,
    hook: &mut dyn FnMut(TransitionStep) -> Result<(), AppError>,
) -> TransitionFailure {
    if let Some(replacement) = replacement {
        if let Err(rollback) = hook(TransitionStep::Rollback).and_then(|_| replacement.rollback()) {
            let error = AppError::io(format!("{error}; rollback failed: {rollback}; preserve target {}, backup {} and staging {}", replacement.target.display(), replacement.backup.display(), replacement.staging.display()));
            crate::logging::event(crate::logging::Level::Error, "data-path", &error.message);
            return TransitionFailure {
                error,
                rollback_failed: true,
            };
        }
    }
    TransitionFailure {
        error,
        rollback_failed: false,
    }
}

pub(crate) fn replace_data_directory(
    source: &Path,
    target: &Path,
) -> Result<(), TransitionFailure> {
    let mut hook = |_| Ok(());
    let mut replacement = Replacement::stage(source, target, &mut hook)?;
    if let Err(error) = replacement
        .promote()
        .and_then(|_| validate_database_directory(target))
    {
        return Err(rollback_failure(Some(&mut replacement), error, &mut hook));
    }
    replacement.commit();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    /// Writes a PromptHub-data marker file into `dir` so it looks like a data dir.
    fn seed_data(dir: &Path) {
        fs::create_dir_all(dir).unwrap();
        let conn = rusqlite::Connection::open(dir.join("prompthub.db")).unwrap();
        crate::storage::init_schema(&conn).unwrap();
        fs::create_dir_all(dir.join("data")).unwrap();
        fs::write(dir.join("data").join("prompthub.db"), b"DB").unwrap();
    }

    fn preview(active: &Path, target: &Path, tokens: &mut ConfirmTokenRegistry) -> PreviewResult {
        preview_change(active, target, tokens).unwrap()
    }

    // --- runtime directory resolution (23.2, 23.3, 20.9) ---

    #[test]
    fn resolve_runtime_paths_uses_distinct_children() {
        let base = Path::new("/app");
        let paths = resolve_runtime_paths(base);
        assert_eq!(paths.data, base.join("data"));
        assert_eq!(paths.media, base.join("media"));
        assert_eq!(paths.rule, base.join("rule"));
        assert_eq!(paths.backup, base.join("backup"));
        assert_eq!(paths.log, base.join("log"));
        let all = [
            &paths.data,
            &paths.media,
            &paths.rule,
            &paths.backup,
            &paths.log,
        ];
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                assert_ne!(a, b);
            }
        }
    }

    #[test]
    fn database_path_is_under_data_dir() {
        let paths = resolve_runtime_paths(Path::new("/app"));
        assert_eq!(database_path(&paths), paths.data.join("prompthub.db"));
    }

    #[test]
    fn ensure_directories_creates_all_managed_directories() {
        let tmp = TempDir::new().unwrap();
        let paths = resolve_runtime_paths(tmp.path());
        ensure_directories(&paths).unwrap();
        for (_, dir) in directory_entries(&paths) {
            assert!(dir.is_dir(), "expected `{}` to be created", dir.display());
        }
    }

    #[test]
    fn ensure_directories_preserves_unmanaged_legacy_skill_directory() {
        let tmp = TempDir::new().unwrap();
        let legacy_file = tmp.path().join("skill").join("legacy.txt");
        fs::create_dir_all(legacy_file.parent().unwrap()).unwrap();
        fs::write(&legacy_file, b"legacy skill bytes").unwrap();

        ensure_directories(&resolve_runtime_paths(tmp.path())).unwrap();

        assert_eq!(fs::read(legacy_file).unwrap(), b"legacy skill bytes");
    }

    #[test]
    fn ensure_directories_is_idempotent_and_leaves_no_probe_file() {
        let tmp = TempDir::new().unwrap();
        let paths = resolve_runtime_paths(tmp.path());
        ensure_directories(&paths).unwrap();
        // A second run over already-existing directories must succeed.
        ensure_directories(&paths).unwrap();
        for (_, dir) in directory_entries(&paths) {
            assert!(!dir.join(".prompthub-write-test").exists());
        }
    }

    #[test]
    fn ensure_writable_dir_error_identifies_the_directory() {
        // A path whose parent is a file cannot be created as a directory.
        let tmp = TempDir::new().unwrap();
        let file = tmp.path().join("a-file");
        fs::write(&file, b"x").unwrap();
        let blocked = file.join("data");
        let err = ensure_writable_dir("data", &blocked).unwrap_err();
        assert_eq!(err.code_str(), "IO");
        assert!(err.message.contains("data"));
    }

    // --- get_path / get_status (19.3) ---

    #[test]
    fn get_path_returns_active_directory() {
        let tmp = TempDir::new().unwrap();
        let active = tmp.path().join("active");
        assert_eq!(get_path(&active).unwrap(), path_string(&active));
    }

    #[cfg(windows)]
    #[test]
    fn an_unresolvable_pointer_target_reports_an_unavailable_directory() {
        let root = TempDir::new().unwrap();
        let base = root.path();
        // An unavailable local volume has no existing prefix to canonicalize.
        let target = PathBuf::from(r"\\?\Volume{00000000-0000-0000-0000-000000000000}\library");
        let config = bootstrap_config_path(base);
        fs::create_dir_all(config.parent().unwrap()).unwrap();
        write_configured_path(&config, &target).unwrap();
        let error = resolve_startup_paths(base).err().unwrap();
        assert_eq!(
            error.library_failure,
            Some(LibraryFailure::DirectoryUnavailable)
        );
        assert!(!database_path(&resolve_runtime_paths(base)).exists());
    }

    #[test]
    fn get_status_no_config_means_no_restart() {
        let tmp = TempDir::new().unwrap();
        let active = tmp.path().join("active");
        let config = tmp.path().join("data-path.json");
        let status = get_status(&active, &config).unwrap();
        assert!(!status.restart_required);
        assert!(status.configured_path.is_none());
    }

    #[test]
    fn get_status_matching_config_means_no_restart() {
        let tmp = TempDir::new().unwrap();
        let active = tmp.path().join("active");
        fs::create_dir_all(&active).unwrap();
        let config = tmp.path().join("data-path.json");
        write_configured_path(&config, &active).unwrap();
        let status = get_status(&active, &config).unwrap();
        assert!(!status.restart_required);
    }

    #[test]
    fn get_status_differing_config_requires_restart() {
        let tmp = TempDir::new().unwrap();
        let active = tmp.path().join("active");
        let configured = tmp.path().join("elsewhere");
        let config = tmp.path().join("data-path.json");
        write_configured_path(&config, &configured).unwrap();
        let status = get_status(&active, &config).unwrap();
        assert!(status.restart_required);
        assert_eq!(
            status.configured_path.as_deref(),
            Some(path_string(&configured).as_str())
        );
    }

    // --- preview_change (19.4) ---

    #[test]
    fn preview_empty_target_recommends_migrate() {
        let tmp = TempDir::new().unwrap();
        let active = tmp.path().join("active");
        let target = tmp.path().join("empty");
        let mut tokens = ConfirmTokenRegistry::default();
        let preview = preview(&active, &target, &mut tokens);
        assert!(!preview.exists);
        assert!(!preview.has_prompt_hub_data);
        assert!(!preview.is_current);
        assert_eq!(preview.recommended_action, "migrate");
        assert!(!preview.confirm_token.is_empty());
    }

    #[test]
    fn preview_target_with_data_recommends_switch() {
        let tmp = TempDir::new().unwrap();
        let active = tmp.path().join("active");
        let target = tmp.path().join("with-data");
        seed_data(&target);
        let mut tokens = ConfirmTokenRegistry::default();
        let preview = preview(&active, &target, &mut tokens);
        assert!(preview.exists);
        assert!(preview.has_prompt_hub_data);
        assert_eq!(preview.recommended_action, "switch");
        assert!(!preview.markers.is_empty());
    }

    #[test]
    fn preview_active_directory_is_current() {
        let tmp = TempDir::new().unwrap();
        let active = tmp.path().join("active");
        seed_data(&active);
        let mut tokens = ConfirmTokenRegistry::default();
        let preview = preview(&active, &active, &mut tokens);
        assert!(preview.is_current);
    }

    #[test]
    fn preview_does_not_modify_target_or_active() {
        let tmp = TempDir::new().unwrap();
        let active = tmp.path().join("active");
        seed_data(&active);
        let target = tmp.path().join("missing");
        let before_active = fs::read_dir(&active).unwrap().count();
        let mut tokens = ConfirmTokenRegistry::default();
        preview_change(&active, &target, &mut tokens).unwrap();
        // Target was not created.
        assert!(!target.exists());
        // Active is unchanged.
        assert_eq!(fs::read_dir(&active).unwrap().count(), before_active);
    }

    // --- apply_change (19.5, 19.10) ---

    #[test]
    fn apply_migrate_copies_data_and_writes_config() {
        let tmp = TempDir::new().unwrap();
        let active = tmp.path().join("active");
        seed_data(&active);
        let target = tmp.path().join("target");
        let config = tmp.path().join("data-path.json");
        let mut tokens = ConfirmTokenRegistry::default();
        let token = preview(&active, &target, &mut tokens).confirm_token;

        let result =
            apply_change(&active, &config, &target, "migrate", &token, &mut tokens).unwrap();
        assert!(result.restart_required);
        // Data was copied into the target.
        assert!(target.join("prompthub.db").is_file());
        // Active data is unchanged.
        assert!(active.join("prompthub.db").is_file());
        // Config now points at the target.
        assert_eq!(read_configured_path(&config).unwrap(), Some(target));
    }

    #[test]
    fn apply_switch_does_not_copy_but_writes_config() {
        let tmp = TempDir::new().unwrap();
        let active = tmp.path().join("active");
        seed_data(&active);
        let target = tmp.path().join("target");
        seed_data(&target);
        fs::write(active.join("source-only.txt"), b"SOURCE").unwrap();
        let config = tmp.path().join("data-path.json");
        let mut tokens = ConfirmTokenRegistry::default();
        let token = preview(&active, &target, &mut tokens).confirm_token;

        let result =
            apply_change(&active, &config, &target, "switch", &token, &mut tokens).unwrap();
        assert!(result.restart_required);
        // Existing target is adopted without copying source content.
        assert!(target.is_dir());
        assert!(target.join("prompthub.db").exists());
        assert!(!target.join("source-only.txt").exists());
        assert_eq!(read_configured_path(&config).unwrap(), Some(target));
    }

    #[test]
    fn apply_overwrite_replaces_target_data() {
        let tmp = TempDir::new().unwrap();
        let active = tmp.path().join("active");
        seed_data(&active);
        fs::write(active.join("marker-active.txt"), b"ACTIVE").unwrap();
        let target = tmp.path().join("target");
        seed_data(&target);
        fs::write(target.join("stale.txt"), b"OLD").unwrap();
        let config = tmp.path().join("data-path.json");
        let mut tokens = ConfirmTokenRegistry::default();
        let token = preview(&active, &target, &mut tokens).confirm_token;

        apply_change(&active, &config, &target, "overwrite", &token, &mut tokens).unwrap();
        // Target now mirrors the active data; the stale file is gone.
        assert!(target.join("marker-active.txt").is_file());
        assert!(!target.join("stale.txt").exists());
    }

    #[test]
    fn apply_invalid_action_is_validation_and_changes_nothing() {
        let tmp = TempDir::new().unwrap();
        let active = tmp.path().join("active");
        seed_data(&active);
        let target = tmp.path().join("target");
        let config = tmp.path().join("data-path.json");
        let mut tokens = ConfirmTokenRegistry::default();
        let token = preview(&active, &target, &mut tokens).confirm_token;

        let err =
            apply_change(&active, &config, &target, "delete", &token, &mut tokens).unwrap_err();
        assert_eq!(err.code_str(), "VALIDATION");
        // No target created, no config written, active untouched.
        assert!(!target.exists());
        assert!(!config.exists());
        assert!(active.join("prompthub.db").is_file());
    }

    #[test]
    fn apply_without_token_is_validation_and_does_not_move_data() {
        let tmp = TempDir::new().unwrap();
        let active = tmp.path().join("active");
        seed_data(&active);
        let target = tmp.path().join("target");
        let config = tmp.path().join("data-path.json");
        let mut tokens = ConfirmTokenRegistry::default();

        let err = apply_change(&active, &config, &target, "migrate", "", &mut tokens).unwrap_err();
        assert_eq!(err.code_str(), "VALIDATION");
        assert!(!target.exists());
        assert!(!config.exists());
        assert!(active.join("prompthub.db").is_file());
    }

    #[test]
    fn apply_with_wrong_token_is_validation_and_does_not_move_data() {
        let tmp = TempDir::new().unwrap();
        let active = tmp.path().join("active");
        seed_data(&active);
        let target = tmp.path().join("target");
        let config = tmp.path().join("data-path.json");
        let mut tokens = ConfirmTokenRegistry::default();
        let _issued = preview(&active, &target, &mut tokens).confirm_token;

        let err = apply_change(
            &active,
            &config,
            &target,
            "migrate",
            "not-the-issued-token",
            &mut tokens,
        )
        .unwrap_err();
        assert_eq!(err.code_str(), "VALIDATION");
        assert!(!target.exists());
        assert!(active.join("prompthub.db").is_file());
    }

    #[test]
    fn apply_with_reused_token_is_validation_and_does_not_move_data() {
        let tmp = TempDir::new().unwrap();
        let active = tmp.path().join("active");
        seed_data(&active);
        let target = tmp.path().join("target");
        let config = tmp.path().join("data-path.json");
        let mut tokens = ConfirmTokenRegistry::default();
        let token = preview(&active, &target, &mut tokens).confirm_token;
        apply_change(&active, &config, &target, "migrate", &token, &mut tokens).unwrap();
        fs::write(target.join("only-on-target.txt"), b"keep").unwrap();

        let err =
            apply_change(&active, &config, &target, "overwrite", &token, &mut tokens).unwrap_err();
        assert_eq!(err.code_str(), "VALIDATION");
        assert!(target.join("only-on-target.txt").is_file());
        assert!(active.join("prompthub.db").is_file());
    }

    // --- recovery (19.6, 19.7, 19.8) ---

    #[test]
    fn recovery_scan_finds_candidates_excluding_active() {
        let tmp = TempDir::new().unwrap();
        let active = tmp.path().join("active");
        seed_data(&active);
        let candidate = tmp.path().join("old-location");
        seed_data(&candidate);
        let empty = tmp.path().join("empty");
        fs::create_dir_all(&empty).unwrap();

        let sources =
            recovery_scan(&active, &[active.clone(), candidate.clone(), empty.clone()]).unwrap();
        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0].path, path_string(&candidate));
    }

    #[test]
    fn recovery_scan_returns_empty_when_nothing_recoverable() {
        let tmp = TempDir::new().unwrap();
        let active = tmp.path().join("active");
        let empty = tmp.path().join("empty");
        fs::create_dir_all(&empty).unwrap();
        let sources = recovery_scan(&active, &[empty]).unwrap();
        assert!(sources.is_empty());
    }

    #[test]
    fn recovery_preview_reports_contents_without_modifying() {
        let tmp = TempDir::new().unwrap();
        let source = tmp.path().join("source");
        seed_data(&source);
        let before = fs::read_dir(&source).unwrap().count();
        let mut tokens = ConfirmTokenRegistry::default();
        let preview = recovery_preview(&source, &mut tokens).unwrap();
        assert!(preview.exists);
        assert!(preview.has_prompt_hub_data);
        assert!(!preview.markers.is_empty());
        assert!(!preview.confirm_token.is_empty());
        assert_eq!(fs::read_dir(&source).unwrap().count(), before);
    }

    #[test]
    fn recovery_apply_recovers_into_active() {
        let tmp = TempDir::new().unwrap();
        let active = tmp.path().join("active");
        fs::create_dir_all(&active).unwrap();
        let source = tmp.path().join("source");
        seed_data(&source);
        fs::write(source.join("recovered.txt"), b"R").unwrap();
        let mut tokens = ConfirmTokenRegistry::default();
        let token = recovery_preview(&source, &mut tokens)
            .unwrap()
            .confirm_token;

        let result = recovery_apply(&active, &source, &token, &mut tokens).unwrap();
        assert!(result.restart_required);
        assert!(active.join("recovered.txt").is_file());
        assert!(active.join("prompthub.db").is_file());
        // Source is left intact.
        assert!(source.join("prompthub.db").is_file());
    }

    #[test]
    fn recovery_apply_rejects_empty_source() {
        let tmp = TempDir::new().unwrap();
        let active = tmp.path().join("active");
        seed_data(&active);
        let source = tmp.path().join("empty");
        fs::create_dir_all(&source).unwrap();
        let mut tokens = ConfirmTokenRegistry::default();
        let token = recovery_preview(&source, &mut tokens)
            .unwrap()
            .confirm_token;

        let err = recovery_apply(&active, &source, &token, &mut tokens).unwrap_err();
        assert_eq!(err.code_str(), "VALIDATION");
        // Active data unchanged.
        assert!(active.join("prompthub.db").is_file());
    }

    #[test]
    fn recovery_apply_without_token_does_not_move_data() {
        let tmp = TempDir::new().unwrap();
        let active = tmp.path().join("active");
        fs::create_dir_all(&active).unwrap();
        let source = tmp.path().join("source");
        seed_data(&source);
        let mut tokens = ConfirmTokenRegistry::default();

        let err = recovery_apply(&active, &source, "", &mut tokens).unwrap_err();
        assert_eq!(err.code_str(), "VALIDATION");
        assert!(!active.join("prompthub.db").exists());
    }

    #[test]
    fn recovery_apply_with_reused_token_does_not_move_data() {
        let tmp = TempDir::new().unwrap();
        let active = tmp.path().join("active");
        fs::create_dir_all(&active).unwrap();
        let source = tmp.path().join("source");
        seed_data(&source);
        fs::write(source.join("recovered.txt"), b"R").unwrap();
        let mut tokens = ConfirmTokenRegistry::default();
        let token = recovery_preview(&source, &mut tokens)
            .unwrap()
            .confirm_token;
        recovery_apply(&active, &source, &token, &mut tokens).unwrap();
        fs::write(active.join("only-on-active.txt"), b"keep").unwrap();

        let err = recovery_apply(&active, &source, &token, &mut tokens).unwrap_err();
        assert_eq!(err.code_str(), "VALIDATION");
        assert!(active.join("only-on-active.txt").is_file());
    }

    // --- runtime path allowlist ---

    #[test]
    fn existing_path_under_media_is_allowed() {
        let tmp = TempDir::new().unwrap();
        let paths = resolve_runtime_paths(tmp.path());
        ensure_directories(&paths).unwrap();
        let file = paths.media.join("photo.png");
        fs::write(&file, b"img").unwrap();
        let canonical = ensure_existing_under_runtime_paths(&file, &paths).unwrap();
        assert_eq!(canonical, file.canonicalize().unwrap());
    }

    #[test]
    fn existing_path_outside_runtime_roots_is_validation() {
        let tmp = TempDir::new().unwrap();
        let paths = resolve_runtime_paths(&tmp.path().join("app"));
        ensure_directories(&paths).unwrap();
        let outside = tmp.path().join("outside.txt");
        fs::write(&outside, b"x").unwrap();
        let err = ensure_existing_under_runtime_paths(&outside, &paths).unwrap_err();
        assert_eq!(err.code_str(), "VALIDATION");
    }

    #[test]
    fn missing_path_under_runtime_root_is_not_found() {
        let tmp = TempDir::new().unwrap();
        let paths = resolve_runtime_paths(tmp.path());
        ensure_directories(&paths).unwrap();
        let err = ensure_existing_under_runtime_paths(&paths.media.join("missing.png"), &paths)
            .unwrap_err();
        assert_eq!(err.code_str(), "NOT_FOUND");
    }

    #[test]
    fn destination_under_backup_is_allowed_when_file_is_absent() {
        let tmp = TempDir::new().unwrap();
        let paths = resolve_runtime_paths(tmp.path());
        ensure_directories(&paths).unwrap();
        let dest = paths.backup.join("bundle.prompthub");
        let resolved = ensure_destination_under_runtime_paths(&dest, &paths).unwrap();
        assert!(resolved.starts_with(paths.backup.canonicalize().unwrap()));
        assert!(!dest.exists());
    }

    #[test]
    fn destination_outside_runtime_roots_is_validation() {
        let tmp = TempDir::new().unwrap();
        let paths = resolve_runtime_paths(&tmp.path().join("app"));
        ensure_directories(&paths).unwrap();
        let dest = tmp.path().join("outside.prompthub");
        let err = ensure_destination_under_runtime_paths(&dest, &paths).unwrap_err();
        assert_eq!(err.code_str(), "VALIDATION");
        assert!(!dest.exists());
    }
    fn tree_bytes(dir: &Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
        fn collect(
            base: &Path,
            path: &Path,
            out: &mut std::collections::BTreeMap<PathBuf, Vec<u8>>,
        ) {
            for entry in fs::read_dir(path).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    collect(base, &path, out);
                } else {
                    out.insert(
                        path.strip_prefix(base).unwrap().to_owned(),
                        fs::read(path).unwrap(),
                    );
                }
            }
        }
        let mut out = std::collections::BTreeMap::new();
        collect(dir, dir, &mut out);
        out
    }

    #[test]
    fn snapshot_promotion_and_pointer_failures_restore_exact_target_and_pointer() {
        for step in [
            TransitionStep::Snapshot,
            TransitionStep::Promoted,
            TransitionStep::Publish,
        ] {
            let tmp = TempDir::new().unwrap();
            let source = tmp.path().join("source");
            let target = tmp.path().join("target");
            seed_data(&source);
            seed_data(&target);
            let config = target.join("data-path.json");
            write_configured_path(&config, &source).unwrap();
            fs::write(target.join("old.txt"), b"OLD").unwrap();
            fs::write(source.join("new.txt"), b"NEW").unwrap();
            let source_before = tree_bytes(&source);
            let target_before = tree_bytes(&target);
            let failure = apply_with_hook(&source, &config, &target, "overwrite", &mut |at| {
                if at == step {
                    Err(AppError::io("injected transition failure"))
                } else {
                    Ok(())
                }
            })
            .unwrap_err();
            assert!(!failure.rollback_failed);
            assert_eq!(tree_bytes(&source), source_before);
            assert_eq!(tree_bytes(&target), target_before);
            assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 2);
        }
    }

    #[test]
    fn failed_rollback_retains_exact_recovery_locations() {
        let tmp = TempDir::new().unwrap();
        let source = tmp.path().join("source");
        let target = tmp.path().join("target");
        seed_data(&source);
        seed_data(&target);
        fs::write(target.join("old.txt"), b"OLD").unwrap();
        let config = target.join("data-path.json");
        write_configured_path(&config, &source).unwrap();
        let pointer = fs::read(&config).unwrap();
        let failure = apply_with_hook(&source, &config, &target, "overwrite", &mut |step| {
            if [TransitionStep::Publish, TransitionStep::Rollback].contains(&step) {
                Err(AppError::io("injected"))
            } else {
                Ok(())
            }
        })
        .unwrap_err();
        assert!(failure.rollback_failed);
        assert_eq!(fs::read(&config).unwrap(), pointer);
        let backup = fs::read_dir(tmp.path())
            .unwrap()
            .filter_map(Result::ok)
            .find(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".prompthub-backup-")
            })
            .unwrap()
            .path();
        assert_eq!(fs::read(backup.join("old.txt")).unwrap(), b"OLD");
        assert!(failure
            .error
            .message
            .contains(&backup.display().to_string()));
    }

    #[test]
    fn pointer_replacement_is_complete_and_copied_pointer_never_becomes_authority() {
        let tmp = TempDir::new().unwrap();
        let base = tmp.path().join("app");
        let default = base.join("data");
        seed_data(&default);
        let config = bootstrap_config_path(&base);
        let first = tmp.path().join("first");
        let second = tmp.path().join("second");
        for (source, target, action) in [
            (&default, &first, "migrate"),
            (&first, &default, "overwrite"),
            (&default, &second, "migrate"),
            (&second, &default, "migrate"),
        ] {
            if source != &default {
                fs::write(source.join("data-path.json"), b"foreign pointer").unwrap();
            }
            apply_confirmed_change(source, &config, target, action).unwrap();
            assert_eq!(resolve_startup_paths(&base).unwrap().data, *target);
            assert!(!get_status(target, &config).unwrap().restart_required);
            assert_eq!(
                read_configured_path(&config).unwrap(),
                Some(target.to_path_buf())
            );
        }
    }

    #[test]
    fn topology_rejects_same_ancestor_descendant_and_alias_without_copying() {
        let tmp = TempDir::new().unwrap();
        let source = tmp.path().join("source");
        seed_data(&source);
        let before = tree_bytes(&source);
        let config = tmp.path().join("pointer.json");
        for target in [
            &source,
            tmp.path(),
            &source.join("nested"),
            &source.join("..").join("source"),
        ] {
            assert_eq!(
                apply_confirmed_change(&source, &config, target, "migrate")
                    .unwrap_err()
                    .error
                    .code_str(),
                "VALIDATION"
            );
        }
        assert_eq!(tree_bytes(&source), before);
        assert!(!config.exists());
    }

    #[test]
    fn switch_rejects_missing_foreign_corrupt_and_future_database_without_initialization() {
        for kind in ["missing", "foreign", "corrupt", "future"] {
            let tmp = TempDir::new().unwrap();
            let source = tmp.path().join("source");
            seed_data(&source);
            let target = tmp.path().join("target");
            fs::create_dir(&target).unwrap();
            let db = target.join(DATABASE_FILE_NAME);
            match kind {
                "foreign" => {
                    rusqlite::Connection::open(&db)
                        .unwrap()
                        .execute_batch("CREATE TABLE unrelated (id TEXT)")
                        .unwrap();
                }
                "corrupt" => fs::write(&db, b"not sqlite").unwrap(),
                "future" => {
                    seed_data(&target);
                    rusqlite::Connection::open(&db)
                        .unwrap()
                        .pragma_update(
                            None,
                            "user_version",
                            crate::storage::CURRENT_SCHEMA_VERSION + 1,
                        )
                        .unwrap();
                }
                _ => {}
            }
            let before = tree_bytes(&target);
            let config = tmp.path().join("pointer.json");
            assert!(apply_confirmed_change(&source, &config, &target, "switch").is_err());
            assert_eq!(tree_bytes(&target), before);
            assert!(!config.exists());
        }
    }

    #[test]
    fn recovery_and_backup_copy_never_replace_bootstrap_pointer() {
        let tmp = TempDir::new().unwrap();
        let active = tmp.path().join("active");
        let source = tmp.path().join("source");
        seed_data(&active);
        seed_data(&source);
        let config = active.join("data-path.json");
        write_configured_path(&config, &active).unwrap();
        let before = fs::read(&config).unwrap();
        fs::write(source.join("data-path.json"), b"stale").unwrap();
        replace_data_directory(&source, &active).unwrap();
        assert_eq!(fs::read(&config).unwrap(), before);
        let backup =
            crate::services::sync::backup_create(&active, &tmp.path().join("backup")).unwrap();
        let snapshot = tmp.path().join("backup").join(backup.id).join("data");
        assert!(!snapshot.join("data-path.json").exists());
        assert!(!snapshot.join("prompthub.db-wal").exists());
    }

    #[cfg(windows)]
    #[test]
    fn windows_junction_alias_cannot_replace_source() {
        let tmp = TempDir::new().unwrap();
        let source = tmp.path().join("source");
        seed_data(&source);
        let alias = tmp.path().join("alias");
        let result = std::process::Command::new("cmd")
            .args(["/D", "/C", "mklink", "/J"])
            .arg(&alias)
            .arg(&source)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "junction setup failed: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        let before = tree_bytes(&source);
        assert_eq!(
            apply_confirmed_change(
                &source,
                &tmp.path().join("config.json"),
                &alias,
                "overwrite"
            )
            .unwrap_err()
            .error
            .code_str(),
            "VALIDATION"
        );
        assert_eq!(tree_bytes(&source), before);
        fs::remove_dir(&alias).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn readonly_selected_database_is_rejected_before_pointer_publication() {
        let tmp = TempDir::new().unwrap();
        let source = tmp.path().join("source");
        let target = tmp.path().join("target");
        seed_data(&source);
        seed_data(&target);
        let config = tmp.path().join("pointer.json");
        write_configured_path(&config, &source).unwrap();
        let pointer = fs::read(&config).unwrap();
        let before = tree_bytes(&target);
        let db = target.join(DATABASE_FILE_NAME);
        let original_permissions = fs::metadata(&db).unwrap().permissions();
        let mut permissions = original_permissions.clone();
        permissions.set_readonly(true);
        fs::set_permissions(&db, permissions).unwrap();
        let result = apply_confirmed_change(&source, &config, &target, "switch");
        fs::set_permissions(&db, original_permissions).unwrap();
        assert_eq!(result.unwrap_err().error.code_str(), "IO");
        assert_eq!(tree_bytes(&target), before);
        assert_eq!(fs::read(&config).unwrap(), pointer);
    }
}
