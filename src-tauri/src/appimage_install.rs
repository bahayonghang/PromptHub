//! Keep the AppImage sidecar available after its read-only mount disappears.

use std::{
    env, fs, io,
    os::unix::{ffi::OsStrExt, fs::DirBuilderExt},
    path::Path,
};

use uuid::Uuid;

/// Only a real, non-fixture AppImage launch registers a per-user installation.
pub(crate) fn register() -> io::Result<()> {
    let (Some(image), Some(mount)) = (env::var_os("APPIMAGE"), env::var_os("APPDIR")) else {
        return Ok(());
    };
    if env::var_os("PROMPTHUB_TEST_APP_DATA_ROOT").is_some() {
        return Ok(());
    }
    let desktop = env::current_exe()?;
    if !desktop.starts_with(Path::new(&mount)) {
        // Another AppImage (such as an editor) may have launched PromptHub.
        return Ok(());
    }
    let data_home =
        dirs::data_dir().ok_or_else(|| io::Error::other("missing user installation directory"))?;
    let sidecar = desktop.with_file_name("prompthub-helper");
    persist(&data_home, Path::new(&image), &sidecar)
}

fn persist(data_home: &Path, image: &Path, sidecar: &Path) -> io::Result<()> {
    let image = image.canonicalize()?;
    let install = data_home.join("prompthub-appimage");
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&install)?;
    let temporary = install.join(Uuid::new_v4().to_string());
    let result = (|| {
        fs::copy(sidecar, &temporary)?;
        fs::rename(&temporary, install.join("prompthub-helper"))?;
        fs::write(&temporary, image.as_os_str().as_bytes())?;
        fs::rename(&temporary, install.join("image-path"))
    })();
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registered_helper_survives_unmount_and_refreshes_on_upgrade() {
        let tmp = tempfile::tempdir().unwrap();
        let data = tmp.path().join("user");
        let mount = tmp.path().join("mount");
        fs::create_dir(&mount).unwrap();
        let sidecar = mount.join("prompthub-helper");
        let image = tmp.path().join("PromptHub.AppImage");
        fs::write(&image, b"synthetic").unwrap();
        for version in [b"first", b"later"] {
            fs::write(&sidecar, version).unwrap();
            persist(&data, &image, &sidecar).unwrap();
            fs::remove_file(&sidecar).unwrap();
            let installed = data.join("prompthub-appimage");
            assert_eq!(
                fs::read(installed.join("prompthub-helper")).unwrap(),
                version
            );
            assert_eq!(
                fs::read(installed.join("image-path")).unwrap(),
                image.canonicalize().unwrap().as_os_str().as_bytes()
            );
        }
    }
}
