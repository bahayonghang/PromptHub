//! Open only a desktop-initialized, current store. The caller holds its OS lock.

use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};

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

fn private_tempdir() -> std::io::Result<tempfile::TempDir> {
    let mut builder = tempfile::Builder::new();
    builder.prefix("prompthub-inspect-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir()
    }
    #[cfg(windows)]
    {
        let local =
            dirs::data_local_dir().ok_or_else(|| std::io::Error::other("Missing user profile"))?;
        builder.tempdir_in(local.join("Temp"))
    }
}

fn inspect_database(db: &Path) -> Result<(), AppError> {
    let directory = db.parent().ok_or_else(invalid_library)?;
    let mut journals = Vec::new();
    for suffix in ["-wal", "-journal"] {
        let sidecar = directory.join(format!("{}{suffix}", data_path::DATABASE_FILE_NAME));
        match fs::metadata(&sidecar) {
            Ok(metadata) if metadata.is_file() && metadata.len() > 0 => journals.push(sidecar),
            Ok(metadata) if !metadata.is_file() => return Err(invalid_library()),
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(invalid_library())
            }
            _ => (),
        }
    }
    // A read-only SQLite open can still create or change the WAL index. After
    // an unclean exit the OS owner holds the entire file set stable. Read those
    // files into a private directory and let SQLite see the committed journal
    // there. Clean stores need no temporary copy.
    if !journals.is_empty() {
        let copy_error = |_| {
            AppError::io(
                "Check temporary disk space and open PromptHub Desktop to recover the library.",
            )
        };
        let snapshot = private_tempdir().map_err(copy_error)?;
        for source in std::iter::once(db).chain(journals.iter().map(PathBuf::as_path)) {
            let name = source.file_name().ok_or_else(invalid_library)?;
            let mut original = fs::File::open(source).map_err(copy_error)?;
            let mut copy = fs::File::create_new(snapshot.path().join(name)).map_err(copy_error)?;
            std::io::copy(&mut original, &mut copy).map_err(copy_error)?;
        }
        let reader = Connection::open_with_flags(
            snapshot.path().join(data_path::DATABASE_FILE_NAME),
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .map_err(|_| invalid_library())?;
        return validate_schema(&reader);
    }
    let uri = url::Url::from_file_path(db).map_err(|_| invalid_library())?;
    let uri = match uri.host_str() {
        // SQLite accepts a UNC path as the URI path with an empty authority.
        Some(host) => format!("file:////{host}{}?immutable=1", uri.path()),
        None => format!("{uri}?immutable=1"),
    };
    let reader = Connection::open_with_flags(
        uri.as_str(),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )
    .map_err(|_| invalid_library())?;
    validate_schema(&reader)
}

pub(super) fn inspect(base: &Path) -> Result<PathBuf, AppError> {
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
    if !metadata.is_file() {
        return Err(invalid_library());
    }
    inspect_database(&db)?;
    if metadata.permissions().readonly() {
        return Err(not_writable());
    }
    fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&db)
        .map_err(|_| not_writable())?;
    check_directory_access(&dir)?;
    Ok(db)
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
         (SELECT count(*) FROM sqlite_schema WHERE type='trigger' AND tbl_name='prompts' AND
            name IN ('prompts_ai','prompts_ad','prompts_au')) = 3 AND
         (SELECT count(*) FROM prompts_fts_docsize) = (SELECT count(*) FROM prompts WHERE is_private=0)",
        [], |row| row.get(0)
    ).map_err(|_| invalid_library())?;
    if !ready {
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
