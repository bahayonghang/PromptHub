//! Consistent SQLite file snapshots via the online Backup API.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::backup::{Backup, StepResult};
use rusqlite::Connection;
use sha2::{Digest, Sha256};

use crate::error::AppError;

fn sqlite_sidecar_path(dest: &Path, suffix: &str) -> PathBuf {
    let mut path = dest.as_os_str().to_os_string();
    path.push(suffix);
    PathBuf::from(path)
}

fn remove_snapshot_sidecars(dest: &Path) -> Result<(), AppError> {
    for suffix in ["-wal", "-shm", "-journal"] {
        let extra = sqlite_sidecar_path(dest, suffix);
        match fs::remove_file(&extra) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                return Err(AppError::io(format!(
                    "failed to remove snapshot sidecar `{}`: {e}",
                    extra.display()
                )));
            }
        }
    }
    Ok(())
}

/// Writes a consistent standalone copy of `conn`'s main database to `dest`.
///
/// Uses SQLite's online Backup API so a live WAL database can be snapshotted
/// without copying `-wal`/`-shm` as the authority. Concurrent writers may
/// proceed between backup steps. The destination is finalized as a
/// single-file (`journal_mode=DELETE`) database.
pub fn snapshot_database(conn: &Connection, dest: &Path) -> Result<(), AppError> {
    snapshot_with(conn, dest, true, |source| {
        source
            .query_row("SELECT count(*) FROM sqlite_schema", [], |_| Ok(()))
            .map_err(|e| AppError::io(format!("failed to pin snapshot read: {e}")))
    })
}

/// The source check must read from the database to pin the exact snapshot
/// used by Backup. For a live upgrade this reads the validated schema version.
pub(crate) fn snapshot_checked(
    conn: &Connection,
    dest: &Path,
    pin_source: impl FnOnce(&Connection) -> Result<(), AppError>,
) -> Result<(), AppError> {
    snapshot_with(conn, dest, false, pin_source)
}

fn snapshot_with(
    conn: &Connection,
    dest: &Path,
    allow_busy_retry: bool,
    pin_source: impl FnOnce(&Connection) -> Result<(), AppError>,
) -> Result<(), AppError> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| AppError::io(format!("failed to create snapshot directory: {e}")))?;
    }
    if dest.exists() {
        fs::remove_file(dest)
            .map_err(|e| AppError::io(format!("failed to replace existing snapshot: {e}")))?;
    }

    let mut dst = Connection::open(dest)
        .map_err(|e| AppError::io(format!("failed to open snapshot destination: {e}")))?;
    {
        // Without a pinned read, each intervening WAL commit restarts the next
        // backup step at page one. BEGIN DEFERRED alone does not acquire a read.
        let source = conn
            .unchecked_transaction()
            .map_err(|e| AppError::io(format!("failed to start snapshot read: {e}")))?;
        pin_source(&source)?;
        copy_snapshot(&source, &mut dst, allow_busy_retry)?;
    }
    finish_snapshot(dst, dest)
}

fn copy_snapshot(
    source: &Connection,
    dst: &mut Connection,
    allow_busy_retry: bool,
) -> Result<(), AppError> {
    let backup = Backup::new(source, dst)
        .map_err(|e| AppError::io(format!("failed to start database snapshot: {e}")))?;
    let failed = |e| AppError::io(format!("failed to snapshot database: {e}"));
    if allow_busy_retry {
        return backup
            .run_to_completion(100, Duration::from_millis(25), None)
            .map_err(failed);
    }
    match backup.step(-1).map_err(failed)? {
        StepResult::Done => Ok(()),
        status => Err(AppError::io(format!(
            "incomplete migration snapshot: {status:?}"
        ))),
    }
}

fn finish_snapshot(dst: Connection, dest: &Path) -> Result<(), AppError> {
    dst.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); PRAGMA journal_mode = DELETE;")
        .map_err(|e| AppError::io(format!("failed to finalize snapshot: {e}")))?;
    drop(dst);
    remove_snapshot_sidecars(dest)?;
    Ok(())
}

/// Only a live upgrade needs a second online copy. Compare SQLite's standalone
/// images, not the main file: committed pages may still be in the WAL.
pub(crate) struct MigrationSnapshot {
    path: PathBuf,
    digest: [u8; 32],
}

impl MigrationSnapshot {
    pub(crate) fn capture(path: PathBuf) -> Result<Self, AppError> {
        Ok(Self {
            digest: snapshot_digest(&path)?,
            path,
        })
    }

    pub(super) fn verify(self, source: &rusqlite::Transaction<'_>) -> Result<(), AppError> {
        // The caller keeps this read transaction through every migration. A
        // concurrent WAL commit makes promotion to a writer fail, not repin.
        let scratch = self
            .path
            .with_file_name(format!(".verify-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&scratch)
            .map_err(|e| AppError::io(format!("cannot create snapshot check directory: {e}")))?;
        let result = self.compare(source, &scratch.join("snapshot.db"));
        fs::remove_dir_all(&scratch)
            .map_err(|e| AppError::io(format!("cannot remove snapshot check directory: {e}")))?;
        result
    }

    fn compare(&self, source: &Connection, path: &Path) -> Result<(), AppError> {
        let mut dst = Connection::open(path)
            .map_err(|e| AppError::io(format!("cannot open snapshot check: {e}")))?;
        copy_snapshot(source, &mut dst, false)?;
        finish_snapshot(dst, path)?;
        if snapshot_digest(path)? != self.digest || snapshot_digest(&self.path)? != self.digest {
            return Err(AppError::validation(
                "database no longer matches its safety backup",
            ));
        }
        Ok(())
    }
}

fn snapshot_digest(path: &Path) -> Result<[u8; 32], AppError> {
    let mut hash = Sha256::new();
    fs::File::open(path)
        .and_then(|mut file| std::io::copy(&mut file, &mut hash))
        .map_err(|e| AppError::io(format!("cannot read migration snapshot: {e}")))?;
    Ok(hash.finalize().into())
}
