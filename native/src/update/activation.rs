use std::{
    cmp::Ordering,
    fs::File,
    io::{Read, Write},
    path::Path,
    process::{Command, ExitCode},
    sync::atomic::{AtomicBool, Ordering as AtomicOrdering},
};

use prompthub_core::{identity, ownership};
use serde::{Deserialize, Serialize};

use super::{
    Channel, Failure, Result, Staged, Updater,
    package::{Slot, pin},
    release::valid_hash,
};

#[cfg(all(test, windows, feature = "update-fixture"))]
#[path = "replay.rs"]
mod replay;

const CURRENT: &str = "current.json";
const REQUEST: &str = "request.json";
const RESTART: u8 = 42;
static ARMED: AtomicBool = AtomicBool::new(false);

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Selection {
    current: String,
    // Never publish an unconfirmed selection without its recovery address.
    previous: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    from: String,
    to: String,
    channel: Channel,
}

fn exclusive(base: &Path) -> Result<ownership::Ownership> {
    ownership::try_acquire(base)
        .map_err(|_| Failure::Busy)?
        .ok_or(Failure::Busy)
}

impl Updater {
    fn write(&self, name: &str, value: &impl Serialize) -> Result<()> {
        let mut file = tempfile::NamedTempFile::new_in(&self.root)?;
        serde_json::to_writer(&mut file, value).map_err(|_| Failure::Install)?;
        file.flush()?;
        file.as_file().sync_all()?;
        file.persist(self.root.join(name))
            .map_err(|_| Failure::Install)?;
        Ok(())
    }

    fn read<T: serde::de::DeserializeOwned>(&self, name: &str) -> Result<T> {
        let mut bytes = Vec::new();
        pin(&self.root.join(name), false)?
            .take(1025)
            .read_to_end(&mut bytes)?;
        if bytes.len() > 1024 {
            return Err(Failure::Install);
        }
        serde_json::from_slice(&bytes).map_err(|_| Failure::Install)
    }

    fn slot(&self, id: &str) -> Result<Slot> {
        if !valid_hash(id) {
            return Err(Failure::Install);
        }
        self.inspect(&self.root.join(id), id)
    }

    fn confirm(&self, current: String) -> Result<()> {
        self.write(
            CURRENT,
            &Selection {
                current,
                previous: None,
            },
        )
    }

    /// The request is inert until a successful, explicit full exit. Neither
    /// a hidden window nor a process that crashed is permission to switch.
    pub fn request(&self, staged: Staged) -> Result<()> {
        let state: Selection = self.read(CURRENT)?;
        let slot = self.slot(&staged.id)?;
        if state.previous.is_some()
            || slot.release.compare(identity::VERSION)? != Ordering::Greater
            || self.slot(&state.current)?.release.version() != identity::VERSION
        {
            return Err(Failure::Install);
        }
        self.write(
            REQUEST,
            &Request {
                from: state.current,
                to: staged.id,
                channel: staged.release.manifest.channel,
            },
        )
    }

    /// Only the supervisor calls this, after wait() and after claiming the
    /// same canonical application root as the desktop and the offline helper.
    fn activate(&self, base: &Path, running: &str) -> Result<String> {
        let _owner = exclusive(base)?;
        let state: Selection = self.read(CURRENT)?;
        let request: Request = self.read(REQUEST)?;
        if state.current != running || state.previous.is_some() || request.from != running {
            return Err(Failure::Install);
        }
        let previous = self.slot(running)?;
        let next = self.slot(&request.to)?;
        if next.release.manifest.channel != request.channel
            || next.release.compare(previous.release.version())? != Ordering::Greater
        {
            return Err(Failure::Integrity);
        }
        let trial = Selection {
            current: request.to,
            previous: Some(state.current),
        };
        self.write(CURRENT, &trial)?;
        Ok(trial.current)
    }

    pub(super) fn recover(&self, base: &Path) -> Result<(String, bool)> {
        let _owner = exclusive(base)?;
        let state: Selection = self.read(CURRENT)?;
        if let Some(previous) = state.previous {
            let _slot = self.slot(&previous)?;
            self.confirm(previous.clone())?;
            Ok((previous, true))
        } else if valid_hash(&state.current) {
            Ok((state.current, false))
        } else {
            Err(Failure::Install)
        }
    }

    fn launch(&self, id: &str, failed: bool) -> Result<std::process::Child> {
        let _slot = self.slot(id)?;
        let directory = self.root.join(id);
        let mut command = Command::new(directory.join("prompthub-native.exe"));
        command
            .current_dir(&directory)
            .env("PROMPTHUB_MANAGED_SLOT", &directory)
            .env_remove("PROMPTHUB_UPDATE_FAILED");
        if failed {
            command.env("PROMPTHUB_UPDATE_FAILED", "1");
        }
        #[cfg(feature = "update-fixture")]
        command.env("PROMPTHUB_TEST_INSTALL_ROOT", &directory);
        Ok(command.spawn()?)
    }
}

/// The stable bootstrap owns only the program selection, never the library.
pub fn supervise() -> Result<()> {
    let exe = std::env::current_exe()?;
    let root = exe.parent().ok_or(Failure::Unavailable)?;
    let updater = Updater::configured(root)?;
    let base = crate::startup::base().map_err(|_| Failure::Unavailable)?;
    let guard = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join("supervisor.lock"))?;
    if guard.try_lock().is_err() {
        return match crate::startup::claim() {
            Ok(None) => Ok(()),
            _ => Err(Failure::Busy),
        };
    }
    let (mut id, mut failed) = updater.recover(&base)?;
    loop {
        let status = match updater.launch(&id, failed) {
            Ok(mut child) => child.wait()?,
            Err(error) => {
                let (previous, restored) = updater.recover(&base)?;
                if !restored {
                    return Err(error);
                }
                id = previous;
                failed = true;
                continue;
            }
        };
        let current: Selection = updater.read(CURRENT)?;
        if current.previous.is_some() {
            (id, failed) = updater.recover(&base)?;
            continue;
        }
        if status.code() != Some(i32::from(RESTART)) {
            return if status.success() {
                Ok(())
            } else {
                Err(Failure::Install)
            };
        }
        match updater.activate(&base, &id) {
            Ok(next) => {
                id = next;
                failed = false;
            }
            Err(Failure::Busy) => return Err(Failure::Busy),
            Err(_) => {
                (id, _) = updater.recover(&base)?;
                failed = true;
            }
        }
    }
}

/// Called by the managed child only after startup, helper bind and Settings load.
pub fn acknowledge() -> Result<()> {
    let updater = Updater::installed()?;
    let state: Selection = updater.read(CURRENT)?;
    if !valid_hash(&state.current)
        || updater
            .root
            .join(&state.current)
            .join("prompthub-native.exe")
            != std::env::current_exe()?
    {
        return Err(Failure::Install);
    }
    #[cfg(feature = "update-fixture")]
    updater.write(
        "owner.json",
        &serde_json::json!({"pid": std::process::id(), "version": identity::VERSION}),
    )?;
    if state.previous.is_some() {
        updater.confirm(state.current)?;
    }
    Ok(())
}

pub fn arm_restart(armed: bool) {
    ARMED.store(armed, AtomicOrdering::Release);
}

pub fn exit_code(code: ExitCode) -> ExitCode {
    if code == ExitCode::SUCCESS && ARMED.load(AtomicOrdering::Acquire) {
        ExitCode::from(RESTART)
    } else {
        code
    }
}
