//! Publish a per-user AppImage installation without starting a second process
//! or opening the library. The desktop already holds its exclusive claim.

use std::{
    env,
    fs::{self, File, Metadata, Permissions},
    io::{self, Read, Seek, Write},
    os::unix::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    },
    path::{Path, PathBuf},
};

use object::{
    Architecture, Object, ObjectKind, ObjectSection,
    read::{ReadCache, elf::ElfFile64},
};
use rustix::{
    fs::{
        RenameFlags, StatVfsMountFlags, XattrFlags, fsetxattr, fstatfs, fstatvfs, getxattr,
        renameat_with,
    },
    process::geteuid,
};

mod launch;
#[cfg(test)]
mod tests;

const INSTALL: &str = "prompthub-appimage";
const HELPER: &str = "prompthub-helper";
const LAUNCHER: &str = "invoke.py";
const IMAGE: &str = "image-path";
const PAIR: &str = "user.prompthub.pair";

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "Invalid PromptHub AppImage installation",
    )
}

struct Mounted {
    image: PathBuf,
    mount: PathBuf,
    desktop: PathBuf,
    source: Metadata,
    device: u64,
}

/// Login entries must name the persistent image, never its ephemeral mount.
pub(crate) fn mounted_image() -> io::Result<Option<PathBuf>> {
    Ok(mounted()?.map(|app| app.image))
}

fn mounted() -> io::Result<Option<Mounted>> {
    let (Some(image), Some(mount)) = (env::var_os("APPIMAGE"), env::var_os("APPDIR")) else {
        return Ok(None);
    };
    let (image, mount) = (PathBuf::from(image), PathBuf::from(mount));
    let desktop = env::current_exe()?;
    if !launch::eligible(
        &image,
        &mount,
        &desktop,
        env::var_os("PROMPTHUB_TEST_APP_DATA_ROOT").is_some(),
        env::var_os("PROMPTHUB_TEST_INSTALL_ROOT").is_some(),
    ) {
        return Ok(None);
    }

    // The pinned type-2 runtime keeps the mount directory open at fd 1023.
    // Extract-and-run and inherited editor environments must not register.
    if fs::read_link("/proc/self/fd/1023").ok().as_ref() != Some(&mount) {
        return Ok(None);
    }
    let root = File::open(&mount)?;
    // Check Linux FUSE_SUPER_MAGIC as well as the mount's read-only flag.
    if fstatfs(&root)?.f_type != 0x65735546
        || !fstatvfs(&root)?.f_flag.contains(StatVfsMountFlags::RDONLY)
    {
        return Ok(None);
    }
    let source = image.symlink_metadata()?;
    if !source.is_file()
        || image.canonicalize()? != image
        || (source.uid() != 0 && source.uid() != geteuid().as_raw())
        || source.mode() & 0o6022 != 0
        || source.mode() & 0o111 == 0
    {
        return Err(invalid());
    }
    let mut header = [0; 11];
    File::open(&image)?.read_exact(&mut header)?;
    if &header[..4] != b"\x7fELF" || &header[8..] != b"AI\x02" {
        return Err(invalid());
    }

    Ok(Some(Mounted {
        image,
        mount,
        desktop,
        source,
        device: root.metadata()?.dev(),
    }))
}

pub(crate) fn register() -> io::Result<()> {
    let Some(Mounted {
        image,
        mount,
        desktop,
        source,
        device,
    }) = mounted()?
    else {
        return Ok(());
    };
    let member = |path: &Path, executable: bool| -> io::Result<File> {
        let info = path.symlink_metadata()?;
        if !info.is_file()
            || info.dev() != device
            || path.canonicalize()? != path
            || (executable && info.mode() & 0o111 == 0)
        {
            return Err(invalid());
        }
        File::open(path)
    };
    check_release(&member(&desktop, true)?, "desktop")?;
    let mut helper = member(&desktop.with_file_name(HELPER), true)?;
    check_release(&helper, "helper")?;
    helper.rewind()?;
    let launcher = member(&mount.join("usr/share/prompt-hub/invoke.py"), false)?;
    let mut script = String::new();
    launcher.take(1024 * 1024 + 1).read_to_string(&mut script)?;
    let release = concat!("HELPER_VERSION = \"", env!("CARGO_PKG_VERSION"), "\"");
    if script.len() > 1024 * 1024 || !launch::matching_script(&script, release) {
        return Err(invalid());
    }
    let base = prompthub_core::ownership::app_base(None).map_err(|_| invalid())?;
    publish(
        base.parent().ok_or_else(invalid)?,
        &image,
        &source,
        helper,
        script.as_bytes(),
    )
}

fn check_release(file: &File, role: &str) -> io::Result<()> {
    let cache = ReadCache::new(file);
    let elf = ElfFile64::<object::Endianness, _>::parse(&cache).map_err(|_| invalid())?;
    let mut markers = elf
        .sections()
        .filter(|s| s.name().is_ok_and(|name| name == ".phid"));
    let marker = markers.next().ok_or_else(invalid)?;
    let expected = format!("{role}:{}", env!("CARGO_PKG_VERSION"));
    if elf.architecture() != Architecture::X86_64
        || !matches!(elf.kind(), ObjectKind::Executable | ObjectKind::Dynamic)
        || markers.next().is_some()
        || marker.size() != expected.len() as u64
        || marker.data().map_err(|_| invalid())? != expected.as_bytes()
    {
        return Err(invalid());
    }
    Ok(())
}

// Match Python's stat fields, including in-place changes and same-path upgrades.
// Attach the stamp to image-path itself: a legacy rollback replaces that inode.
fn stamp(info: &Metadata) -> [i128; 5] {
    let ns = |sec: i64, subsec: i64| i128::from(sec) * 1_000_000_000 + i128::from(subsec);
    [
        info.dev().into(),
        info.ino().into(),
        info.len().into(),
        ns(info.mtime(), info.mtime_nsec()),
        ns(info.ctime(), info.ctime_nsec()),
    ]
}

fn unchanged(install: &Path, image: &Path, source: &Metadata, launcher: &[u8]) -> io::Result<bool> {
    let entry = install.join(IMAGE);
    let mut buffer = [0; 256];
    let len = match getxattr(&entry, PAIR, &mut buffer) {
        Ok(len) => len,
        Err(rustix::io::Errno::NODATA | rustix::io::Errno::NOENT) => return Ok(false),
        Err(error) => return Err(error.into()),
    };
    let helper = install.join(HELPER);
    let script = install.join(LAUNCHER);
    if !helper.try_exists()? || !script.try_exists()? {
        return Ok(false);
    }
    let helper = helper.metadata()?;
    let path_info = entry.metadata()?;
    let script_info = script.metadata()?;
    Ok(helper.mode() & 0o7777 == 0o700
        && path_info.mode() & 0o7777 == 0o600
        && script_info.mode() & 0o7777 == 0o600
        && buffer[..len] == serde_json::to_vec(&[stamp(source), stamp(&helper)])?
        && path_info.len() == image.as_os_str().len() as u64
        && fs::read(entry)? == image.as_os_str().as_bytes()
        && script_info.len() == launcher.len() as u64
        && fs::read(script)? == launcher)
}

fn publish(
    home: &Path,
    image: &Path,
    source: &Metadata,
    mut helper: File,
    launcher: &[u8],
) -> io::Result<()> {
    let user = geteuid().as_raw();
    if !home.is_absolute() || home.canonicalize()? != home || home.metadata()?.uid() != user {
        return Err(invalid());
    }
    for parent in home.ancestors() {
        let info = parent.symlink_metadata()?;
        if !info.is_dir()
            || (info.uid() != user && info.uid() != 0)
            || (info.mode() & 0o022 != 0 && info.mode() & 0o1000 == 0)
        {
            return Err(invalid());
        }
    }
    let install = home.join(INSTALL);
    if image.starts_with(&install) {
        return Err(invalid());
    }
    let flags = match install.symlink_metadata() {
        Err(error) if error.kind() == io::ErrorKind::NotFound => RenameFlags::NOREPLACE,
        Err(error) => return Err(error),
        Ok(directory) => {
            if !directory.is_dir() || directory.uid() != user || directory.mode() & 0o077 != 0 {
                return Err(invalid());
            }
            // After exchange the old directory becomes the temporary one. Never
            // let its cleanup consume unrelated files or a redirected tree.
            for item in fs::read_dir(&install)? {
                let item = item?;
                let info = item.metadata()?;
                if !matches!(item.file_name().to_str(), Some(HELPER | LAUNCHER | IMAGE))
                    || !info.is_file()
                    || info.uid() != user
                    || info.nlink() != 1
                    || info.mode() & 0o6022 != 0
                {
                    return Err(invalid());
                }
            }
            if unchanged(&install, image, source, launcher)? {
                return Ok(());
            }
            RenameFlags::EXCHANGE
        }
    };
    let parent = File::open(home)?;
    let stage = tempfile::Builder::new()
        .permissions(Permissions::from_mode(0o700))
        .tempdir_in(home)?;
    let create = |name: &str, mode| {
        File::options()
            .create_new(true)
            .write(true)
            .mode(mode)
            .open(stage.path().join(name))
    };
    let mut copy = create(HELPER, 0o700)?;
    let expected = helper.metadata()?.len();
    if io::copy(&mut helper, &mut copy)? != expected {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    copy.sync_all()?;
    let pair = serde_json::to_vec(&[stamp(source), stamp(&copy.metadata()?)])?;
    // A writable handle would make execve fail with ETXTBSY after publication.
    drop(copy);
    let mut script = create(LAUNCHER, 0o600)?;
    script.write_all(launcher)?;
    script.sync_all()?;
    let mut entry = create(IMAGE, 0o600)?;
    entry.write_all(image.as_os_str().as_bytes())?;
    fsetxattr(&entry, PAIR, &pair, XattrFlags::CREATE)?;
    entry.sync_all()?;
    File::open(stage.path())?.sync_all()?;
    if stamp(&image.symlink_metadata()?) != stamp(source) {
        return Err(invalid());
    }
    // One rename is the commit point, including for an existing Tauri pair.
    renameat_with(
        &parent,
        stage.path().file_name().ok_or_else(invalid)?,
        &parent,
        INSTALL,
        flags,
    )?;
    if let Err(error) = parent.sync_all() {
        // Keep both durable generations if the directory commit is uncertain.
        let _ = stage.keep();
        return Err(error);
    }
    Ok(())
}
