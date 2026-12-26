use std::{
    collections::HashMap,
    env, fs,
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::Duration,
};

use futures_lite::future;
use prompthub_core::{
    error::AppError,
    services::window::{self, NotificationPayload, PlatformFeature},
};
use rustix::{
    fs::{CWD, OFlags, RenameFlags, renameat_with},
    process::geteuid,
};
use zbus::{Connection, Proxy, zvariant::Value};

fn unavailable() -> AppError {
    window::capability_unavailable_error(PlatformFeature::AutoLaunch)
}

fn conflict() -> AppError {
    AppError::conflict("The login entry does not belong to this PromptHub installation")
}

fn login_error(error: io::Error) -> AppError {
    match error.kind() {
        io::ErrorKind::PermissionDenied => AppError::unauthorized("Login access denied"),
        io::ErrorKind::AlreadyExists => conflict(),
        _ => AppError::io("Cannot access the login entry"),
    }
}

fn fixture() -> bool {
    env::var_os("PROMPTHUB_TEST_APP_DATA_ROOT").is_some()
        || env::var_os("PROMPTHUB_TEST_INSTALL_ROOT").is_some()
}

fn launcher() -> Result<PathBuf, AppError> {
    let current = env::current_exe().map_err(login_error)?;
    // An unrelated AppImage may have launched the deb. Never register the
    // transient mount or a development executable.
    if current != Path::new("/usr/bin/prompthub") {
        return crate::appimage::mounted_image()
            .map_err(login_error)?
            .ok_or_else(unavailable);
    }
    let info = current.symlink_metadata().map_err(login_error)?;
    if !info.is_file() || info.mode() & 0o111 == 0 || info.mode() & 0o6022 != 0 || info.uid() != 0 {
        return Err(AppError::unauthorized("Untrusted PromptHub launcher"));
    }
    Ok(current)
}

struct Login {
    directory: PathBuf,
    entry: String,
}

impl Login {
    fn current() -> Result<Self, AppError> {
        if fixture() {
            return Err(unavailable());
        }
        let config = env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| env::home_dir().map(|home| home.join(".config")))
            .filter(|path| path.is_absolute())
            .ok_or_else(unavailable)?;
        Self::new(config.join("autostart"), &launcher()?)
    }

    fn new(directory: PathBuf, executable: &Path) -> Result<Self, AppError> {
        let path = executable.to_str().ok_or_else(unavailable)?;
        if !executable.is_absolute() || path.chars().any(char::is_control) || path.contains('=') {
            return Err(AppError::validation("Invalid login executable path"));
        }
        // Desktop Entry string escaping is decoded before Exec quoting and
        // field codes. Keep the executable one argument, without a shell.
        // Keep the exact auto-launch 0.6.0 format for unambiguous paths so
        // upgrading the deb recognizes its existing per-user registration.
        let mut entry = String::from(
            "[Desktop Entry]\nType=Application\nVersion=1.0\nName=PromptHub\n\
             Comment=PromptHub startup script\nExec=",
        );
        let quoted =
            path.contains(|c: char| c.is_whitespace() || "\"'\\><~|&;$*?#()`%".contains(c));
        if quoted {
            entry.push('"');
        }
        for c in path.chars() {
            match c {
                '\\' => entry.push_str("\\\\\\\\"),
                '"' | '$' | '`' => {
                    entry.push_str("\\\\");
                    entry.push(c);
                }
                '%' => entry.push_str("%%"),
                c => entry.push(c),
            }
        }
        if quoted {
            entry.push('"');
        }
        entry.push_str(" \nStartupNotify=false\nTerminal=false");
        Ok(Self { directory, entry })
    }

    fn owned(&self, path: &Path) -> Result<bool, AppError> {
        let metadata = match path.symlink_metadata() {
            Ok(info) => info,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(login_error(e)),
        };
        if !metadata.is_file() {
            return Err(conflict());
        }
        let file = fs::File::options()
            .read(true)
            .custom_flags((OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32)
            .open(path)
            .map_err(login_error)?;
        let info = file.metadata().map_err(login_error)?;
        if !info.is_file()
            || info.uid() != geteuid().as_raw()
            || info.mode() & 0o022 != 0
            || info.len() != self.entry.len() as u64
        {
            return Err(conflict());
        }
        let mut bytes = Vec::with_capacity(self.entry.len());
        file.take(info.len() + 1)
            .read_to_end(&mut bytes)
            .map_err(login_error)?;
        if bytes != self.entry.as_bytes() {
            return Err(conflict());
        }
        Ok(true)
    }

    fn status(&self) -> Result<bool, AppError> {
        let info = match self.directory.symlink_metadata() {
            Ok(info) => info,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(login_error(e)),
        };
        if !info.is_dir() || info.uid() != geteuid().as_raw() || info.mode() & 0o022 != 0 {
            return Err(AppError::unauthorized("Untrusted autostart directory"));
        }
        self.owned(&self.directory.join("PromptHub.desktop"))
    }

    fn set(&self, enabled: bool) -> Result<bool, AppError> {
        if self.status()? == enabled {
            return Ok(enabled);
        }
        let path = self.directory.join("PromptHub.desktop");
        if enabled {
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(&self.directory)
                .map_err(login_error)?;
            let mut temp = tempfile::NamedTempFile::new_in(&self.directory).map_err(login_error)?;
            temp.write_all(self.entry.as_bytes()).map_err(login_error)?;
            temp.as_file().sync_all().map_err(login_error)?;
            temp.persist_noclobber(path)
                .map_err(|e| login_error(e.error))?;
        } else {
            // Claim the entry before checking it again. A concurrent writer
            // must never cause us to unlink its replacement.
            let temp = tempfile::tempdir_in(&self.directory).map_err(login_error)?;
            let claimed = temp.path().join("entry");
            fs::rename(&path, &claimed).map_err(login_error)?;
            if !matches!(self.owned(&claimed), Ok(true)) {
                if renameat_with(CWD, &claimed, CWD, &path, RenameFlags::NOREPLACE).is_err() {
                    // Another writer already installed a new file. Preserve both.
                    let _ = temp.keep();
                }
                return Err(conflict());
            }
            temp.close().map_err(login_error)?;
        }
        self.status()
    }
}

pub fn login_status() -> Result<bool, AppError> {
    Login::current()?.status()
}

pub fn set_login(enabled: bool) -> Result<bool, AppError> {
    Login::current()?.set(enabled)
}

fn denied(error: &zbus::Error) -> bool {
    use zbus::fdo::Error as Fdo;
    match error {
        zbus::Error::MethodError(name, ..) => matches!(
            name.as_str(),
            "org.freedesktop.DBus.Error.AccessDenied"
                | "org.freedesktop.DBus.Error.AuthFailed"
                | "org.freedesktop.DBus.Error.InteractiveAuthorizationRequired"
                | "org.freedesktop.portal.Error.NotAllowed"
        ),
        zbus::Error::FDO(inner) => matches!(
            **inner,
            Fdo::AccessDenied(_) | Fdo::AuthFailed(_) | Fdo::InteractiveAuthorizationRequired(_)
        ),
        zbus::Error::InputOutput(e) | zbus::Error::Connection(e, _) => {
            e.kind() == io::ErrorKind::PermissionDenied
        }
        _ => false,
    }
}

fn notification_error(error: zbus::Error) -> AppError {
    if denied(&error) {
        window::notification_permission_denied()
    } else {
        window::capability_unavailable_error(PlatformFeature::Notifications)
    }
}

fn reveal_error(error: zbus::Error) -> AppError {
    if denied(&error) {
        AppError::unauthorized("File manager access denied")
    } else {
        AppError::capability_unavailable("No native file manager integration")
    }
}

fn request(operation: impl Future<Output = zbus::Result<()>>) -> zbus::Result<()> {
    if fixture() {
        return Err(zbus::Error::Unsupported);
    }
    // Bound connection setup as well as the call. Lack of a reply is not
    // permission to fall back to executing a file or another notification API.
    future::block_on(future::or(operation, async {
        async_io::Timer::after(Duration::from_secs(5)).await;
        Err(zbus::Error::InvalidReply)
    }))
}

pub fn notify(payload: &NotificationPayload) -> Result<(), AppError> {
    const SERVICE: &str = "org.freedesktop.Notifications";
    request(async {
        let bus = Connection::session().await?;
        let proxy = Proxy::new(&bus, SERVICE, "/org/freedesktop/Notifications", SERVICE).await?;
        let capabilities: Vec<String> = proxy.call("GetCapabilities", &()).await?;
        let escaped;
        let body = if capabilities.iter().any(|name| name == "body-markup") {
            escaped = payload
                .body
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            escaped.as_str()
        } else {
            payload.body.as_str()
        };
        let id: u32 = proxy
            .call(
                "Notify",
                &(
                    "PromptHub",
                    0u32,
                    "prompthub",
                    payload.title.as_str(),
                    body,
                    &[] as &[&str],
                    HashMap::<&str, Value<'_>>::new(),
                    -1i32,
                ),
            )
            .await?;
        if id == 0 {
            return Err(zbus::Error::InvalidReply);
        }
        Ok(())
    })
    .map_err(notification_error)
}

fn reveal_target(path: &Path) -> Result<(&'static str, String), AppError> {
    let info = path.symlink_metadata().map_err(|e| match e.kind() {
        io::ErrorKind::NotFound => AppError::not_found("Runtime path no longer exists"),
        _ => reveal_error(e.into()),
    })?;
    let method = if info.is_dir() {
        "ShowFolders"
    } else if info.is_file() {
        "ShowItems"
    } else {
        return Err(AppError::validation("Not a regular runtime path"));
    };
    let uri = reqwest::Url::from_file_path(path)
        .map_err(|_| AppError::validation("Invalid runtime path"))?;
    Ok((method, uri.into()))
}

pub fn reveal(path: &Path) -> Result<(), AppError> {
    const SERVICE: &str = "org.freedesktop.FileManager1";
    let (method, uri) = reveal_target(path)?;
    request(async {
        let bus = Connection::session().await?;
        let proxy = Proxy::new(&bus, SERVICE, "/org/freedesktop/FileManager1", SERVICE).await?;
        proxy.call(method, &([uri].as_slice(), "")).await
    })
    .map_err(reveal_error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prompthub_core::error::ErrorCode;
    use std::os::unix::fs::symlink;

    #[test]
    fn desktop_errors_distinguish_policy_from_a_missing_service() {
        let error = zbus::fdo::Error::AccessDenied("private detail".into()).into();
        assert_eq!(notification_error(error).code, ErrorCode::Unauthorized);
        let error = zbus::fdo::Error::ServiceUnknown("missing".into()).into();
        assert_eq!(
            notification_error(error).code,
            ErrorCode::CapabilityUnavailable
        );
        let error = io::Error::from(io::ErrorKind::PermissionDenied).into();
        assert_eq!(reveal_error(error).code, ErrorCode::Unauthorized);
    }

    #[test]
    fn file_manager_selects_files_without_opening_them_or_parsing_uri_fragments() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("data #1?.db");
        fs::write(&file, []).unwrap();
        let (method, uri) = reveal_target(&file).unwrap();
        assert_eq!(method, "ShowItems");
        assert!(uri.ends_with("/data%20%231%3F.db"));
        assert_eq!(reveal_target(temp.path()).unwrap().0, "ShowFolders");
        fs::remove_file(file.as_path()).unwrap();
        symlink(temp.path(), &file).unwrap();
        assert!(reveal_target(&file).is_err());
    }

    #[test]
    fn login_recognizes_only_the_exact_legacy_registration_for_this_installation() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("autostart");
        let login = Login::new(directory.clone(), Path::new("/usr/bin/prompthub")).unwrap();
        let path = directory.join("PromptHub.desktop");
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&directory)
            .unwrap();
        let old = "[Desktop Entry]\nType=Application\nVersion=1.0\nName=PromptHub\n\
                   Comment=PromptHub startup script\nExec=/usr/bin/prompthub \n\
                   StartupNotify=false\nTerminal=false";
        fs::File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .unwrap()
            .write_all(old.as_bytes())
            .unwrap();
        assert!(login.status().unwrap());
        assert!(login.set(true).unwrap());
        assert_eq!(fs::read_to_string(&path).unwrap(), old);
        let other = old.replace("/usr/bin/prompthub", "/opt/prompt-hub-2");
        fs::write(&path, &other).unwrap();
        assert_eq!(login.set(false).unwrap_err().code, ErrorCode::Conflict);
        assert_eq!(fs::read_to_string(&path).unwrap(), other);
    }

    #[test]
    fn login_round_trips_a_single_exec_argument_and_preserves_foreign_entries() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("autostart");
        let login = Login::new(directory.clone(), Path::new(r#"/opt/P $x%f"\.AppImage"#)).unwrap();
        assert!(!login.status().unwrap());
        assert!(!directory.exists());
        assert!(login.set(true).unwrap());
        let path = directory.join("PromptHub.desktop");
        let entry = fs::read_to_string(&path).unwrap();
        assert!(entry.contains(r#"Exec="/opt/P \\$x%%f\\"\\\\.AppImage""#));
        assert!(login.set(true).unwrap());
        assert!(!login.set(false).unwrap());
        assert!(!path.exists());

        fs::write(&path, "Exec=/other").unwrap();
        for enabled in [true, false] {
            assert_eq!(login.set(enabled).unwrap_err().code, ErrorCode::Conflict);
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), "Exec=/other");
        let foreign = root.path().join("elsewhere");
        fs::rename(&path, &foreign).unwrap();
        symlink(&foreign, &path).unwrap();
        assert_eq!(login.set(false).unwrap_err().code, ErrorCode::Conflict);
        assert!(path.is_symlink());
        assert_eq!(fs::read_to_string(&foreign).unwrap(), "Exec=/other");
        assert!(Login::new(directory, Path::new("/opt/bad\nHidden=true")).is_err());
    }
}
