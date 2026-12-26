use std::fs::{self, DirBuilder, File, OpenOptions, TryLockError};
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::path::Path;

use crate::error::AppError;

pub(super) type Handle = File;

pub(super) fn user_id() -> Result<String, AppError> {
    Ok(unsafe { libc::geteuid() }.to_string())
}

pub(crate) fn private_directory(user: &str) -> io::Result<std::path::PathBuf> {
    // A fixed parent keeps desktop launches and shell invocations with
    // different TMPDIR/XDG_RUNTIME_DIR values in the same ownership domain.
    let directory = Path::new("/tmp").join(format!("prompthub-{user}"));
    match DirBuilder::new().mode(0o700).create(&directory) {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
        _ => {}
    }
    let uid = unsafe { libc::geteuid() };
    let metadata = fs::symlink_metadata(&directory)?;
    if !metadata.is_dir() || metadata.uid() != uid || metadata.mode() & 0o077 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "PromptHub runtime directory must be private and owned by the current user",
        ));
    }
    Ok(directory)
}

pub(super) fn try_acquire(user: &str, id: &str) -> io::Result<Option<File>> {
    let directory = private_directory(user)?;
    let uid = unsafe { libc::geteuid() };
    // Never unlink a lock file. An arriving process may already have it open.
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(directory.join(format!("{id}.lock")))?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.uid() != uid || metadata.mode() & 0o077 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "PromptHub lock file must be private and owned by the current user",
        ));
    }
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error),
    }
}
