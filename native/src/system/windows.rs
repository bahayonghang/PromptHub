use std::{os::windows::ffi::OsStrExt, path::Path, ptr::null_mut};

use prompthub_core::{
    error::AppError,
    identity::APPLICATION_ID,
    services::window::{self, NotificationPayload, PlatformFeature},
};
use windows::{
    UI::Notifications::{
        NotificationSetting, ToastNotification, ToastNotificationManager, ToastTemplateType,
    },
    Win32::{
        Foundation::{
            E_ACCESSDENIED, ERROR_ACCESS_DENIED, ERROR_ACCESS_DISABLED_BY_POLICY,
            ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_NOT_SUPPORTED, ERROR_SUCCESS,
            ERROR_TRANSACTIONAL_CONFLICT, WIN32_ERROR,
        },
        Storage::FileSystem::{CommitTransaction, CreateTransaction},
        System::{
            Registry::{
                HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE,
                REG_SZ, REG_VALUE_TYPE, RegCreateKeyTransactedW, RegDeleteValueW, RegOpenKeyExW,
                RegQueryValueExW, RegSetValueExW,
            },
            WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
        },
        UI::{
            Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems, ShellExecuteW},
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::{Error, HSTRING, Owned, PCWSTR, w},
};

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const NAME: PCWSTR = w!("PromptHub");
// Run commands must fit in 260 UTF-16 units, plus the REG_SZ terminator.
const MAX_BYTES: usize = 261 * 2;

pub fn login_command(exe: &Path) -> Result<Vec<u8>, AppError> {
    let units = exe.as_os_str().encode_wide();
    if !exe.is_absolute() || units.clone().any(|c| c == 0 || c == 34) {
        return Err(AppError::validation("Invalid login executable path"));
    }
    let command: Vec<_> = [34u16]
        .into_iter()
        .chain(units)
        .chain([34, 0])
        .flat_map(u16::to_le_bytes)
        .collect();
    if command.len() > MAX_BYTES {
        return Err(window::capability_unavailable_error(
            PlatformFeature::AutoLaunch,
        ));
    }
    Ok(command)
}

fn conflict() -> AppError {
    AppError::conflict("The PromptHub login entry belongs to another installation")
}

pub fn check_login(expected: &[u8], kind: REG_VALUE_TYPE, value: &[u8]) -> Result<(), AppError> {
    if kind == REG_SZ && value == expected {
        Ok(())
    } else {
        Err(conflict())
    }
}

fn registry_result(status: WIN32_ERROR) -> Result<(), AppError> {
    match status {
        ERROR_SUCCESS => Ok(()),
        ERROR_ACCESS_DENIED | ERROR_ACCESS_DISABLED_BY_POLICY => {
            Err(AppError::unauthorized("Login access denied"))
        }
        ERROR_TRANSACTIONAL_CONFLICT | ERROR_MORE_DATA => Err(conflict()),
        ERROR_NOT_SUPPORTED => Err(window::capability_unavailable_error(
            PlatformFeature::AutoLaunch,
        )),
        _ => Err(AppError::io("Cannot access the login entry")),
    }
}

fn registered(key: HKEY, command: &[u8]) -> Result<bool, AppError> {
    let mut bytes = [0; MAX_BYTES];
    let mut size = bytes.len() as u32;
    let mut kind = REG_VALUE_TYPE::default();
    // Read the name, type and exact bytes together. Never enumerate Run or
    // normalize a foreign command line into one we would later delete.
    let status = unsafe {
        RegQueryValueExW(
            key,
            NAME,
            None,
            Some(&mut kind),
            Some(bytes.as_mut_ptr()),
            Some(&mut size),
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(false);
    }
    registry_result(status)?;
    check_login(command, kind, &bytes[..size as usize])?;
    Ok(true)
}

fn current_command() -> Result<Vec<u8>, AppError> {
    let path = std::env::current_exe().map_err(|_| AppError::io("Cannot locate PromptHub"))?;
    login_command(&path)
}

pub fn login_status() -> Result<bool, AppError> {
    let command = current_command()?;
    let mut key = HKEY::default();
    let status = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, RUN, None, KEY_QUERY_VALUE, &mut key) };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(false);
    }
    registry_result(status)?;
    let key = unsafe { Owned::new(key) };
    registered(*key, &command)
}

pub fn set_login(enabled: bool) -> Result<bool, AppError> {
    let command = current_command()?;
    // Recheck ownership and change the value in one registry transaction. A
    // page-load snapshot cannot authorize overwriting an intervening writer.
    // Closing an uncommitted transaction rolls it back, including a new key.
    let transaction = unsafe {
        Owned::new(
            CreateTransaction(null_mut(), null_mut(), 0, 0, 0, 0, PCWSTR::null())
                .map_err(|_| window::capability_unavailable_error(PlatformFeature::AutoLaunch))?,
        )
    };
    let mut key = HKEY::default();
    registry_result(unsafe {
        RegCreateKeyTransactedW(
            HKEY_CURRENT_USER,
            RUN,
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_QUERY_VALUE | KEY_SET_VALUE,
            None,
            &mut key,
            None,
            *transaction,
            None,
        )
    })?;
    let key = unsafe { Owned::new(key) };
    let previous = registered(*key, &command)?;
    if previous != enabled {
        registry_result(unsafe {
            if enabled {
                RegSetValueExW(*key, NAME, None, REG_SZ, Some(&command))
            } else {
                RegDeleteValueW(*key, NAME)
            }
        })?;
    }
    drop(key);
    if previous != enabled {
        unsafe { CommitTransaction(*transaction) }
            .map_err(|_| AppError::io("Cannot commit the login entry"))?;
    }
    drop(transaction);
    login_status()
}

struct Apartment;

impl Apartment {
    fn enter() -> windows::core::Result<Self> {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() };
    }
}

pub fn permission(setting: NotificationSetting) -> Result<(), AppError> {
    match setting {
        NotificationSetting::Enabled => Ok(()),
        NotificationSetting::DisabledForApplication
        | NotificationSetting::DisabledForUser
        | NotificationSetting::DisabledByGroupPolicy => {
            Err(window::notification_permission_denied())
        }
        _ => Err(window::capability_unavailable_error(
            PlatformFeature::Notifications,
        )),
    }
}

fn notification_error(error: Error) -> AppError {
    if error.code() == E_ACCESSDENIED
        || error.code() == ERROR_ACCESS_DISABLED_BY_POLICY.to_hresult()
    {
        window::notification_permission_denied()
    } else {
        window::capability_unavailable_error(PlatformFeature::Notifications)
    }
}

pub fn notify(payload: &NotificationPayload) -> Result<(), AppError> {
    let _apartment = Apartment::enter().map_err(notification_error)?;
    let notifier = ToastNotificationManager::CreateToastNotifierWithId(&APPLICATION_ID.into())
        .map_err(notification_error)?;
    permission(notifier.Setting().map_err(notification_error)?)?;
    let submit = || -> windows::core::Result<()> {
        let template =
            ToastNotificationManager::GetTemplateContent(ToastTemplateType::ToastText02)?;
        let nodes = template.GetElementsByTagName(&HSTRING::from("text"))?;
        for (index, value) in [(0, &payload.title), (1, &payload.body)] {
            let content = template.CreateTextNode(&HSTRING::from(value.as_str()))?;
            nodes.Item(index)?.AppendChild(&content)?;
        }
        notifier.Show(&ToastNotification::CreateToastNotification(&template)?)
    };
    submit().map_err(notification_error)
}

pub fn reveal(path: &Path) -> Result<(), AppError> {
    let unavailable = || AppError::capability_unavailable("Windows Explorer is unavailable");
    let _apartment = Apartment::enter().map_err(|_| unavailable())?;
    // Explorer does not consistently parse verbatim paths. Only hand it a
    // conventional spelling if it still resolves to the authorized object.
    let raw = path.to_str().ok_or_else(unavailable)?;
    let normal = raw.strip_prefix(r"\\?\").unwrap_or(raw);
    if Path::new(normal).canonicalize().as_deref().ok() != Some(path) {
        return Err(unavailable());
    }
    let wide = HSTRING::from(normal);
    if path.is_dir() {
        let result =
            unsafe { ShellExecuteW(None, w!("explore"), &wide, None, None, SW_SHOWNORMAL) };
        if result.0 as isize <= 32 {
            return Err(unavailable());
        }
        return Ok(());
    }
    // Reveal the database in Explorer; never invoke a file association.
    let item = unsafe { ILCreateFromPathW(&wide) };
    if item.is_null() {
        return Err(unavailable());
    }
    let result = unsafe { SHOpenFolderAndSelectItems(item, None, 0) };
    unsafe { ILFree(Some(item)) };
    result.map_err(|_| unavailable())
}
