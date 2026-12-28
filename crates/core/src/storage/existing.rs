//! A path can name a different database on every open. Keep the validated file
//! alive so its OS identity cannot be recycled, even between pool connections.

use std::fs::{self, File};
use std::path::Path;
use std::sync::Arc;

use rusqlite::{ffi, Connection};

use crate::error::{AppError, LibraryFailure};

#[derive(Clone)]
pub(crate) struct ExistingDatabase {
    file: Arc<File>,
    pub(crate) version: u32,
}

impl ExistingDatabase {
    pub(crate) fn validated(
        path: &Path,
        conn: &Connection,
        version: u32,
    ) -> Result<Self, AppError> {
        let file = File::open(path).map_err(access_error)?;
        let selected = Self {
            file: Arc::new(file),
            version,
        };
        selected.check_file(path, conn)?;
        Ok(selected)
    }

    pub(super) fn at_version(&self, version: u32) -> Self {
        Self {
            file: Arc::clone(&self.file),
            version,
        }
    }

    pub(crate) fn current(&self) -> Self {
        self.at_version(super::CURRENT_SCHEMA_VERSION)
    }

    pub(crate) fn check(&self, path: &Path, conn: &Connection) -> Result<(), AppError> {
        self.check_file(path, conn)?;
        if super::schema_version(conn)? != self.version {
            return Err(AppError::validation("selected database version changed"));
        }
        validate_library_tables(conn)
    }

    fn check_file(&self, path: &Path, conn: &Connection) -> Result<(), AppError> {
        let metadata = fs::symlink_metadata(path).map_err(access_error)?;
        if !metadata.is_file() || !same_database(&self.file, conn, path, &metadata)? {
            return Err(AppError::validation("selected database file changed"));
        }
        Ok(())
    }
}

fn access_error(error: std::io::Error) -> AppError {
    AppError::io(format!("cannot identify selected database: {error}"))
}

#[cfg(unix)]
fn same_database(
    file: &File,
    conn: &Connection,
    _path: &Path,
    metadata: &fs::Metadata,
) -> Result<bool, AppError> {
    use std::os::unix::fs::MetadataExt;

    // Never open and close an auxiliary descriptor during a checkout: closing
    // it would release this process's POSIX record locks on the database.
    let expected = file.metadata().map_err(access_error)?;
    let matches = |m: &fs::Metadata| (m.dev(), m.ino()) == (expected.dev(), expected.ino());
    let opened = conn
        .path()
        .ok_or_else(|| AppError::validation("missing SQLite database path"))?;
    if !matches(metadata) || !matches(&fs::metadata(opened).map_err(access_error)?) {
        return Ok(false);
    }
    let mut moved: std::ffi::c_int = 0;
    // SAFETY: the bundled Unix VFS compares its open descriptor with its
    // filename and writes one int. The borrowed connection outlives this call.
    let rc = unsafe {
        ffi::sqlite3_file_control(
            conn.handle(),
            c"main".as_ptr(),
            ffi::SQLITE_FCNTL_HAS_MOVED,
            std::ptr::addr_of_mut!(moved).cast(),
        )
    };
    if rc != ffi::SQLITE_OK {
        return Err(AppError::io(format!("cannot verify SQLite file: {rc}")));
    }
    Ok(moved == 0)
}

#[cfg(windows)]
fn same_database(
    file: &File,
    conn: &Connection,
    path: &Path,
    _metadata: &fs::Metadata,
) -> Result<bool, AppError> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::Storage::FileSystem::{
        FileIdInfo, GetFileInformationByHandleEx, FILE_ID_INFO,
    };

    fn id(handle: HANDLE) -> Result<(u64, [u8; 16]), AppError> {
        let mut info = FILE_ID_INFO::default();
        // SAFETY: the handle remains open and the output buffer matches FileIdInfo.
        let ok = unsafe {
            GetFileInformationByHandleEx(
                handle,
                FileIdInfo,
                std::ptr::addr_of_mut!(info).cast(),
                std::mem::size_of::<FILE_ID_INFO>() as u32,
            )
        };
        if ok == 0 {
            return Err(access_error(std::io::Error::last_os_error()));
        }
        Ok((info.VolumeSerialNumber, info.FileId.Identifier))
    }

    let mut handle: HANDLE = std::ptr::null_mut();
    // SAFETY: the bundled Windows VFS returns a borrowed HANDLE, not ownership.
    // The connection stays alive while we read the handle's volume and file ID.
    let rc = unsafe {
        ffi::sqlite3_file_control(
            conn.handle(),
            c"main".as_ptr(),
            ffi::SQLITE_FCNTL_WIN32_GET_HANDLE,
            std::ptr::addr_of_mut!(handle).cast(),
        )
    };
    if rc != ffi::SQLITE_OK {
        return Err(AppError::io(format!("cannot verify SQLite file: {rc}")));
    }
    let expected = id(file.as_raw_handle())?;
    let named = File::open(path).map_err(access_error)?;
    Ok(id(handle)? == expected && id(named.as_raw_handle())? == expected)
}

/// Check the minimum PromptHub schema on each physical connection, including
/// when a file was overwritten in place without changing its user_version.
pub(crate) fn validate_library_tables(conn: &Connection) -> Result<(), AppError> {
    let invalid = |error| {
        AppError::validation(format!("invalid database identity: {error}"))
            .with_library_failure(LibraryFailure::CorruptDatabase)
    };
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
            .map_err(invalid)?;
        let names = statement
            .query_map([], |r| r.get::<_, String>(1))
            .map_err(invalid)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(invalid)?;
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
    Ok(())
}
