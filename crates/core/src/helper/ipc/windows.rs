use std::io;
use std::os::windows::io::AsRawHandle;
use std::ptr::null_mut;

use tokio::net::windows::named_pipe::{
    ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions,
};
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Authorization::{
    ConvertStringSidToSidA, GetSecurityInfo, SE_KERNEL_OBJECT,
};
use windows_sys::Win32::Security::{EqualSid, OWNER_SECURITY_INFORMATION};

use crate::ownership::{platform::with_user_security, RootIdentity};

fn address(root: &RootIdentity) -> String {
    format!(r"\\.\pipe\PromptHub.Helper.{}", root.id)
}

fn instance(root: &RootIdentity, first: bool) -> io::Result<NamedPipeServer> {
    with_user_security(&root.user, |attributes| unsafe {
        ServerOptions::new()
            .first_pipe_instance(first)
            .reject_remote_clients(true)
            .create_with_security_attributes_raw(
                address(root),
                std::ptr::from_mut(attributes).cast(),
            )
    })
}

pub(super) struct Listener {
    root: RootIdentity,
    next: NamedPipeServer,
}

impl Listener {
    pub fn bind(root: &RootIdentity) -> io::Result<Self> {
        Ok(Self {
            next: instance(root, true)?,
            root: root.clone(),
        })
    }

    pub async fn accept(&mut self) -> io::Result<NamedPipeServer> {
        self.next.connect().await?;
        // Keep at least one server handle open until the owner exits.
        let next = instance(&self.root, false)?;
        Ok(std::mem::replace(&mut self.next, next))
    }
}

pub(super) async fn connect(root: &RootIdentity) -> io::Result<NamedPipeClient> {
    let client = loop {
        match ClientOptions::new().open(address(root)) {
            Err(error)
                if error.raw_os_error()
                    == Some(windows_sys::Win32::Foundation::ERROR_PIPE_BUSY as i32) =>
            {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            other => break other?,
        }
    };
    // The protected DACL authenticates clients. Verify the kernel object's
    // owner before sending prompt data to a server at this predictable name.
    let mut owner = null_mut();
    let mut descriptor = null_mut();
    let rc = unsafe {
        GetSecurityInfo(
            client.as_raw_handle(),
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            null_mut(),
            null_mut(),
            &mut descriptor,
        )
    };
    if rc != 0 {
        return Err(io::Error::from_raw_os_error(rc as i32));
    }
    let user = std::ffi::CString::new(root.user.as_str()).expect("current user SID");
    let mut expected = null_mut();
    let same_user = unsafe {
        let ok = ConvertStringSidToSidA(user.as_ptr().cast(), &mut expected) != 0;
        let equal = ok && !owner.is_null() && EqualSid(expected, owner) != 0;
        LocalFree(expected);
        LocalFree(descriptor);
        equal
    };
    if !same_user {
        return Err(io::Error::from(io::ErrorKind::PermissionDenied));
    }
    Ok(client)
}
