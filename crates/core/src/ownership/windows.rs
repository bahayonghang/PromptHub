use std::ffi::{CStr, CString};
use std::io;
use std::mem::{size_of, MaybeUninit};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::{null_mut, NonNull};

use windows_sys::Win32::Foundation::{GetLastError, LocalFree, ERROR_ALREADY_EXISTS};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidA, ConvertStringSecurityDescriptorToSecurityDescriptorA, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    GetTokenInformation, TokenUser, SECURITY_ATTRIBUTES, SECURITY_MAX_SID_SIZE, TOKEN_QUERY,
    TOKEN_USER,
};
use windows_sys::Win32::System::Threading::{CreateMutexW, GetCurrentProcess, OpenProcessToken};

use crate::error::AppError;

pub(super) type Handle = OwnedHandle;

// Both SID conversion functions return LocalAlloc memory.
struct LocalMemory(NonNull<std::ffi::c_void>);

impl Drop for LocalMemory {
    fn drop(&mut self) {
        unsafe { LocalFree(self.0.as_ptr()) };
    }
}

pub(super) fn user_id() -> Result<String, AppError> {
    token_user_sid()
        .map_err(|e| AppError::io(format!("Cannot identify the current Windows user: {e}")))
}

fn token_user_sid() -> io::Result<String> {
    // GetTokenInformation writes a TOKEN_USER and its variable-sized SID into
    // the same aligned buffer. The SID is valid until the buffer goes away.
    #[repr(C)]
    struct TokenBuffer {
        info: TOKEN_USER,
        sid: [u8; SECURITY_MAX_SID_SIZE as usize],
    }
    let mut token = null_mut();
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    let mut user = MaybeUninit::<TokenBuffer>::uninit();
    let mut written = 0;
    if unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            user.as_mut_ptr().cast(),
            size_of::<TokenBuffer>() as u32,
            &mut written,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let mut text = null_mut();
    if unsafe { ConvertSidToStringSidA((*user.as_ptr()).info.User.Sid, &mut text) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let _memory = LocalMemory(NonNull::new(text.cast()).expect("converted SID"));
    Ok(unsafe { CStr::from_ptr(text.cast()) }
        .to_string_lossy()
        .into_owned())
}

pub(crate) fn with_user_security<T>(
    user: &str,
    create: impl FnOnce(&mut SECURITY_ATTRIBUTES) -> io::Result<T>,
) -> io::Result<T> {
    let acl = CString::new(format!("O:{user}D:P(A;;GA;;;{user})")).expect("SID is ASCII");
    let mut descriptor = null_mut();
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorA(
            acl.as_ptr().cast(),
            SDDL_REVISION_1,
            &mut descriptor,
            null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let descriptor = LocalMemory(NonNull::new(descriptor).expect("converted security descriptor"));
    let mut attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0.as_ptr(),
        bInheritHandle: 0,
    };
    create(&mut attributes)
}

pub(super) fn try_acquire(user: &str, id: &str) -> io::Result<Option<Handle>> {
    with_user_security(user, |attributes| {
        let name: Vec<u16> = format!("Global\\PromptHub.Database.{id}\0")
            .encode_utf16()
            .collect();
        // Atomically create-or-open. Only the creator keeps its handle. This
        // process-lifetime mutex works across threads and Windows logon sessions,
        // and the kernel removes it when the last handle closes, including a crash.
        let raw = unsafe { CreateMutexW(attributes, 0, name.as_ptr()) };
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        let existing = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        let handle = unsafe { Handle::from_raw_handle(raw) };
        Ok((!existing).then_some(handle))
    })
}
