//! Read-only immediate Windows Installer action. Built separately with rustc so
//! the MSI can check a machine without installing or running either payload.
use std::ffi::c_void;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr::null_mut;

const BUSY: &str = "Exit PromptHub (including its tray icon) and wait for the helper to finish before changing the installation.";
const CONFLICT: &str = "Another or incomplete PromptHub installation was found. Repair or uninstall it before continuing.";
const UNKNOWN: &str = "Unable to check running applications or installed copies of PromptHub. Setup stopped without changing the installation.";
const UNINSTALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
const NO_MORE_ITEMS: u32 = 259;
const KEY_READ: u32 = 0x20019;
const VIEW64: u32 = 0x100;
const VIEW32: u32 = 0x200;
const MACHINE: isize = -2147483646; // HKEY_LOCAL_MACHINE, sign extended on x64
const FILES: [(&str, &str); 3] = [
    ("prompthub.exe", "{7EFAE8F1-9E5A-5E73-9DA7-63FED6F40207}"),
    ("prompthub-helper.exe", "{7DA56BA9-2D5C-4AD8-944E-92B63689FE61}"),
    ("invoke.py", "{559308CA-F21D-4792-B179-A6F6B203FFEF}"),
];
type Check<T> = Result<T, &'static str>;

// PROCESSENTRY32W; only the name is needed, not access to each process.
#[repr(C)]
struct ProcessEntry {
    size: u32,
    usage: u32,
    pid: u32,
    heap: usize,
    module: u32,
    threads: u32,
    parent: u32,
    priority: i32,
    flags: u32,
    name: [u16; 260],
}

#[link(name = "kernel32")]
extern "system" {
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> *mut c_void;
    fn Process32FirstW(snapshot: *mut c_void, entry: *mut ProcessEntry) -> i32;
    fn Process32NextW(snapshot: *mut c_void, entry: *mut ProcessEntry) -> i32;
}

#[link(name = "advapi32")]
extern "system" {
    fn RegOpenCurrentUser(access: u32, key: *mut isize) -> u32;
    fn RegOpenKeyExW(key: isize, path: *const u16, options: u32, access: u32, out: *mut isize) -> u32;
    fn RegEnumKeyExW(
        key: isize, index: u32, name: *mut u16, length: *mut u32, reserved: *mut u32,
        class: *mut u16, class_len: *mut u32, time: *mut u64,
    ) -> u32;
    fn RegGetValueW(
        key: isize, subkey: *const u16, name: *const u16, flags: u32, kind: *mut u32,
        data: *mut u16, bytes: *mut u32,
    ) -> u32;
    fn RegCloseKey(key: isize) -> u32;
}

#[link(name = "msi")]
extern "system" {
    fn MsiGetPropertyW(msi: u32, name: *const u16, value: *mut u16, length: *mut u32) -> u32;
    fn MsiSetPropertyW(msi: u32, name: *const u16, value: *const u16) -> u32;
    fn MsiGetComponentPathW(
        product: *const u16, component: *const u16, path: *mut u16, length: *mut u32,
    ) -> i32;
    fn MsiEnumRelatedProductsW(code: *const u16, reserved: u32, index: u32, product: *mut u16) -> u32;
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain([0]).collect()
}

fn text(value: &[u16]) -> Check<String> {
    String::from_utf16(value).map_err(|_| UNKNOWN)
}

fn check_processes() -> Check<()> {
    // TH32CS_SNAPPROCESS includes hidden windows and other sessions. Never
    // request termination rights or send a close message to a running owner.
    unsafe {
        let handle = CreateToolhelp32Snapshot(2, 0);
        if handle == -1isize as *mut c_void {
            return Err(UNKNOWN);
        }
        let snapshot = OwnedHandle::from_raw_handle(handle);
        let mut entry: ProcessEntry = std::mem::zeroed();
        entry.size = std::mem::size_of::<ProcessEntry>() as u32;
        if Process32FirstW(snapshot.as_raw_handle(), &mut entry) == 0 {
            return Err(UNKNOWN);
        }
        loop {
            let len = entry.name.iter().position(|&ch| ch == 0).ok_or(UNKNOWN)?;
            let name = &entry.name[..len];
            for exe in ["prompthub.exe", "prompthub-native.exe", "prompthub-helper.exe"] {
                if name.len() == exe.len() && name.iter().zip(exe.bytes()).all(|(&ch, byte)| {
                    ch < 128 && (ch as u8).eq_ignore_ascii_case(&byte)
                }) {
                    return Err(BUSY);
                }
            }
            if Process32NextW(snapshot.as_raw_handle(), &mut entry) == 0 {
                return match std::io::Error::last_os_error().raw_os_error() {
                    Some(18) => Ok(()), // ERROR_NO_MORE_FILES
                    _ => Err(UNKNOWN),
                };
            }
        }
    }
}

struct Key(isize);

impl Drop for Key {
    fn drop(&mut self) {
        unsafe { RegCloseKey(self.0) };
    }
}

fn property(msi: u32, name: &str) -> Check<String> {
    let mut value = [0u16; 32768];
    let mut length = value.len() as u32;
    if unsafe { MsiGetPropertyW(msi, wide(name).as_ptr(), value.as_mut_ptr(), &mut length) } != 0 {
        return Err(UNKNOWN);
    }
    text(&value[..length as usize])
}

fn check_registration(product: &str, directory: &Path) -> Check<()> {
    // MSI may impersonate the caller. Do not use the server's cached HKCU.
    let mut user = 0;
    if unsafe { RegOpenCurrentUser(KEY_READ, &mut user) } != 0 {
        return Err(UNKNOWN);
    }
    let user = Key(user);
    let uninstall = wide(UNINSTALL);
    let display = wide("DisplayName");
    let mut buffer = [0u16; 32768];
    let mut found = false;
    for (root, view) in [(user.0, VIEW64), (user.0, VIEW32), (MACHINE, VIEW32), (MACHINE, VIEW64)] {
        let mut key = 0;
        match unsafe { RegOpenKeyExW(root, uninstall.as_ptr(), 0, KEY_READ | view, &mut key) } {
            0 => (),
            2 => continue, // No uninstall branch for this user/view.
            _ => return Err(UNKNOWN),
        }
        let key = Key(key);
        let mut name = [0u16; 256];
        for index in 0.. {
            let mut length = name.len() as u32;
            match unsafe {
                RegEnumKeyExW(key.0, index, name.as_mut_ptr(), &mut length, null_mut(),
                    null_mut(), null_mut(), null_mut())
            } {
                0 => (),
                NO_MORE_ITEMS => break,
                _ => return Err(UNKNOWN),
            }
            let mut read = |field: &[u16]| -> Check<String> {
                let mut bytes = std::mem::size_of_val(&buffer) as u32;
                // Read string values literally, through the same WOW64 view.
                let flags = 0x10000000 | 6 | (view << 8); // RRF_NOEXPAND | SZ | EXPAND_SZ
                match unsafe {
                    RegGetValueW(key.0, name.as_ptr(), field.as_ptr(), flags,
                        null_mut(), buffer.as_mut_ptr(), &mut bytes)
                } {
                    0 if bytes >= 2 => text(&buffer[..bytes as usize / 2 - 1]),
                    2 | 1630 => Ok(String::new()), // Missing or non-string.
                    _ => Err(UNKNOWN),
                }
            };
            let id = text(&name[..length as usize])?;
            let title = read(&display)?;
            if !id.eq_ignore_ascii_case("PromptHub") && !id.eq_ignore_ascii_case(product)
                && !title.eq_ignore_ascii_case("PromptHub")
            {
                continue;
            }
            if found || root != MACHINE || view != VIEW64 || !id.eq_ignore_ascii_case(product)
                || title != "PromptHub" || read(&wide("Publisher"))? != "prompthub"
                || Path::new(&read(&wide("InstallLocation"))?) != directory
                || read(&wide("UninstallString"))?.is_empty()
            {
                return Err(CONFLICT);
            }
            found = true;
        }
    }
    if found != !product.is_empty() {
        return Err(CONFLICT);
    }
    Ok(())
}

fn check_installation(msi: u32) -> Check<()> {
    let installed = !property(msi, "Installed")?.is_empty();
    // Permit removal of a damaged install, but never removal under a live owner.
    if installed && property(msi, "REMOVE")? == "ALL" {
        return Ok(());
    }
    let product = property(msi, if installed { "ProductCode" } else { "WIX_UPGRADE_DETECTED" })?;
    let upgrade = wide(&property(msi, "UpgradeCode")?);
    let mut related = [0u16; 39];
    let first = unsafe { MsiEnumRelatedProductsW(upgrade.as_ptr(), 0, 0, related.as_mut_ptr()) };
    if product.is_empty() {
        if first != NO_MORE_ITEMS {
            return Err(CONFLICT);
        }
    } else if first != 0 || !text(&related[..38])?.eq_ignore_ascii_case(&product)
        || unsafe { MsiEnumRelatedProductsW(upgrade.as_ptr(), 0, 1, related.as_mut_ptr()) } != NO_MORE_ITEMS
    {
        return Err(CONFLICT);
    }

    let target = property(msi, "INSTALLDIR")?;
    let directory = Path::new(&target);
    if !directory.is_absolute() {
        return Err(CONFLICT);
    }
    check_registration(&product, directory)?;
    let code = wide(&product);
    for (file, guid) in FILES {
        let path = directory.join(file);
        let exists = path.try_exists().map_err(|_| UNKNOWN)?;
        if product.is_empty() {
            if exists {
                return Err(CONFLICT);
            }
            continue;
        }
        let mut registered = [0u16; 32768];
        let mut length = registered.len() as u32;
        let state = unsafe {
            MsiGetComponentPathW(code.as_ptr(), wide(guid).as_ptr(), registered.as_mut_ptr(), &mut length)
        };
        // The original Tauri MSI had no adjacent launcher component.
        if file == "invoke.py" && state == -1 && !exists {
            continue;
        }
        if state != 3 || !path.is_file() || Path::new(&text(&registered[..length as usize])?) != path {
            return Err(CONFLICT);
        }
    }
    Ok(())
}

#[no_mangle]
pub extern "system" fn CheckPromptHub(msi: u32) -> u32 {
    if let Err(reason) = check_installation(msi).and_then(|_| check_processes()) {
        // The immediately following type-19 action reports the reason even in
        // a quiet installation log. Never include paths, PIDs or file contents.
        if unsafe { MsiSetPropertyW(msi, wide("PromptHubBlocked").as_ptr(), wide(reason).as_ptr()) } != 0 {
            return 1603;
        }
    }
    0
}
