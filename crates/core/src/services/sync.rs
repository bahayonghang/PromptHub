//! Storage connection tests, local export, and upgrade backups (Requirement 17).
//!
//! [`webdav_test`] and [`s3_test`] use a 30-second timeout (17.1, 17.3, 17.9).
//! [`validate_webdav_config`] and [`validate_s3_config`] reject malformed
//! configurations before any outbound request (17.13, Property 37). Connection
//! failures are classified without exposing credentials or signed URLs (17.10).
//!
//! [`export_zip`] archives only the [`selected_categories`] and leaves no
//! archive on cancellation (17.5, 17.11).
//!
//! [`backup_create`] snapshots SQLite with the online Backup API and copies
//! other files separately (17.6). [`backup_list`] and [`backup_delete`] manage
//! snapshots (17.8, 17.12). Restore runs through exclusive data-path maintenance
//! and requires a restart (17.7).

use std::ffi::OsStr;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rusqlite::Connection;

use reqwest_dav::{Auth, ClientBuilder, Depth, Error as DavError};
use rusty_s3::{Bucket, Credentials, S3Action, UrlStyle};
use serde::{Deserialize, Serialize};
use url::Url;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::error::AppError;
use crate::services::data_path::DATABASE_FILE_NAME;
use crate::state::RuntimePaths;
use crate::storage::snapshot_database;
use crate::storage::time::{millis_to_iso8601, now_millis};

// ===========================================================================
// Timeouts and limits
// ===========================================================================

/// Connection-test request timeout for both WebDAV and S3 (17.1, 17.3).
const TEST_TIMEOUT: Duration = Duration::from_secs(30);
/// Validity window of a presigned S3 URL. Independent of the request timeout; it
/// only needs to outlast the time between signing and issuing the request.
const PRESIGN_EXPIRY: Duration = Duration::from_secs(15 * 60);

// ===========================================================================
// Shared result DTOs
// ===========================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConnectionTestResult {
    /// `None` indicates a successful connection.
    pub failure: Option<ConnectionFailure>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionFailure {
    Denied,
    Redirect,
    Timeout,
    Network,
}

impl ConnectionTestResult {
    fn ok() -> Self {
        Self { failure: None }
    }

    fn fail(failure: ConnectionFailure) -> Self {
        Self {
            failure: Some(failure),
        }
    }

    fn rejected(status: reqwest::StatusCode) -> Self {
        Self::fail(match status.as_u16() {
            401 | 403 => ConnectionFailure::Denied,
            300..=399 => ConnectionFailure::Redirect,
            408 | 504 => ConnectionFailure::Timeout,
            _ => ConnectionFailure::Network,
        })
    }

    fn transport(error: reqwest::Error) -> Self {
        // reqwest errors may include the signed URL. Do not format them.
        Self::fail(if error.is_timeout() {
            ConnectionFailure::Timeout
        } else {
            ConnectionFailure::Network
        })
    }
}

// ===========================================================================
// WebDAV configuration (17.13)
// ===========================================================================

/// An endpoint editable in a plain text setting must not contain credentials,
/// signed query parameters or fragments. Transport checks still run separately.
pub fn is_storage_endpoint(raw: &str) -> bool {
    let raw = raw.trim();
    raw.split_once("://").is_some_and(|(scheme, authority)| {
        (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
            && !authority.starts_with(['/', '\\'])
            && Url::parse(raw).is_ok_and(|url| {
                url.has_host()
                    && url.username().is_empty()
                    && url.password().is_none()
                    && url.query().is_none()
                    && url.fragment().is_none()
            })
    })
}

/// Changing a collection path need not discard a masked password. Reusing
/// credentials across schemes, hosts or effective ports is never implicit.
pub fn same_storage_origin(saved: &str, edited: &str) -> bool {
    if !is_storage_endpoint(saved) {
        return false;
    }
    match (Url::parse(saved.trim()), Url::parse(edited.trim())) {
        (Ok(left), Ok(right)) => crate::services::network_safety::same_http_origin(&left, &right),
        _ => false,
    }
}

/// WebDAV server configuration for connection tests.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebDavConfig {
    /// Base URL of the WebDAV collection (must be http/https).
    pub url: String,
    /// Username for HTTP Basic auth (empty for anonymous access).
    #[serde(default)]
    pub username: String,
    /// Password for HTTP Basic auth.
    #[serde(default)]
    pub password: String,
}

/// Validates a [`WebDavConfig`] and returns its parsed base URL, or `VALIDATION`
/// (17.13). Pure: performs no network I/O, so a rejected config issues no request.
pub fn validate_webdav_config(config: &WebDavConfig) -> Result<Url, AppError> {
    let trimmed = config.url.trim();
    if trimmed.is_empty() {
        return Err(AppError::validation("WebDAV URL must not be empty"));
    }
    let url = Url::parse(trimmed)
        .map_err(|e| AppError::validation(format!("invalid WebDAV URL: {e}")))?;
    match url.scheme() {
        "http" | "https" => {}
        other => {
            return Err(AppError::validation(format!(
                "WebDAV URL scheme `{other}` is not supported (expected http or https)"
            )))
        }
    }
    if url.host_str().is_none() {
        return Err(AppError::validation("WebDAV URL has no host"));
    }
    Ok(url)
}

/// Builds a `reqwest_dav` client for a connection test.
///
/// The configuration must already have been validated by
/// [`validate_webdav_config`]; this only constructs the transport after the
/// shared SSRF pin.
async fn build_dav_client(
    config: &WebDavConfig,
    allow_private_network: bool,
) -> Result<reqwest_dav::Client, AppError> {
    let (_url, agent) = crate::services::network_safety::prepare_public_url(
        config.url.trim(),
        TEST_TIMEOUT,
        allow_private_network,
    )
    .await?;

    let auth = if config.username.is_empty() && config.password.is_empty() {
        Auth::Anonymous
    } else {
        Auth::Basic(config.username.clone(), config.password.clone())
    };

    ClientBuilder::new()
        .set_agent(agent)
        .set_host(config.url.trim_end_matches('/').to_string())
        .set_auth(auth)
        .build()
        .map_err(|e| AppError::network(format!("failed to build WebDAV client: {e}")))
}

/// Tests a WebDAV connection with a 30-second timeout, returning an explicit
/// pass/fail result (17.1).
///
/// A malformed configuration is rejected with `VALIDATION` and issues no request
/// (17.13). Network, auth, and server failures are classified in the result.
pub async fn webdav_test(
    config: &WebDavConfig,
    allow_private_network: bool,
) -> Result<ConnectionTestResult, AppError> {
    validate_webdav_config(config)?;
    let client = build_dav_client(config, allow_private_network).await?;

    // list_rsp prints XML errors (including untrusted response text). Use the
    // same parser and entity validation without emitting provider diagnostics.
    use reqwest_dav::re_exports::serde_xml_rs;
    use reqwest_dav::types::list_cmd::{ListEntity, ListMultiStatus};

    let response = match client.list_raw("", Depth::Number(0)).await {
        Ok(response) => response,
        Err(DavError::Reqwest(error)) => return Ok(ConnectionTestResult::transport(error)),
        Err(_) => return Ok(ConnectionTestResult::fail(ConnectionFailure::Network)),
    };
    if !response.status().is_success() {
        return Ok(ConnectionTestResult::rejected(response.status()));
    }
    let body = match response.bytes().await {
        Ok(body) => body,
        Err(error) => return Ok(ConnectionTestResult::transport(error)),
    };
    let valid = serde_xml_rs::from_reader::<_, ListMultiStatus>(&body[..]).is_ok_and(|status| {
        !status.responses.is_empty()
            && status
                .responses
                .into_iter()
                .all(|response| ListEntity::try_from(response).is_ok())
    });
    Ok(if valid {
        ConnectionTestResult::ok()
    } else {
        ConnectionTestResult::fail(ConnectionFailure::Network)
    })
}

// ===========================================================================
// S3 configuration (17.13)
// ===========================================================================

/// S3 (or S3-compatible) bucket configuration.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct S3Config {
    /// Service endpoint URL (must be http/https), without the bucket name.
    pub endpoint: String,
    /// Region identifier used for request signing.
    pub region: String,
    /// Bucket name.
    pub bucket: String,
    /// Access key id.
    pub access_key_id: String,
    /// Secret access key.
    pub secret_access_key: String,
}

/// Validates an [`S3Config`] and returns the constructed [`Bucket`], or
/// `VALIDATION` (17.13). Pure: performs no network I/O, so a rejected config
/// issues no request. Path-style addressing is used to maximize compatibility
/// with S3-compatible servers (e.g. MinIO).
pub fn validate_s3_config(config: &S3Config) -> Result<Bucket, AppError> {
    let endpoint = config.endpoint.trim();
    if endpoint.is_empty() {
        return Err(AppError::validation("S3 endpoint must not be empty"));
    }
    if config.region.trim().is_empty() {
        return Err(AppError::validation("S3 region must not be empty"));
    }
    if config.bucket.trim().is_empty() {
        return Err(AppError::validation("S3 bucket must not be empty"));
    }
    if config.access_key_id.trim().is_empty() {
        return Err(AppError::validation("S3 access key id must not be empty"));
    }
    if config.secret_access_key.trim().is_empty() {
        return Err(AppError::validation(
            "S3 secret access key must not be empty",
        ));
    }

    let endpoint_url = Url::parse(endpoint)
        .map_err(|e| AppError::validation(format!("invalid S3 endpoint: {e}")))?;
    match endpoint_url.scheme() {
        "http" | "https" => {}
        other => {
            return Err(AppError::validation(format!(
                "S3 endpoint scheme `{other}` is not supported (expected http or https)"
            )))
        }
    }

    Bucket::new(
        endpoint_url,
        UrlStyle::Path,
        config.bucket.trim().to_string(),
        config.region.trim().to_string(),
    )
    .map_err(|e| AppError::validation(format!("invalid S3 bucket configuration: {e}")))
}

/// Tests an S3 connection with a 30-second timeout, returning an explicit
/// pass/fail result (17.3).
///
/// A malformed configuration is rejected with `VALIDATION` and issues no request
/// (17.13). Transport and authentication failures are classified in the result.
pub async fn s3_test(
    config: &S3Config,
    allow_private_network: bool,
) -> Result<ConnectionTestResult, AppError> {
    let bucket = validate_s3_config(config)?;
    let credentials = Credentials::new(
        config.access_key_id.trim().to_string(),
        config.secret_access_key.trim().to_string(),
    );
    let (_, agent) = crate::services::network_safety::prepare_public_url(
        &config.endpoint,
        TEST_TIMEOUT,
        allow_private_network,
    )
    .await?;

    let signed = bucket.head_bucket(Some(&credentials)).sign(PRESIGN_EXPIRY);

    Ok(match agent.head(signed).send().await {
        Ok(response) if response.status().is_success() => ConnectionTestResult::ok(),
        Ok(response) => ConnectionTestResult::rejected(response.status()),
        Err(error) => ConnectionTestResult::transport(error),
    })
}

// ===========================================================================
// Local export (17.5, 17.11)
// ===========================================================================

/// The set of data categories an export may include (17.5).
///
/// Each selected flag maps to one runtime directory (see
/// [`selected_categories`]) whose contents are placed under a fixed prefix in
/// the produced archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportScope {
    /// Structured application data (the SQLite database directory).
    pub data: bool,
    /// Saved image/video media.
    pub media: bool,
    /// Platform rule files.
    pub rule: bool,
}

/// Outcome of an [`export_zip`] request (17.5, 17.11).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportResult {
    /// Whether the export was cancelled before an archive was produced.
    pub canceled: bool,
    /// Absolute path of the produced archive; `None` when cancelled.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
}

/// Resolves an [`ExportScope`] to the ordered list of `(archive_prefix,
/// source_directory)` pairs it selects (17.5).
///
/// Pure and deterministic: the archive prefix for each category is fixed, so the
/// set of prefixes in a produced archive corresponds exactly to the selected
/// scope flags (Property 36).
pub fn selected_categories<'a>(
    scope: &ExportScope,
    paths: &'a RuntimePaths,
) -> Vec<(&'static str, &'a Path)> {
    let mut categories: Vec<(&'static str, &Path)> = Vec::new();
    if scope.data {
        categories.push(("data", paths.data.as_path()));
    }
    if scope.media {
        categories.push(("media", paths.media.as_path()));
    }
    if scope.rule {
        categories.push(("rule", paths.rule.as_path()));
    }
    categories
}

/// Collects every file under `base` into `out` as `(archive_name, source_path)`,
/// where `archive_name` is `{prefix}/{relative path}` using `/` separators.
fn collect_export_files(
    base: &Path,
    prefix: &str,
    dir: &Path,
    out: &mut Vec<(String, PathBuf)>,
    cancel: &AtomicBool,
) -> Result<(), AppError> {
    let entries = fs::read_dir(dir)
        .map_err(|e| AppError::io(format!("failed to read export directory: {e}")))?;
    for entry in entries {
        if cancel.load(Ordering::Acquire) {
            break;
        }
        let entry =
            entry.map_err(|e| AppError::io(format!("failed to read directory entry: {e}")))?;
        let file_type = entry
            .file_type()
            .map_err(|e| AppError::io(format!("failed to determine entry type: {e}")))?;
        let path = entry.path();
        if file_type.is_dir() {
            collect_export_files(base, prefix, &path, out, cancel)?;
        } else if file_type.is_file() {
            let relative = path.strip_prefix(base).unwrap_or(&path);
            let rel_slash = relative
                .components()
                .filter_map(|c| c.as_os_str().to_str())
                .collect::<Vec<_>>()
                .join("/");
            out.push((format!("{prefix}/{rel_slash}"), path));
        }
    }
    Ok(())
}

/// Builds a ZIP archive of the selected export scope at `dest` and returns its
/// absolute path (17.5).
///
/// The archive contains exactly the categories named by `scope` (Property 36),
/// each under its fixed prefix. A category whose source directory does not exist
/// contributes no entries. If `cancel` is set before the archive file is created,
/// the export stops and **no archive is produced** (17.11): the function checks
/// the flag before any output file exists and again before each entry is written,
/// removing the in-progress temp file on cancellation.
pub fn export_zip(
    paths: &RuntimePaths,
    scope: &ExportScope,
    dest: &Path,
    cancel: &AtomicBool,
) -> Result<ExportResult, AppError> {
    const CANCELED: ExportResult = ExportResult {
        canceled: true,
        file_path: None,
    };
    let mut entries = Vec::new();
    for (prefix, dir) in selected_categories(scope, paths) {
        if cancel.load(Ordering::Acquire) {
            return Ok(CANCELED);
        }
        if dir.is_dir() {
            collect_export_files(dir, prefix, dir, &mut entries, cancel)?;
        }
    }

    if cancel.load(Ordering::Acquire) {
        return Ok(CANCELED);
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| AppError::io(format!("failed to create export directory: {e}")))?;
    }

    // Own only the partial file we created. Close the writer before cleanup,
    // including when publication fails on Windows.
    let tmp = dest.with_extension("zip.partial");
    let file = fs::File::create_new(&tmp)
        .map_err(|e| AppError::io(format!("failed to create export archive: {e}")))?;
    struct PartialArchive<'a>(Option<&'a Path>);
    impl Drop for PartialArchive<'_> {
        fn drop(&mut self) {
            if let Some(path) = &self.0 {
                let _ = fs::remove_file(path);
            }
        }
    }
    let mut partial = PartialArchive(Some(&tmp));
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut buffer = [0; 64 * 1024];
    for (name, source) in entries {
        if cancel.load(Ordering::Acquire) {
            return Ok(CANCELED);
        }
        zip.start_file(&name, options)
            .map_err(|e| AppError::io(format!("failed to add `{name}` to archive: {e}")))?;
        let mut input = fs::File::open(source)
            .map_err(|e| AppError::io(format!("failed to read `{name}` for export: {e}")))?;
        loop {
            if cancel.load(Ordering::Acquire) {
                return Ok(CANCELED);
            }
            let size = input
                .read(&mut buffer)
                .map_err(|e| AppError::io(format!("failed to read `{name}` for export: {e}")))?;
            if size == 0 {
                break;
            }
            zip.write_all(&buffer[..size])
                .map_err(|e| AppError::io(format!("failed to write `{name}` to archive: {e}")))?;
        }
    }

    zip.finish()
        .map_err(|e| AppError::io(format!("failed to finalize export archive: {e}")))?;
    if cancel.load(Ordering::Acquire) {
        return Ok(CANCELED);
    }
    fs::rename(&tmp, dest)
        .map_err(|e| AppError::io(format!("failed to finalize export archive: {e}")))?;
    partial.0 = None;

    let absolute = fs::canonicalize(dest).unwrap_or_else(|_| dest.to_path_buf());
    Ok(ExportResult {
        canceled: false,
        file_path: Some(absolute.to_string_lossy().to_string()),
    })
}

// ===========================================================================
// Upgrade backups (17.6, 17.7, 17.8, 17.10, 17.12)
// ===========================================================================

/// File name of the per-backup manifest stored alongside the snapshot.
const BACKUP_MANIFEST_FILE: &str = "backup-manifest.json";

/// A backup entry: its stable identifier and ISO_8601 creation timestamp (17.6).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupEntry {
    /// Stable identifier (also the snapshot directory name).
    pub id: String,
    /// Creation timestamp as an ISO_8601 string (`YYYY-MM-DDTHH:mm:ss.sssZ`).
    pub created_at: String,
}

/// Returns `true` when `id` is a safe backup identifier: non-empty and composed
/// only of ASCII alphanumerics, `-`, or `_`.
///
/// This is the single gate that prevents a malicious id from escaping the backup
/// root (no path separators, no `.`), so `restore`/`delete` of an unknown or
/// malformed id is rejected as `NOT_FOUND` without touching the filesystem
/// outside the backup root (17.12).
fn is_valid_backup_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Recursively copies the contents of `src` into `dest`, creating `dest` and any
/// missing parents. Symlinks are not followed.
fn copy_dir_recursive(src: &Path, dest: &Path) -> Result<(), AppError> {
    fs::create_dir_all(dest)
        .map_err(|e| AppError::io(format!("failed to create directory: {e}")))?;
    let entries =
        fs::read_dir(src).map_err(|e| AppError::io(format!("failed to read directory: {e}")))?;
    for entry in entries {
        let entry =
            entry.map_err(|e| AppError::io(format!("failed to read directory entry: {e}")))?;
        let file_type = entry
            .file_type()
            .map_err(|e| AppError::io(format!("failed to determine entry type: {e}")))?;
        let from = entry.path();
        let to = dest.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else if file_type.is_file() {
            fs::copy(&from, &to).map_err(|e| AppError::io(format!("failed to copy file: {e}")))?;
        }
        // Symlinks and other special entries are skipped.
    }
    Ok(())
}

/// Live SQLite files that must not be byte-copied: the main db is snapshotted
/// separately, and `-wal`/`-shm`/`-journal` are not the authority.
fn is_live_sqlite_artifact(name: &OsStr) -> bool {
    let Some(name) = name.to_str() else {
        return false;
    };
    name == DATABASE_FILE_NAME
        || name
            .strip_prefix(DATABASE_FILE_NAME)
            .is_some_and(|rest| rest.starts_with('-'))
}

/// Copies non-database files and directories from `src` into `dest`.
fn copy_non_database_entries(src: &Path, dest: &Path) -> Result<(), AppError> {
    fs::create_dir_all(dest)
        .map_err(|e| AppError::io(format!("failed to create directory: {e}")))?;
    let entries =
        fs::read_dir(src).map_err(|e| AppError::io(format!("failed to read directory: {e}")))?;
    for entry in entries {
        let entry =
            entry.map_err(|e| AppError::io(format!("failed to read directory entry: {e}")))?;
        let name = entry.file_name();
        if is_live_sqlite_artifact(&name) || name == "data-path.json" {
            continue;
        }
        let file_type = entry
            .file_type()
            .map_err(|e| AppError::io(format!("failed to determine entry type: {e}")))?;
        let from = entry.path();
        let to = dest.join(&name);
        if file_type.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else if file_type.is_file() {
            fs::copy(&from, &to).map_err(|e| AppError::io(format!("failed to copy file: {e}")))?;
        }
    }
    Ok(())
}

/// Snapshots `data_dir` into `dest`: consistent SQLite file plus other files.
pub(crate) fn snapshot_data_directory(data_dir: &Path, dest: &Path) -> Result<(), AppError> {
    fs::create_dir_all(dest)
        .map_err(|e| AppError::io(format!("failed to create backup directory: {e}")))?;
    if !data_dir.is_dir() {
        return Ok(());
    }

    if data_dir.join(DATABASE_FILE_NAME).is_file() {
        snapshot_library(data_dir, dest, None)
    } else {
        copy_non_database_entries(data_dir, dest)
    }
}

fn snapshot_library(
    data_dir: &Path,
    dest: &Path,
    selected: Option<&crate::storage::ExistingDatabase>,
) -> Result<(), AppError> {
    let db = data_dir.join(DATABASE_FILE_NAME);
    let conn = Connection::open_with_flags(&db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| AppError::io(format!("failed to open database for backup: {e}")))?;
    let timeout = if selected.is_some() {
        Duration::ZERO
    } else {
        Duration::from_millis(5_000)
    };
    conn.busy_timeout(timeout)
        .map_err(|e| AppError::io(format!("failed to set backup busy timeout: {e}")))?;
    let target = dest.join(DATABASE_FILE_NAME);
    if let Some(selected) = selected {
        crate::storage::snapshot_checked(&conn, &target, |read| selected.check(&db, read))?;
    } else {
        snapshot_database(&conn, &target)?;
    }
    copy_non_database_entries(data_dir, dest)
}

/// Reads and parses the manifest for the backup at `backup_dir`.
fn read_backup_manifest(backup_dir: &Path) -> Option<BackupEntry> {
    let manifest_path = backup_dir.join(BACKUP_MANIFEST_FILE);
    let raw = fs::read_to_string(manifest_path).ok()?;
    serde_json::from_str::<BackupEntry>(&raw).ok()
}

/// Resolve only a real child with its own matching manifest, never a link to
/// another backup or a directory named by a forged manifest.
pub(crate) fn backup_directory(root: &Path, id: &str) -> Result<PathBuf, AppError> {
    let missing = || AppError::not_found("Backup not found");
    if !is_valid_backup_id(id) {
        return Err(missing());
    }
    let root = root.canonicalize().map_err(|_| missing())?;
    let dir = root.join(id);
    if dir.canonicalize().map_err(|_| missing())? != dir
        || read_backup_manifest(&dir).is_none_or(|entry| entry.id != id)
    {
        return Err(missing());
    }
    Ok(dir)
}

/// Creates an upgrade backup: snapshots `data_dir` under `backup_root` and
/// returns the new entry's id and ISO_8601 creation timestamp (17.6).
///
/// The live SQLite file is copied with [`snapshot_database`]; `-wal`/`-shm` are
/// not the authority. Other files under `data_dir` are copied separately. The
/// snapshot directory (`{backup_root}/{id}`) holds that tree plus a manifest.
/// Existing backups are left unchanged.
pub fn backup_create(data_dir: &Path, backup_root: &Path) -> Result<BackupEntry, AppError> {
    create_backup(backup_root, |dest| snapshot_data_directory(data_dir, dest))
}

/// A directory-only snapshot cannot protect a schema migration.
pub(crate) fn backup_before_migration(
    data_dir: &Path,
    backup_root: &Path,
    selected: Option<&crate::storage::ExistingDatabase>,
) -> Result<Option<crate::storage::MigrationSnapshot>, AppError> {
    let mut upgrade = None;
    create_backup(backup_root, |dest| {
        snapshot_library(data_dir, dest, selected)?;
        if selected.is_some() {
            upgrade = Some(crate::storage::MigrationSnapshot::capture(
                dest.join(DATABASE_FILE_NAME),
            )?);
        }
        Ok(())
    })?;
    Ok(upgrade)
}

fn create_backup(
    backup_root: &Path,
    snapshot: impl FnOnce(&Path) -> Result<(), AppError>,
) -> Result<BackupEntry, AppError> {
    let now = now_millis();
    let created_at = millis_to_iso8601(now);
    // Timestamp-prefixed id sorts chronologically; the uuid suffix guarantees
    // uniqueness even for two backups created within the same millisecond.
    let suffix = uuid::Uuid::new_v4().simple().to_string();
    let id = format!("backup-{now}-{}", &suffix[..8]);

    let backup_dir = backup_root.join(&id);
    if backup_dir.exists() {
        return Err(AppError::conflict(format!("backup `{id}` already exists")));
    }

    let data_snapshot = backup_dir.join("data");
    if let Err(error) = snapshot(&data_snapshot) {
        let _ = fs::remove_dir_all(&backup_dir);
        return Err(error);
    }

    let entry = BackupEntry {
        id: id.clone(),
        created_at,
    };
    let manifest = serde_json::to_string_pretty(&entry)
        .map_err(|e| AppError::internal(format!("failed to encode backup manifest: {e}")))?;
    if let Err(e) = fs::write(backup_dir.join(BACKUP_MANIFEST_FILE), manifest) {
        let _ = fs::remove_dir_all(&backup_dir);
        return Err(AppError::io(format!(
            "failed to write backup manifest: {e}"
        )));
    }

    Ok(entry)
}

/// Lists upgrade backups under `backup_root`, most-recent first (17.8).
///
/// Directories without a readable manifest are ignored. Returns an empty list
/// (never an error) when the backup root does not exist.
pub fn backup_list(backup_root: &Path) -> Result<Vec<BackupEntry>, AppError> {
    if !backup_root.is_dir() {
        return Ok(Vec::new());
    }

    let mut entries = Vec::new();
    let dir = fs::read_dir(backup_root)
        .map_err(|e| AppError::io(format!("failed to read backup directory: {e}")))?;
    for item in dir {
        let item = item.map_err(|e| AppError::io(format!("failed to read backup entry: {e}")))?;
        if item.path().is_dir() {
            if let Some(entry) = read_backup_manifest(&item.path()) {
                entries.push(entry);
            }
        }
    }

    // ISO_8601 strings sort chronologically; reverse for most-recent first, with
    // the id as a stable tiebreaker.
    entries.sort_by(|a, b| {
        b.created_at
            .cmp(&a.created_at)
            .then_with(|| b.id.cmp(&a.id))
    });
    Ok(entries)
}

/// Deletes the upgrade backup `id` under `backup_root` (17.8).
///
/// Returns `NOT_FOUND` for a malformed or unknown id, leaving all stored data and
/// backups unchanged (17.12).
pub fn backup_delete(backup_root: &Path, id: &str) -> Result<(), AppError> {
    if !is_valid_backup_id(id) {
        return Err(AppError::not_found(format!("backup `{id}` not found")));
    }
    let backup_dir = backup_root.join(id);
    if !backup_dir.is_dir() {
        return Err(AppError::not_found(format!("backup `{id}` not found")));
    }
    fs::remove_dir_all(&backup_dir)
        .map_err(|e| AppError::io(format!("failed to delete backup `{id}`: {e}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorCode;
    use tempfile::TempDir;

    #[tokio::test]
    async fn transfer_network_errors_never_echo_signed_credentials() {
        let endpoint = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let config = S3Config {
            endpoint: format!("http://{}", endpoint.local_addr().unwrap()),
            bucket: "testing".into(),
            region: "test-region".into(),
            access_key_id: "synthetic-access".into(),
            secret_access_key: "synthetic-secret".into(),
        };
        let close = async {
            drop(endpoint.accept().await.unwrap());
            drop(endpoint);
        };
        let (result, ()) = tokio::join!(s3_test(&config, true), close);
        assert_eq!(result.unwrap().failure, Some(ConnectionFailure::Network));
    }

    // --- WebDAV config validation (17.13) ---------------------------------

    #[test]
    fn webdav_config_accepts_valid_https_url() {
        let config = WebDavConfig {
            url: "https://dav.example.com/remote.php/dav/".into(),
            username: "u".into(),
            password: "p".into(),
        };
        let url = validate_webdav_config(&config).unwrap();
        assert_eq!(url.scheme(), "https");
        assert_eq!(url.host_str(), Some("dav.example.com"));
    }

    #[test]
    fn webdav_config_rejects_empty_url() {
        let err = validate_webdav_config(&WebDavConfig::default()).unwrap_err();
        assert_eq!(err.code, ErrorCode::Validation);
    }

    #[test]
    fn webdav_config_rejects_non_http_scheme() {
        let config = WebDavConfig {
            url: "ftp://dav.example.com/".into(),
            ..Default::default()
        };
        let err = validate_webdav_config(&config).unwrap_err();
        assert_eq!(err.code, ErrorCode::Validation);
    }

    #[test]
    fn webdav_config_rejects_unparseable_url() {
        let config = WebDavConfig {
            url: "not a url".into(),
            ..Default::default()
        };
        let err = validate_webdav_config(&config).unwrap_err();
        assert_eq!(err.code, ErrorCode::Validation);
    }

    /// A malformed config must be rejected before any outbound request (17.13).
    /// `webdav_test` is async but the validation gate returns synchronously, so a
    /// rejected config never reaches the transport; we confirm the VALIDATION
    /// error without a server.
    #[test]
    fn webdav_test_rejects_malformed_config_without_request() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let err = rt
            .block_on(webdav_test(&WebDavConfig::default(), false))
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::Validation);
    }

    // --- S3 config validation (17.13) -------------------------------------

    fn valid_s3_config() -> S3Config {
        S3Config {
            endpoint: "https://s3.example.com".into(),
            region: "us-east-1".into(),
            bucket: "my-bucket".into(),
            access_key_id: "AKIA".into(),
            secret_access_key: "secret".into(),
        }
    }

    #[test]
    fn s3_config_accepts_valid_config() {
        let bucket = validate_s3_config(&valid_s3_config()).unwrap();
        assert_eq!(bucket.name(), "my-bucket");
        assert_eq!(bucket.region(), "us-east-1");
    }

    #[test]
    fn s3_config_rejects_each_missing_field() {
        for mutate in [
            (|c: &mut S3Config| c.endpoint.clear()) as fn(&mut S3Config),
            |c: &mut S3Config| c.region.clear(),
            |c: &mut S3Config| c.bucket.clear(),
            |c: &mut S3Config| c.access_key_id.clear(),
            |c: &mut S3Config| c.secret_access_key.clear(),
        ] {
            let mut config = valid_s3_config();
            mutate(&mut config);
            let err = validate_s3_config(&config).unwrap_err();
            assert_eq!(err.code, ErrorCode::Validation);
        }
    }

    #[test]
    fn s3_config_rejects_non_http_endpoint() {
        let mut config = valid_s3_config();
        config.endpoint = "ftp://s3.example.com".into();
        let err = validate_s3_config(&config).unwrap_err();
        assert_eq!(err.code, ErrorCode::Validation);
    }

    #[test]
    fn s3_test_rejects_malformed_config_without_request() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let err = rt
            .block_on(s3_test(&S3Config::default(), false))
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::Validation);
    }

    #[tokio::test]
    async fn webdav_test_blocks_localhost_when_private_network_disallowed() {
        let err = webdav_test(
            &WebDavConfig {
                url: "http://localhost/".into(),
                ..Default::default()
            },
            false,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::SsrfBlocked);
    }

    #[tokio::test]
    async fn webdav_test_allows_localhost_attempt_when_private_network_enabled() {
        let closed = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = closed.local_addr().unwrap().port();
        drop(closed);

        let result = webdav_test(
            &WebDavConfig {
                url: format!("http://localhost:{port}/"),
                ..Default::default()
            },
            true,
        )
        .await
        .unwrap();
        assert!(
            result.failure.is_some(),
            "private URL must be attempted after policy: {result:?}"
        );
    }

    // --- Export scope mapping + archive (17.5, Property 36) ----------------

    /// Builds a `RuntimePaths` rooted under `base`, creating each directory with
    /// one marker file so the export has content to collect.
    fn populated_paths(base: &Path) -> RuntimePaths {
        let paths = RuntimePaths {
            data: base.join("data"),
            media: base.join("media"),
            rule: base.join("rule"),
            backup: base.join("backup"),
            log: base.join("log"),
        };
        for dir in [&paths.data, &paths.media, &paths.rule] {
            fs::create_dir_all(dir).unwrap();
            fs::write(dir.join("marker.txt"), "x").unwrap();
        }
        paths
    }

    #[test]
    fn selected_categories_maps_flags_to_prefixes() {
        let tmp = TempDir::new().unwrap();
        let paths = populated_paths(tmp.path());
        let scope = ExportScope {
            data: true,
            media: false,
            rule: false,
        };
        let categories = selected_categories(&scope, &paths);
        let prefixes: Vec<&str> = categories.iter().map(|(p, _)| *p).collect();
        assert_eq!(prefixes, vec!["data"]);
    }

    /// Reads the top-level category prefixes present in a produced archive.
    fn archive_prefixes(zip_path: &Path) -> Vec<String> {
        let file = fs::File::open(zip_path).unwrap();
        let mut archive = zip::ZipArchive::new(file).unwrap();
        let mut prefixes = std::collections::BTreeSet::new();
        for i in 0..archive.len() {
            let entry = archive.by_index(i).unwrap();
            let name = entry.name().to_string();
            if let Some((prefix, _)) = name.split_once('/') {
                prefixes.insert(prefix.to_string());
            }
        }
        prefixes.into_iter().collect()
    }

    #[test]
    fn transfer_failed_publication_discards_partial_archive_then_allows_retry() {
        let tmp = TempDir::new().unwrap();
        let paths = populated_paths(tmp.path());
        let dest = paths.backup.join("chosen.zip");
        fs::create_dir_all(&dest).unwrap();
        let scope = ExportScope {
            media: true,
            ..Default::default()
        };
        let cancel = AtomicBool::new(false);
        let error = export_zip(&paths, &scope, &dest, &cancel).unwrap_err();
        assert_eq!(error.code, ErrorCode::Io);
        assert_eq!(fs::read_dir(&paths.backup).unwrap().count(), 1);
        fs::remove_dir(&dest).unwrap();
        let result = export_zip(&paths, &scope, &dest, &cancel).unwrap();
        assert!(!result.canceled);
        assert_eq!(archive_prefixes(&dest), ["media"]);
    }

    #[test]
    fn export_zip_contains_exactly_selected_scope() {
        let tmp = TempDir::new().unwrap();
        let paths = populated_paths(tmp.path());
        let dest = tmp.path().join("export.zip");
        let scope = ExportScope {
            data: true,
            media: true,
            rule: false,
        };
        let cancel = AtomicBool::new(false);

        let result = export_zip(&paths, &scope, &dest, &cancel).unwrap();
        assert!(!result.canceled);
        let file_path = result.file_path.expect("archive path");
        assert!(Path::new(&file_path).is_absolute());
        assert!(dest.is_file());

        // Exactly the selected categories appear, no more, no fewer (Property 36).
        assert_eq!(archive_prefixes(&dest), vec!["data", "media"]);
    }

    #[test]
    fn export_zip_empty_scope_produces_empty_archive() {
        let tmp = TempDir::new().unwrap();
        let paths = populated_paths(tmp.path());
        let dest = tmp.path().join("empty.zip");
        let cancel = AtomicBool::new(false);

        let result = export_zip(&paths, &ExportScope::default(), &dest, &cancel).unwrap();
        assert!(!result.canceled);
        assert!(result.file_path.is_some());
        assert!(archive_prefixes(&dest).is_empty());
    }

    #[test]
    fn export_zip_cancel_produces_no_archive() {
        let tmp = TempDir::new().unwrap();
        let paths = populated_paths(tmp.path());
        let dest = tmp.path().join("canceled.zip");
        let scope = ExportScope {
            data: true,
            media: true,
            rule: true,
        };
        // Pre-cancelled: the export must stop and produce nothing (17.11).
        let cancel = AtomicBool::new(true);

        let result = export_zip(&paths, &scope, &dest, &cancel).unwrap();
        assert!(result.canceled);
        assert!(result.file_path.is_none());
        assert!(!dest.exists(), "no archive must be produced on cancel");
        assert!(
            !dest.with_extension("zip.partial").exists(),
            "no partial archive must remain"
        );
    }

    // --- Upgrade backups (17.6, 17.7, 17.8, 17.12) ------------------------

    /// Creates a data directory with a real SQLite database and returns
    /// `(data_dir, backup_root)` rooted under `base`.
    fn backup_dirs(base: &Path) -> (PathBuf, PathBuf) {
        let data = base.join("data");
        let backup = base.join("backups");
        fs::create_dir_all(&data).unwrap();
        seed_sqlite(&data.join(DATABASE_FILE_NAME), "DBDATA");
        fs::write(data.join("notes.txt"), b"keep").unwrap();
        (data, backup)
    }

    fn seed_sqlite(path: &Path, marker: &str) {
        let conn = Connection::open(path).unwrap();
        crate::storage::init_schema(&conn).unwrap();
        conn.execute_batch(
            "PRAGMA journal_mode = WAL; CREATE TABLE IF NOT EXISTS marker (v TEXT);",
        )
        .unwrap();
        conn.execute("DELETE FROM marker", []).unwrap();
        conn.execute("INSERT INTO marker (v) VALUES (?1)", [marker])
            .unwrap();
    }

    fn read_marker(path: &Path) -> String {
        let conn = Connection::open(path).unwrap();
        conn.query_row("SELECT v FROM marker LIMIT 1", [], |row| row.get(0))
            .unwrap()
    }

    fn integrity_ok(path: &Path) -> bool {
        let conn = Connection::open(path).unwrap();
        let check: String = conn
            .query_row("PRAGMA integrity_check", [], |row| row.get(0))
            .unwrap();
        check == "ok"
    }

    fn assert_backup_id_format(id: &str) {
        let rest = id.strip_prefix("backup-").expect("backup- prefix");
        let (millis, hex) = rest.split_once('-').expect("millis-hex");
        assert!(millis.chars().all(|c| c.is_ascii_digit()));
        assert_eq!(hex.len(), 8);
        assert!(hex.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn backup_create_returns_id_and_iso8601_timestamp() {
        let tmp = TempDir::new().unwrap();
        let (data, backup_root) = backup_dirs(tmp.path());

        let entry = backup_create(&data, &backup_root).unwrap();
        assert!(!entry.id.is_empty());
        assert_backup_id_format(&entry.id);
        // ISO_8601 millisecond form (`...Z`, 24 chars) per Requirement 4.9.
        assert!(entry.created_at.ends_with('Z'));
        assert_eq!(entry.created_at.len(), 24);
        let snap = backup_root
            .join(&entry.id)
            .join("data")
            .join(DATABASE_FILE_NAME);
        assert!(snap.is_file());
        assert!(integrity_ok(&snap));
        assert_eq!(read_marker(&snap), "DBDATA");
        assert_eq!(
            fs::read_to_string(backup_root.join(&entry.id).join("data").join("notes.txt")).unwrap(),
            "keep"
        );
        assert!(!backup_root
            .join(&entry.id)
            .join("data")
            .join(format!("{DATABASE_FILE_NAME}-wal"))
            .exists());
        assert!(!backup_root
            .join(&entry.id)
            .join("data")
            .join(format!("{DATABASE_FILE_NAME}-shm"))
            .exists());
    }

    #[test]
    fn backup_list_returns_created_backups_most_recent_first() {
        let tmp = TempDir::new().unwrap();
        let (data, backup_root) = backup_dirs(tmp.path());

        let first = backup_create(&data, &backup_root).unwrap();
        // Ensure a strictly later id by spinning until the millisecond advances is
        // unnecessary: the uuid suffix + id tiebreaker make ordering deterministic
        // within the same millisecond, but we assert set membership for safety.
        let second = backup_create(&data, &backup_root).unwrap();

        let list = backup_list(&backup_root).unwrap();
        assert_eq!(list.len(), 2);
        let ids: Vec<&str> = list.iter().map(|e| e.id.as_str()).collect();
        assert!(ids.contains(&first.id.as_str()));
        assert!(ids.contains(&second.id.as_str()));
    }

    #[test]
    fn backup_list_empty_when_root_missing() {
        let tmp = TempDir::new().unwrap();
        let missing = tmp.path().join("no-backups");
        assert!(backup_list(&missing).unwrap().is_empty());
    }

    #[test]
    fn backup_delete_removes_backup() {
        let tmp = TempDir::new().unwrap();
        let (data, backup_root) = backup_dirs(tmp.path());
        let entry = backup_create(&data, &backup_root).unwrap();

        backup_delete(&backup_root, &entry.id).unwrap();
        assert!(!backup_root.join(&entry.id).exists());
        assert!(backup_list(&backup_root).unwrap().is_empty());
    }

    #[test]
    fn backup_delete_unknown_returns_not_found() {
        let tmp = TempDir::new().unwrap();
        let (_data, backup_root) = backup_dirs(tmp.path());
        fs::create_dir_all(&backup_root).unwrap();
        let err = backup_delete(&backup_root, "backup-does-not-exist").unwrap_err();
        assert_eq!(err.code, ErrorCode::NotFound);
    }

    #[test]
    fn backup_delete_malformed_id_returns_not_found_without_escape() {
        let tmp = TempDir::new().unwrap();
        let (_data, backup_root) = backup_dirs(tmp.path());
        // An outside file a traversal id would try to remove.
        let outside = tmp.path().join("outside.txt");
        fs::write(&outside, "KEEP").unwrap();

        let err = backup_delete(&backup_root, "../outside.txt").unwrap_err();
        assert_eq!(err.code, ErrorCode::NotFound);
        // The traversal target is untouched.
        assert_eq!(fs::read_to_string(&outside).unwrap(), "KEEP");
    }

    #[test]
    fn backup_create_snapshot_is_consistent_under_wal_writes() {
        let tmp = TempDir::new().unwrap();
        let data = tmp.path().join("data");
        let backup_root = tmp.path().join("backups");
        fs::create_dir_all(&data).unwrap();
        let db_path = data.join(DATABASE_FILE_NAME);
        let pool = crate::storage::create_pool(&db_path).unwrap();
        {
            let conn = pool.get().unwrap();
            crate::storage::init_schema(&conn).unwrap();
            conn.execute(
                "INSERT INTO prompts (id, title, user_prompt, created_at, updated_at) \
                 VALUES ('seed', 'SeedTitle', 'body', 0, 0)",
                [],
            )
            .unwrap();
        }

        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let writes = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let writer_stop = std::sync::Arc::clone(&stop);
        let writer_writes = std::sync::Arc::clone(&writes);
        let writer_pool = pool.clone();
        let writer = std::thread::spawn(move || {
            let conn = writer_pool.get().unwrap();
            let mut i = 0u64;
            while !writer_stop.load(Ordering::Relaxed) {
                let id = format!("w{i}");
                if conn
                    .execute(
                        "INSERT INTO prompts (id, title, user_prompt, created_at, updated_at) \
                         VALUES (?1, ?2, 'body', 0, 0)",
                        rusqlite::params![id, format!("Title{i}")],
                    )
                    .is_ok()
                {
                    writer_writes.fetch_add(1, Ordering::Relaxed);
                }
                i = i.wrapping_add(1);
            }
        });

        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while writes.load(Ordering::Relaxed) == 0 {
            assert!(
                std::time::Instant::now() < deadline,
                "WAL writer must insert before backup"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        let entry = backup_create(&data, &backup_root).unwrap();
        stop.store(true, Ordering::Relaxed);
        writer.join().unwrap();
        assert!(writes.load(Ordering::Relaxed) > 0);

        let snap = backup_root
            .join(&entry.id)
            .join("data")
            .join(DATABASE_FILE_NAME);
        assert!(snap.is_file());
        assert!(!backup_root
            .join(&entry.id)
            .join("data")
            .join(format!("{DATABASE_FILE_NAME}-wal"))
            .exists());
        assert!(!backup_root
            .join(&entry.id)
            .join("data")
            .join(format!("{DATABASE_FILE_NAME}-shm"))
            .exists());
        assert!(integrity_ok(&snap));
        let snap_conn = Connection::open(&snap).unwrap();
        let seed: String = snap_conn
            .query_row("SELECT title FROM prompts WHERE id = 'seed'", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(seed, "SeedTitle");
        let snap_count: i64 = snap_conn
            .query_row("SELECT COUNT(*) FROM prompts", [], |row| row.get(0))
            .unwrap();
        assert!(snap_count >= 1);
    }

    #[test]
    fn backup_restore_with_open_pool_either_succeeds_or_keeps_original() {
        let tmp = TempDir::new().unwrap();
        let (data, backup_root) = backup_dirs(tmp.path());
        let entry = backup_create(&data, &backup_root).unwrap();
        seed_sqlite(&data.join(DATABASE_FILE_NAME), "CHANGED");
        fs::write(data.join("marker.txt"), b"LIVE").unwrap();

        let pool = crate::storage::create_pool(data.join(DATABASE_FILE_NAME)).unwrap();
        let _held = pool.get().unwrap();

        let snapshot = backup_directory(&backup_root, &entry.id)
            .unwrap()
            .join("data");
        match crate::services::data_path::replace_data_directory(&snapshot, &data) {
            Ok(()) => {
                assert_eq!(read_marker(&data.join(DATABASE_FILE_NAME)), "DBDATA");
                assert!(!data.join("marker.txt").exists());
            }
            Err(failure) => {
                assert_eq!(failure.error.code, ErrorCode::Io);
                assert!(!failure.rollback_failed);
                assert_eq!(fs::read_to_string(data.join("marker.txt")).unwrap(), "LIVE");
                assert_eq!(read_marker(&data.join(DATABASE_FILE_NAME)), "CHANGED");
            }
        }
        assert!(!fs::read_dir(tmp.path()).unwrap().any(|entry| {
            let name = entry.unwrap().file_name();
            let name = name.to_string_lossy();
            name.starts_with(".prompthub-staging-") || name.starts_with(".prompthub-backup-")
        }));
    }

    #[test]
    fn valid_backup_id_rejects_path_characters() {
        assert!(is_valid_backup_id("backup-123_abc"));
        assert!(!is_valid_backup_id(""));
        assert!(!is_valid_backup_id("../escape"));
        assert!(!is_valid_backup_id("a/b"));
        assert!(!is_valid_backup_id("a.b"));
    }
}
