//! Disposable universal app/DMG replay. Exchange the *bundle*, not individual files.
use super::{Command, Pair, Path, PathBuf, Release, Result, fs, pair};
use std::{ffi::CString, os::unix::ffi::OsStrExt};

fn run(command: &mut Command) -> Result<()> {
    if !command.status()?.success() {
        return Err("macOS package tool failed".into());
    }
    Ok(())
}

fn verify(bundle: &Path, expected: &Pair) -> Result<()> {
    if bundle.canonicalize()? != bundle || pair(&bundle.join("Contents/MacOS"))? != *expected {
        return Err("Not the exact app and helper".into());
    }
    run(Command::new("/usr/bin/codesign")
        .args(["--verify", "--strict", "--deep"])
        .arg(bundle))?;
    let info = Command::new("/usr/bin/plutil")
        .args(["-extract", "CFBundleIdentifier", "raw", "-o", "-"])
        .arg(bundle.join("Contents/Info.plist"))
        .output()?;
    if !info.status.success()
        || String::from_utf8(info.stdout)?.trim() != super::identity::APPLICATION_ID
    {
        return Err("Unexpected application identifier".into());
    }
    Ok(())
}

fn swap(a: &Path, b: &Path) -> Result<()> {
    let a = CString::new(a.as_os_str().as_bytes())?;
    let b = CString::new(b.as_os_str().as_bytes())?;
    // SAFETY: both NUL-terminated paths remain alive for the synchronous swap.
    if unsafe { libc::renamex_np(a.as_ptr(), b.as_ptr(), libc::RENAME_SWAP) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

pub(super) fn activate(release: &Release, package: &Path, install: &Path) -> Result<PathBuf> {
    let user = std::env::home_dir()
        .ok_or("Missing home")?
        .join("Applications/PromptHub.app");
    let system = Path::new("/Applications/PromptHub.app");
    if ![user.as_path(), system].contains(&install)
        || (user.try_exists()? && system.try_exists()?)
    {
        return Err("Expected exactly one installed PromptHub.app".into());
    }
    verify(install, &release.from)?;
    let scratch = tempfile::Builder::new()
        .prefix(".prompthub-test-")
        .tempdir_in(install.parent().ok_or("Missing Applications folder")?)?;
    let candidate = scratch.path().join("PromptHub.app");
    match release.package.as_str() {
        "app" => run(Command::new("/usr/bin/ditto")
            .args(["-x", "-k"])
            .arg(package)
            .arg(scratch.path()))?,
        "dmg" => {
            let mount = scratch.path().join("mount");
            fs::create_dir(&mount)?;
            run(Command::new("/usr/bin/hdiutil")
                .arg("attach")
                .arg(package)
                .args(["-readonly", "-nobrowse", "-noautoopen", "-mountpoint"])
                .arg(&mount))?;
            let copy = run(Command::new("/usr/bin/ditto")
                .arg(mount.join("PromptHub.app"))
                .arg(&candidate));
            if run(Command::new("/usr/bin/hdiutil").arg("detach").arg(&mount)).is_err() {
                let _ = scratch.keep();
                return Err("Detach the test image manually before retrying".into());
            }
            copy?;
        }
        _ => return Err("Wrong package format".into()),
    }
    verify(&candidate, &release.to)?;
    verify(install, &release.from)?;
    swap(&candidate, install)?;
    if let Err(error) = verify(install, &release.to) {
        if swap(&candidate, install).is_err() {
            let _ = scratch.keep();
            return Err("Preserve the .prompthub-test-* fallback and stop".into());
        }
        return Err(error);
    }
    // Keep the old program for the operator until the new owner acknowledges.
    let _ = scratch.keep();
    Ok(install.join("Contents/MacOS/prompthub"))
}
