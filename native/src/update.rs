//! Native release trust is separate from user preferences and Tauri configuration.
use std::path::{Path, PathBuf};

use ed25519_dalek::VerifyingKey;
use prompthub_core::ownership;

const TARGET: &str = "windows-x86_64-pair-v1";

mod activation;
pub use activation::{acknowledge, supervise};
mod package;
pub use package::{Progress, Staged};
mod release;
mod restart;
pub use restart::{arm_restart, exit_code};
mod transport;
pub use release::{Channel, Release};

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Failure {
    Unavailable,
    Transport,
    Blocked,
    Signature,
    Metadata,
    Integrity,
    Install,
    Busy,
}

type Result<T, E = Failure> = std::result::Result<T, E>;

#[cfg(test)]
mod tests;

impl From<std::io::Error> for Failure {
    fn from(_: std::io::Error) -> Self {
        Self::Install
    }
}

#[derive(Clone)]
pub struct Updater {
    root: PathBuf,
    key: VerifyingKey,
    source: Source,
}

#[derive(Clone)]
enum Source {
    #[cfg(not(feature = "update-fixture"))]
    Https(String),
    #[cfg(any(feature = "update-fixture", test))]
    Fixture,
}

fn public_key(value: Option<&str>) -> Result<VerifyingKey> {
    let mut bytes = [0; 32];
    hex::decode_to_slice(value.ok_or(Failure::Unavailable)?, &mut bytes)
        .map_err(|_| Failure::Unavailable)?;
    let key = VerifyingKey::from_bytes(&bytes).map_err(|_| Failure::Unavailable)?;
    if key.is_weak() || bytes.iter().all(|&byte| byte == bytes[0]) {
        return Err(Failure::Unavailable);
    }
    Ok(key)
}

#[cfg(not(feature = "update-fixture"))]
fn feed(host: Option<&str>) -> Result<Source> {
    let host = host.ok_or(Failure::Unavailable)?;
    if host.len() > 253
        || !host.contains('.')
        || host.parse::<std::net::IpAddr>().is_ok()
        || host.split('.').any(|label| {
            label.is_empty()
                || label.len() > 63
                || label.starts_with('-')
                || label.ends_with('-')
                || !label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                || matches!(
                    label,
                    "example" | "invalid" | "localhost" | "local" | "test" | "placeholder"
                )
        })
        || reqwest::Url::parse(&format!("https://{host}/"))
            .ok()
            .and_then(|u| u.domain().map(str::to_owned))
            .as_deref()
            != Some(host)
    {
        return Err(Failure::Unavailable);
    }
    Ok(Source::Https(format!("https://{host}/v1/{TARGET}")))
}

impl Updater {
    fn configured(root: &Path) -> Result<Self> {
        if !cfg!(all(windows, target_arch = "x86_64")) {
            return Err(Failure::Unavailable);
        }
        #[cfg(feature = "update-fixture")]
        let (key, source) = {
            let fixed =
                Path::new(option_env!("PROMPTHUB_FIXTURE_ROOT").ok_or(Failure::Unavailable)?);
            if !fixed.is_absolute()
                || root.canonicalize()? != fixed.canonicalize()?
                || ownership::isolated_base().ok().flatten().as_deref()
                    != Some(fixed.join("app").as_path())
            {
                return Err(Failure::Unavailable);
            }
            (
                public_key(option_env!("PROMPTHUB_FIXTURE_KEY"))?,
                Source::Fixture,
            )
        };
        #[cfg(not(feature = "update-fixture"))]
        let (key, source) = {
            if option_env!("PROMPTHUB_UPDATE_TARGET") != Some(TARGET)
                || !matches!(ownership::isolated_base(), Ok(None))
            {
                return Err(Failure::Unavailable);
            }
            (
                public_key(option_env!("PROMPTHUB_UPDATE_KEY"))?,
                feed(option_env!("PROMPTHUB_UPDATE_HOST"))?,
            )
        };
        Ok(Self {
            root: root.to_owned(),
            key,
            source,
        })
    }

    /// Only a desktop launched from a managed slot can request activation.
    pub fn installed() -> Result<Self> {
        let exe = std::env::current_exe()?;
        let slot = exe.parent().ok_or(Failure::Unavailable)?;
        let root = slot.parent().ok_or(Failure::Unavailable)?;
        let updater = Self::configured(root)?;
        if std::env::var_os("PROMPTHUB_MANAGED_SLOT").as_deref() != Some(slot.as_os_str()) {
            return Err(Failure::Unavailable);
        }
        Ok(updater)
    }
}
