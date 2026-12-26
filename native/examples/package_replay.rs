//! Isolated installed-format qualification only. Not linked into the desktop.
//! Preparation signs the two audited build receipts with a one-use key. The
//! receiving executable has to be built separately with just its public half.
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use prompthub_core::{identity, ownership, services::updater::parse_version};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    process::Command,
};

type Result<T, E = Box<dyn std::error::Error>> = std::result::Result<T, E>;
type Pair = [String; 3];
const LIMIT: u64 = 512 * 1024 * 1024;
#[cfg(windows)]
const FILES: [&str; 3] = ["prompthub.exe", "prompthub-helper.exe", "invoke.py"];
#[cfg(unix)]
const FILES: [&str; 3] = ["prompthub", "prompthub-helper", "invoke.py"];
#[cfg(windows)]
const FORMATS: [&str; 2] = ["nsis", "msi"];
#[cfg(target_os = "macos")]
const FORMATS: [&str; 2] = ["app", "dmg"];
#[cfg(target_os = "linux")]
const FORMATS: [&str; 2] = ["deb", "appimage"];

#[cfg(target_os = "macos")]
#[path = "package_replay/macos.rs"]
mod platform;
#[cfg(target_os = "linux")]
#[path = "package_replay/linux.rs"]
mod platform;

fn ephemeral() -> SigningKey {
    let mut seed = [0; 32];
    getrandom::fill(&mut seed).expect("OS entropy");
    SigningKey::from_bytes(&seed)
}

fn pinned(path: &Path) -> Result<File> {
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};
        options
            .share_mode(FILE_SHARE_READ.0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0);
    }
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err("Expected an ordinary file".into());
    }
    Ok(file)
}

fn digest(file: &File) -> Result<String> {
    let mut hash = Sha256::new();
    if io::copy(&mut file.take(LIMIT + 1), &mut hash)? > LIMIT {
        return Err("Oversize payload".into());
    }
    Ok(hex::encode(hash.finalize()))
}

fn pair(root: &Path) -> Result<Pair> {
    let mut hashes = Pair::default();
    for (name, hash) in FILES.iter().zip(&mut hashes) {
        *hash = digest(&pinned(&root.join(name))?)?;
    }
    Ok(hashes)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Release {
    app: String,
    channel: String,
    os: String,
    arch: String,
    protocol: u8,
    package: String,
    previous: String,
    previous_package: String,
    version: String,
    from: Pair,
    to: Pair,
    size: u64,
    sha256: String,
}

impl Release {
    fn new(
        kind: &str,
        version: &str,
        previous_package: String,
        from: Pair,
        to: Pair,
        path: &Path,
    ) -> Result<Self> {
        let file = pinned(path)?;
        Ok(Self {
            app: identity::APPLICATION_ID.into(),
            channel: "stable".into(),
            os: std::env::consts::OS.into(),
            arch: std::env::consts::ARCH.into(),
            protocol: 1,
            package: kind.into(),
            previous: identity::VERSION.into(),
            previous_package,
            version: version.into(),
            from,
            to,
            size: file.metadata()?.len(),
            sha256: digest(&file)?,
        })
    }
}

struct Checked {
    release: Release,
    path: PathBuf,
    _pin: File,
}

fn check(key: &VerifyingKey, kind: &str, signed: &[u8], path: &Path) -> Result<Checked> {
    let (signature, bytes) = signed.split_at_checked(64).ok_or("Short envelope")?;
    key.verify_strict(bytes, &Signature::from_slice(signature)?)?;
    let release: Release = serde_json::from_slice(bytes)?;
    let version = parse_version(&release.version).map_err(|_| "Bad version")?;
    let current = parse_version(identity::VERSION).map_err(|_| "Bad baseline")?;
    if !FORMATS.contains(&kind)
        || release.app != identity::APPLICATION_ID
        || release.channel != "stable"
        || release.os != std::env::consts::OS
        || release.arch != std::env::consts::ARCH
        || release.protocol != 1
        || release.package != kind
        || release.previous != identity::VERSION
        || release.version != version.to_string()
        || version <= current
        || !version.pre.is_empty()
        || !version.build.is_empty()
        || release
            .from
            .iter()
            .chain(&release.to)
            .chain([&release.previous_package])
            .any(|hash| hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()))
        || !(1..=LIMIT).contains(&release.size)
    {
        return Err("Wrong release, pair or platform".into());
    }
    let file = pinned(path)?;
    if file.metadata()?.len() != release.size || digest(&file)? != release.sha256 {
        return Err("Damaged package".into());
    }
    Ok(Checked {
        release,
        path: path.canonicalize()?,
        _pin: file,
    })
}

fn prepare(before: &Path, after: &Path) -> Result<()> {
    let key = ephemeral();
    let manifest = |root: &Path| -> Result<serde_json::Value> {
        let data = serde_json::from_reader(pinned(&root.join("manifest.json"))?)?;
        Ok(data)
    };
    let old = manifest(before)?;
    let new = manifest(after)?;
    for kind in FORMATS {
        let receipt = |root: &Path, data: &serde_json::Value| -> Result<(Pair, PathBuf, String)> {
            let rows = data["artifacts"].as_array().ok_or("No receipts")?;
            let row = rows
                .iter()
                .find(|r| r["package"] == kind)
                .ok_or("Missing format")?;
            let hashes = pair(&root.join(kind))?;
            let name = row["file"].as_str().ok_or("Missing file")?;
            let path = root.join(name);
            if data["reference"] != false
                || path.parent() != Some(root)
                || row["sha256"] != digest(&pinned(&path)?)?
                || FILES
                    .iter()
                    .zip(&hashes)
                    .any(|(file, sha)| row["payload"][*file] != sha.as_str())
            {
                return Err("Receipt does not describe these bytes".into());
            }
            Ok((
                hashes,
                path,
                row["sha256"].as_str().ok_or("Missing digest")?.into(),
            ))
        };
        let (from, _, previous_package) = receipt(before, &old)?;
        let (to, path, _) = receipt(after, &new)?;
        let version = new["version"].as_str().ok_or("No release version")?;
        if old["version"] != identity::VERSION || from.iter().zip(&to).any(|(a, b)| a == b) {
            return Err("Unchanged or mismatched release component".into());
        }
        let release = Release::new(kind, version, previous_package, from, to, &path)?;
        let bytes = serde_json::to_vec(&release)?;
        let signed = [key.sign(&bytes).to_bytes().as_slice(), &bytes].concat();
        check(&key.verifying_key(), kind, &signed, &path)?;
        fs::write(after.join(format!("{kind}.phs")), signed)?;
    }
    println!("{}", hex::encode(key.verifying_key().to_bytes()));
    Ok(())
}

fn apply(checked: Checked, install: &Path) -> Result<()> {
    if !cfg!(any(
        all(windows, target_arch = "x86_64"),
        all(target_os = "linux", target_arch = "x86_64"),
        all(
            target_os = "macos",
            any(target_arch = "aarch64", target_arch = "x86_64")
        )
    )) || ownership::isolated_base()
        .map_err(|_| "Invalid root")?
        .is_some()
        || std::env::var_os("PROMPTHUB_TEST_INSTALL_ROOT").is_some()
        || !install.is_absolute()
    {
        return Err("Only a supported installed disposable account without overrides".into());
    }
    let root = ownership::app_base(None).map_err(|_| "No data root")?;
    let owner = ownership::try_acquire(&root)
        .map_err(|_| "Cannot check owner")?
        .ok_or("Exit desktop, tray and helper first")?;
    #[cfg(windows)]
    let program = activate(&checked, install)?;
    #[cfg(unix)]
    let program = {
        let scratch = tempfile::tempdir()?;
        let package = checked.copy_verified(scratch.path())?;
        platform::activate(&checked.release, &package, install)?
    };
    drop(owner);
    Command::new(&program)
        .current_dir(program.parent().ok_or("Missing program directory")?)
        .spawn()?;
    Ok(())
}

#[cfg(unix)]
impl Checked {
    // Installer tools reopen their inputs by name. Give them a private
    // verified copy, not a path that could have changed after the check.
    fn copy_verified(&self, root: &Path) -> Result<PathBuf> {
        use std::io::Seek;
        let path = root.join(self.path.file_name().ok_or("Missing package name")?);
        let mut input = &self._pin;
        input.rewind()?;
        let mut file = File::create_new(&path)?;
        io::copy(&mut input.take(self.release.size + 1), &mut file)?;
        file.sync_all()?;
        drop(file);
        if digest(&pinned(&path)?)? != self.release.sha256 {
            return Err("Package changed during staging".into());
        }
        Ok(path)
    }
}

#[cfg(windows)]
fn activate(checked: &Checked, install: &Path) -> Result<PathBuf> {
    if pair(install)? != checked.release.from {
        return Err("Not the exact installed starting pair".into());
    }
    let status = match checked.release.package.as_str() {
        "msi" => Command::new(r"C:\Windows\System32\msiexec.exe")
            .arg("/i")
            .arg(&checked.path)
            .args(["/qn", "/norestart"])
            .status()?,
        "nsis" => Command::new(&checked.path).arg("/S").status()?,
        _ => return Err("Unsupported package".into()),
    };
    if !status.success() || pair(install)? != checked.release.to {
        return Err("Activation failed; stop and inspect the installation".into());
    }
    Ok(install.join(FILES[0]))
}

fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if let [mode, before, after] = &args[..]
        && mode == "prepare"
    {
        return prepare(Path::new(before), Path::new(after));
    }
    let [mode, kind, signature, path, rest @ ..] = &args[..] else {
        return Err("Expected prepare BEFORE AFTER, check FORMAT PHS FILE, or apply-disposable FORMAT PHS FILE INSTALLDIR".into());
    };
    let mut raw = [0; 32];
    hex::decode_to_slice(
        option_env!("PROMPTHUB_INSTALL_TEST_KEY").ok_or("No fixture trust")?,
        &mut raw,
    )?;
    let key = VerifyingKey::from_bytes(&raw)?;
    let mut signed = Vec::new();
    pinned(Path::new(signature))?
        .take(16385)
        .read_to_end(&mut signed)?;
    if key.is_weak() || signed.len() > 16384 {
        return Err("Invalid test trust or envelope".into());
    }
    let checked = check(&key, kind, &signed, Path::new(path))?;
    match (mode.as_str(), rest) {
        ("check", []) => {
            println!("Verified {kind} {}", checked.release.version);
            Ok(())
        }
        ("apply-disposable", [install]) => apply(checked, Path::new(install)),
        _ => Err("No installation requested".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_signed_installer_is_not_interchangeable_with_a_different_target_or_pair() {
        let dir = tempfile::tempdir().unwrap();
        let artifact = dir.path().join("PromptHub.msi");
        fs::write(&artifact, b"disposable payload").unwrap();
        let key = ephemeral();
        let pair = ["a".repeat(64), "b".repeat(64), "c".repeat(64)];
        let [other, target] = FORMATS;
        let mut release = Release::new(
            target,
            "1.0.1",
            "d".repeat(64),
            pair.clone(),
            pair,
            &artifact,
        )
        .unwrap();
        let verify = |release: &Release, kind: &str| {
            let bytes = serde_json::to_vec(release).unwrap();
            let signed = [key.sign(&bytes).to_bytes().as_slice(), &bytes].concat();
            check(&key.verifying_key(), kind, &signed, &artifact)
        };
        let valid = verify(&release, target).unwrap();
        assert_eq!(valid.release.version, "1.0.1");
        drop(valid);
        assert!(verify(&release, other).is_err());
        for version in ["1.0.0", "0.9.9", "1.0.2-alpha", "v1.0.1"] {
            release.version = version.to_owned();
            assert!(verify(&release, target).is_err());
        }
        release.version = "1.0.1".to_owned();
        release.to[1].clear();
        assert!(verify(&release, target).is_err());
        release.to[1] = "b".repeat(64);
        fs::write(&artifact, b"tampered!! payload").unwrap();
        assert!(verify(&release, target).is_err());
    }
}
