//! Only the disposable verifier calls these adapters. The installed desktop has
//! neither an elevation path nor an update trust root.
use super::{
    Command, FILES, File, Pair, Path, PathBuf, Release, Result, digest, fs, ownership, pinned,
};
use rustix::fs::{RenameFlags, renameat_with};
use std::os::unix::{
    ffi::OsStrExt,
    fs::{MetadataExt, PermissionsExt},
};

fn deb_pair() -> Result<Pair> {
    let bin = Path::new("/usr/bin");
    Ok([
        digest(&pinned(&bin.join(FILES[0]))?)?,
        digest(&pinned(&bin.join(FILES[1]))?)?,
        digest(&pinned(Path::new("/usr/share/prompt-hub/invoke.py"))?)?,
    ])
}

fn registration() -> Result<PathBuf> {
    let base = ownership::app_base(None).map_err(|_| "Missing Linux app base")?;
    Ok(base
        .parent()
        .ok_or("Missing data home")?
        .join("prompthub-appimage"))
}

fn deb(release: &Release, package: &Path, install: &Path) -> Result<PathBuf> {
    if install != Path::new("/usr/bin")
        || !matches!(registration()?.symlink_metadata(), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
        || deb_pair()? != release.from
    {
        return Err("Use the exact deb pair without a competing AppImage registration".into());
    }
    let installed = Command::new("/usr/bin/pkexec")
        .args(["/usr/bin/dpkg", "--install"])
        .arg(package)
        .status()?;
    if !installed.success() || deb_pair()? != release.to {
        return Err("Inspect the deb installation before restarting".into());
    }
    Ok(install.join(FILES[0]))
}

fn verify_image(image: &Path, install: &Path, release: &Release) -> Result<()> {
    let meta = image.symlink_metadata()?;
    if !meta.is_file()
        || image.canonicalize()? != image
        || meta.uid() != rustix::process::geteuid().as_raw()
        || meta.mode() & 0o6022 != 0
        || meta.mode() & 0o100 == 0
        || install.canonicalize()? != install
        || install.metadata()?.mode() & 0o077 != 0
        || image.starts_with(install)
        || pinned(&install.join("image-path"))?.metadata()?.len() != image.as_os_str().len() as u64
        || fs::read(install.join("image-path"))? != image.as_os_str().as_bytes()
        || digest(&pinned(image)?)? != release.previous_package
        || digest(&pinned(&install.join(FILES[1]))?)? != release.from[1]
        || digest(&pinned(&install.join(FILES[2]))?)? != release.from[2]
    {
        return Err("Not the exact registered AppImage and offline helper".into());
    }
    Ok(())
}

fn exchange(image: &Path, package: &Path, expected: &str) -> Result<()> {
    let root = image.parent().ok_or("Missing image directory")?;
    let dir = File::open(root)?;
    let scratch = tempfile::Builder::new()
        .prefix(".prompthub-test-")
        .tempdir_in(root)?;
    let sibling = scratch.path().join("PromptHub.AppImage");
    let mut file = File::create_new(&sibling)?;
    std::io::copy(&mut pinned(package)?, &mut file)?;
    file.set_permissions(fs::Permissions::from_mode(0o700))?;
    file.sync_all()?;
    drop(file);
    if digest(&pinned(&sibling)?)? != expected {
        return Err("Image changed while staging".into());
    }
    let swap = || renameat_with(&dir, &sibling, &dir, image, RenameFlags::EXCHANGE);
    swap()?;
    // Keep the old image until the new desktop and offline helper are audited.
    let _ = scratch.keep();
    dir.sync_all()?;
    if !matches!(pinned(image).and_then(|file| digest(&file)), Ok(hash) if hash == expected) {
        swap()?;
        dir.sync_all()?;
        return Err("AppImage activation failed".into());
    }
    Ok(())
}

pub(super) fn activate(release: &Release, package: &Path, install: &Path) -> Result<PathBuf> {
    match release.package.as_str() {
        "deb" => deb(release, package, install),
        "appimage" => {
            verify_image(install, &registration()?, release)?;
            exchange(install, package, &release.sha256)?;
            Ok(install.into())
        }
        _ => Err("Unsupported Linux format".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacement_preserves_the_working_image_and_rejects_changed_staging() -> Result<()> {
        let root = tempfile::tempdir()?;
        let image = root.path().join("Installed PromptHub.AppImage");
        let next = root.path().join("new");
        fs::write(&image, b"original")?;
        fs::write(&next, b"new image")?;
        let expected = digest(&pinned(&next)?)?;
        fs::write(&next, b"tampered!")?;
        assert!(exchange(&image, &next, &expected).is_err());
        assert_eq!(fs::read(&image)?, b"original");
        fs::write(&next, b"new image")?;
        exchange(&image, &next, &expected)?;
        assert_eq!(fs::read(&image)?, b"new image");
        assert_eq!(image.metadata()?.mode() & 0o777, 0o700);
        let saved = fs::read_dir(root.path())?
            .flatten()
            .find(|item| item.path().is_dir())
            .unwrap();
        assert_eq!(
            fs::read(saved.path().join("PromptHub.AppImage"))?,
            b"original"
        );
        Ok(())
    }
}
