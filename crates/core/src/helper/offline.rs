//! Open only a desktop-initialized, current store. The caller holds its OS lock.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rusqlite::{config::DbConfig, Connection, OpenFlags};

use crate::error::AppError;
use crate::services::{data_path, prompt, reference, version};
use crate::storage;

fn invalid_library() -> AppError {
    AppError::validation(
        "Open PromptHub Desktop to initialize, upgrade, or repair the selected library.",
    )
}

fn not_writable() -> AppError {
    AppError::io("Check write access to the selected library in PromptHub Desktop.")
}

// Ask the OS whether SQLite can create its journal in this directory. Neither
// platform creates a probe file, including when status checks a read-only root.
#[cfg(windows)]
fn check_directory_access(dir: &Path) -> Result<(), AppError> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{FILE_ADD_FILE, FILE_FLAG_BACKUP_SEMANTICS};

    fs::OpenOptions::new()
        .access_mode(FILE_ADD_FILE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(dir)
        .map(drop)
        .map_err(|_| not_writable())
}

#[cfg(unix)]
fn check_directory_access(dir: &Path) -> Result<(), AppError> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let metadata = fs::metadata(dir).map_err(|_| not_writable())?;
    let path = CString::new(dir.as_os_str().as_bytes()).map_err(|_| not_writable())?;
    if metadata.permissions().readonly()
        || unsafe { libc::access(path.as_ptr(), libc::W_OK | libc::X_OK) } != 0
    {
        return Err(not_writable());
    }
    Ok(())
}

fn nonempty_file(path: &Path) -> Result<bool, AppError> {
    match fs::metadata(path) {
        Ok(metadata) if metadata.is_file() => Ok(metadata.len() != 0),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        _ => Err(invalid_library()),
    }
}

fn open_reader(db: &Path) -> Result<Connection, AppError> {
    let journal = db.with_file_name(format!("{}-journal", data_path::DATABASE_FILE_NAME));
    if nonempty_file(&journal)? {
        // SQLite clears the first byte when committing a PERSIST journal.
        // A journal that may need rollback belongs to desktop recovery.
        let mut first = [0u8; 1];
        fs::File::open(journal)
            .and_then(|mut file| file.read_exact(&mut first))
            .map_err(|_| invalid_library())?;
        if first[0] != 0 {
            return Err(invalid_library());
        }
    }
    let wal = db.with_file_name(format!("{}-wal", data_path::DATABASE_FILE_NAME));
    if nonempty_file(&wal)? {
        // The caller owns the library for this entire operation. A no-lock VFS
        // lets a read-only file handle enter exclusive mode before first access,
        // so SQLite builds its WAL index in memory and leaves the SHM alone.
        #[cfg(unix)]
        const VFS: &str = "unix-none";
        #[cfg(windows)]
        const VFS: &str = "win32-none";
        let reader = Connection::open_with_flags_and_vfs(db, OpenFlags::SQLITE_OPEN_READ_ONLY, VFS)
            .map_err(|_| invalid_library())?;
        reader
            .set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)
            .map_err(|_| invalid_library())?;
        reader
            .pragma_update(None, "locking_mode", "EXCLUSIVE")
            .map_err(|_| invalid_library())?;
        return Ok(reader);
    }
    // Even a read-only open of a clean WAL-mode database can create an empty
    // WAL. Immutable mode is safe here because no committed WAL is pending.
    let uri = url::Url::from_file_path(db).map_err(|_| invalid_library())?;
    let uri = match uri.host_str() {
        // SQLite accepts a UNC path as the URI path with an empty authority.
        Some(host) => format!("file:////{host}{}?immutable=1", uri.path()),
        None => format!("{uri}?immutable=1"),
    };
    Connection::open_with_flags(
        uri.as_str(),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )
    .map_err(|_| invalid_library())
}

// The non-creating SQLite readers above deliberately bypass the normal VFS
// locks. Before using one, check for a writer outside PromptHub's ownership
// domain. SQLite reserves bytes in the database (rollback) or SHM (WAL).
#[cfg(windows)]
fn writer_present(file: &fs::File) -> std::io::Result<bool> {
    match file.try_lock_shared() {
        Ok(()) => Ok(false), // The file closes immediately after this probe.
        Err(fs::TryLockError::WouldBlock) => Ok(true),
        Err(fs::TryLockError::Error(error)) => Err(error),
    }
}

#[cfg(unix)]
fn writer_present(file: &fs::File) -> std::io::Result<bool> {
    use std::os::fd::AsRawFd;
    // SQLite uses POSIX record locks, not flock. A zero length covers the
    // entire file, including lock bytes beyond EOF. F_GETLK takes no lock.
    let mut query: libc::flock = unsafe { std::mem::zeroed() };
    query.l_type = libc::F_RDLCK as _;
    query.l_whence = libc::SEEK_SET as _;
    if unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETLK, &mut query) } == -1 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(i32::from(query.l_type) != libc::F_UNLCK)
}

fn check_idle(db: &Path, write: bool) -> Result<(), AppError> {
    let shm = db.with_file_name(format!("{}-shm", data_path::DATABASE_FILE_NAME));
    let deadline = Instant::now() + Duration::from_millis(storage::BUSY_TIMEOUT_MS);
    loop {
        let busy = |path: &Path| match fs::File::open(path) {
            Ok(file) => writer_present(&file).map_err(|_| invalid_library()),
            Err(e) if path == shm && e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(_) => Err(invalid_library()),
        };
        if !busy(db)? && !busy(&shm)? {
            return Ok(());
        }
        // Allow the normal write contention interval before inspecting a
        // snapshot. This is not the separate two-second helper admission gate.
        if !write || Instant::now() >= deadline {
            return Err(AppError::conflict("The selected library is busy."));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

pub(crate) fn inspect(base: &Path, write: bool) -> Result<(PathBuf, Connection), AppError> {
    let dir = data_path::selected_directory(base)
        .map_err(|err| {
            AppError::new(
                err.code,
                "Check the selected data directory in PromptHub Desktop.",
            )
        })?
        .unwrap_or_else(|| data_path::resolve_runtime_paths(base).data);
    let db = dir.join(data_path::DATABASE_FILE_NAME);
    let metadata = fs::metadata(&db).map_err(|_| invalid_library())?;
    // SQLite may remove an orphan WAL when opening a zero-length database.
    if !metadata.is_file() || metadata.len() == 0 {
        return Err(invalid_library());
    }
    check_idle(&db, write)?;
    let reader = open_reader(&db)?;
    validate_schema(&reader)?;
    if metadata.permissions().readonly() {
        return Err(not_writable());
    }
    fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&db)
        .map_err(|_| not_writable())?;
    check_directory_access(&dir)?;
    Ok((db, reader))
}

fn validate_schema(reader: &Connection) -> Result<(), AppError> {
    data_path::validate_database(reader).map_err(|_| invalid_library())?;
    if storage::schema_version(reader).map_err(|_| invalid_library())?
        != storage::CURRENT_SCHEMA_VERSION
    {
        return Err(invalid_library());
    }
    let ready: bool = reader.query_row(
        "SELECT (SELECT count(*) FROM pragma_table_list WHERE schema='main' AND
            ((type='table' AND name IN ('prompts','prompt_versions','prompt_references')) OR
             (type='virtual' AND name='prompts_fts'))) = 4 AND
         (SELECT count(*) FROM prompts_fts_docsize) = (SELECT count(*) FROM prompts WHERE is_private=0 AND deleted_at IS NULL)",
        [], |row| row.get(0)
    ).map_err(|_| invalid_library())?;
    if !ready
        || !storage::fts::has_expected_columns(reader).map_err(|_| invalid_library())?
        || !storage::fts::has_sync_triggers(reader).map_err(|_| invalid_library())?
    {
        return Err(invalid_library());
    }
    // Compile the same writes the service will use. Preparing on the read-only
    // connection checks columns and trigger programs without executing them.
    for sql in [
        prompt::INSERT_PROMPT,
        version::INSERT_VERSION,
        reference::INSERT_REFERENCE,
    ] {
        reader.prepare(sql).map_err(|_| invalid_library())?;
    }
    Ok(())
}

pub(super) fn open_writer(db: &Path) -> Result<Connection, AppError> {
    // Deliberately omit SQLITE_OPEN_CREATE and every startup initializer.
    let writer = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_WRITE)
        .map_err(|_| not_writable())?;
    if writer
        .is_readonly(rusqlite::MAIN_DB)
        .map_err(|_| not_writable())?
    {
        return Err(not_writable());
    }
    writer
        .pragma_update(None, "foreign_keys", true)
        .map_err(|_| not_writable())?;
    Ok(writer)
}
