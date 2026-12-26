use std::{
    fs::{self, File},
    io::{Read, Seek, Write},
    path::Path,
};

use object::{
    Architecture, Object, ObjectSection,
    read::{ReadCache, pe::PeFile64},
};
use sha2::{Digest, Sha256};

use super::{Failure, Release, Result, Updater, release::MAX_METADATA};

const FILES: [&str; 3] = ["prompthub-native.exe", "prompthub-helper.exe", "invoke.py"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    Downloading { received: u64, total: u64 },
    Verifying,
}

/// The directory is not selected until the owner exits. The supervisor reopens
/// the same content address, not an arbitrary path supplied by a feed.
pub struct Staged {
    pub(super) id: String,
    pub(super) release: Release,
}

impl Staged {
    pub fn version(&self) -> &str {
        self.release.version()
    }
}

pub(super) struct Slot {
    pub release: Release,
    // Pin both the directory and its contents through publication and spawn.
    _pins: Vec<File>,
}

pub(super) fn pin(path: &Path, directory: bool) -> Result<File> {
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows::Win32::Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
        };
        options
            .share_mode(FILE_SHARE_READ.0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0 | FILE_FLAG_BACKUP_SEMANTICS.0);
    }
    let file = options.open(path)?;
    let info = file.metadata()?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if info.file_attributes()
            & windows::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT.0
            != 0
        {
            return Err(Failure::Integrity);
        }
    }
    if (directory && !info.is_dir()) || (!directory && !info.is_file()) {
        return Err(Failure::Integrity);
    }
    Ok(file)
}

fn identity(file: &mut File, role: &str, version: &str) -> Result<()> {
    file.rewind()?;
    if role == "launcher" {
        let mut source = String::new();
        file.read_to_string(&mut source)
            .map_err(|_| Failure::Integrity)?;
        let expected = format!("HELPER_VERSION = \"{version}\"");
        if !source
            .lines()
            .filter(|line| line.starts_with("HELPER_VERSION "))
            .eq([expected])
        {
            return Err(Failure::Integrity);
        }
    } else {
        let cache = ReadCache::new(file);
        let pe = PeFile64::parse(&cache).map_err(|_| Failure::Integrity)?;
        let expected = format!("{role}:{version}");
        let section = pe.section_by_name(".phid").ok_or(Failure::Integrity)?;
        if pe.architecture() != Architecture::X86_64
            || section.size() != expected.len() as u64
            || section.data().map_err(|_| Failure::Integrity)? != expected.as_bytes()
        {
            return Err(Failure::Integrity);
        }
    }
    Ok(())
}

impl Updater {
    pub(super) fn inspect(&self, path: &Path, id: &str) -> Result<Slot> {
        let mut pins = vec![pin(path, true)?, pin(&path.join("release.phs"), false)?];
        let mut envelope = Vec::new();
        (&pins[1])
            .take(MAX_METADATA + 1)
            .read_to_end(&mut envelope)?;
        if envelope.len() as u64 > MAX_METADATA || hex::encode(Sha256::digest(&envelope)) != id {
            return Err(Failure::Integrity);
        }
        let release = self.verify(envelope)?;
        if fs::read_dir(path)?.count() != FILES.len() + 1 {
            return Err(Failure::Integrity);
        }
        let mut all = Sha256::new();
        let mut bytes = [0; 65536];
        for (part, name) in release.manifest.parts.iter().zip(FILES) {
            let mut file = pin(&path.join(name), false)?;
            if file.metadata()?.len() != part.size {
                return Err(Failure::Integrity);
            }
            let mut one = Sha256::new();
            loop {
                let len = file.read(&mut bytes)?;
                if len == 0 {
                    break;
                }
                all.update(&bytes[..len]);
                one.update(&bytes[..len]);
            }
            if hex::encode(one.finalize()) != part.sha256 {
                return Err(Failure::Integrity);
            }
            identity(&mut file, &part.role, release.version())?;
            pins.push(file);
        }
        if hex::encode(all.finalize()) != release.manifest.sha256 {
            return Err(Failure::Integrity);
        }
        Ok(Slot {
            release,
            _pins: pins,
        })
    }

    /// The package is a fixed sequence of three bounded files. No path,
    /// compression mode, installer command or URL is taken from the network.
    pub fn download(&self, release: Release, mut progress: impl FnMut(Progress)) -> Result<Staged> {
        let temp = tempfile::tempdir_in(&self.root)?;
        let total = release.size();
        let mut received = 0;
        let mut output = FILES
            .into_iter()
            .zip(&release.manifest.parts)
            .map(|(name, part)| Ok((File::create_new(temp.path().join(name))?, part.size)))
            .collect::<Result<Vec<_>>>()?;
        self.fetch(
            &format!("{}.phu", release.manifest.sha256),
            total,
            |mut data| {
                received += data.len() as u64;
                for (file, left) in &mut output {
                    if data.is_empty() {
                        break;
                    }
                    let len = data.len().min(*left as usize);
                    file.write_all(&data[..len])?;
                    *left -= len as u64;
                    data = &data[len..];
                }
                progress(Progress::Downloading { received, total });
                Ok(())
            },
        )?;
        if received != total {
            return Err(Failure::Transport);
        }
        progress(Progress::Verifying);
        for (file, _) in output {
            file.sync_all()?;
        }
        let mut envelope = File::create_new(temp.path().join("release.phs"))?;
        envelope.write_all(&release.envelope)?;
        envelope.sync_all()?;
        drop(envelope);
        let id = release.id();
        self.inspect(temp.path(), &id)?;
        let target = self.root.join(&id);
        if target.try_exists()? {
            self.inspect(&target, &id)?;
        } else {
            fs::rename(temp.path(), target)?;
        }
        Ok(Staged { id, release })
    }
}
