use std::fs;
use std::io;
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::path::PathBuf;

use tokio::net::{UnixListener, UnixStream};

use crate::ownership::{platform::private_directory, RootIdentity};

fn address(root: &RootIdentity) -> io::Result<PathBuf> {
    Ok(private_directory(&root.user)?.join(format!("{}.sock", root.id)))
}

fn authenticate(stream: UnixStream) -> io::Result<UnixStream> {
    if stream.peer_cred()?.uid() != unsafe { libc::geteuid() } {
        return Err(io::Error::from(io::ErrorKind::PermissionDenied));
    }
    Ok(stream)
}

pub(super) struct Listener {
    socket: UnixListener,
    path: PathBuf,
}

impl Listener {
    // Only the database owner may reclaim its crashed predecessor's socket.
    pub fn bind(root: &RootIdentity) -> io::Result<Self> {
        let path = address(root)?;
        match fs::symlink_metadata(&path) {
            Ok(meta)
                if meta.file_type().is_socket() && meta.uid() == unsafe { libc::geteuid() } =>
            {
                fs::remove_file(&path)?;
            }
            Ok(_) => return Err(io::Error::from(io::ErrorKind::PermissionDenied)),
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(err),
        }
        let socket = UnixListener::bind(&path)?;
        Ok(Self { socket, path })
    }

    pub async fn accept(&mut self) -> io::Result<UnixStream> {
        authenticate(self.socket.accept().await?.0)
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

pub(super) async fn connect(root: &RootIdentity) -> io::Result<UnixStream> {
    authenticate(UnixStream::connect(address(root)?).await?)
}
