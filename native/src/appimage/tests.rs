use super::*;
use std::os::unix::fs::symlink;

#[test]
fn refresh_preserves_a_complete_generation_until_all_three_files_are_durable() -> io::Result<()> {
    let root = tempfile::tempdir()?;
    let home = root.path();
    let install = home.join(INSTALL);
    let mount = tempfile::tempdir_in(home)?;
    let sidecar = mount.path().join(HELPER);
    let first = home.join("first image");
    let next = home.join("next image");
    fs::write(&first, b"one")?;
    fs::write(&next, b"two")?;
    fs::write(&sidecar, b"first helper")?;
    let refresh = |image: &Path, launcher: &[u8]| {
        publish(
            home,
            image,
            &image.metadata()?,
            File::open(&sidecar)?,
            launcher,
        )
    };
    refresh(&first, b"first launcher")?;
    let original = install.metadata()?.ino();
    refresh(&first, b"first launcher")?;
    assert_eq!(install.metadata()?.ino(), original);
    let held = File::open(install.join(HELPER))?;
    let mut truncated = File::open(&sidecar)?;
    truncated.seek(io::SeekFrom::End(0))?;
    assert!(publish(home, &next, &next.metadata()?, truncated, b"next launcher").is_err());
    let stale = next.metadata()?;
    fs::write(&next, b"replacement")?;
    assert!(publish(home, &next, &stale, File::open(&sidecar)?, b"next launcher").is_err());
    assert_eq!(fs::read(install.join(IMAGE))?, first.as_os_str().as_bytes());
    assert_eq!(fs::read(install.join(HELPER))?, b"first helper");
    assert_eq!(fs::read(install.join(LAUNCHER))?, b"first launcher");

    fs::write(&sidecar, b"next helper")?;
    refresh(&next, b"next launcher")?;
    mount.close()?;
    assert_eq!(fs::read(install.join(IMAGE))?, next.as_os_str().as_bytes());
    assert_eq!(fs::read(install.join(HELPER))?, b"next helper");
    assert_eq!(fs::read(install.join(LAUNCHER))?, b"next launcher");
    assert_eq!(io::read_to_string(held)?, "first helper");
    for (name, mode) in [
        ("", 0o700),
        (HELPER, 0o700),
        (LAUNCHER, 0o600),
        (IMAGE, 0o600),
    ] {
        let member = install.join(name).metadata()?;
        assert_eq!(member.mode() & 0o7777, mode);
        assert_eq!(member.uid(), geteuid().as_raw());
    }
    Ok(())
}

#[test]
fn the_running_elf_cannot_substitute_for_its_companion() -> io::Result<()> {
    std::hint::black_box(&crate::RELEASE);
    let executable = File::open(env::current_exe()?)?;
    check_release(&executable, "desktop")?;
    assert!(check_release(&executable, "helper").is_err());
    Ok(())
}

#[test]
fn refuses_to_replace_a_redirected_registration_or_discard_unrelated_files() -> io::Result<()> {
    let root = tempfile::tempdir()?;
    let home = root.path();
    let install = home.join(INSTALL);
    let image = home.join("image");
    fs::write(&image, b"original")?;
    let attempt = || {
        publish(
            home,
            &image,
            &image.metadata()?,
            File::open(&image)?,
            b"launcher",
        )
    };
    symlink(home, &install)?;
    assert!(attempt().is_err());
    fs::remove_file(&install)?;
    fs::create_dir(&install)?;
    fs::set_permissions(&install, Permissions::from_mode(0o700))?;
    let nested_image = install.join(HELPER);
    fs::write(&nested_image, b"keep")?;
    assert!(
        publish(
            home,
            &nested_image,
            &nested_image.metadata()?,
            File::open(&image)?,
            b"launcher",
        )
        .is_err()
    );
    assert_eq!(fs::read(nested_image)?, b"keep");
    fs::write(install.join("unrelated"), b"keep")?;
    assert!(attempt().is_err());
    assert_eq!(fs::read(install.join("unrelated"))?, b"keep");
    Ok(())
}
