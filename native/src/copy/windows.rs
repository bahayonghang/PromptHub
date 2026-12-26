//! GPUI Fast 0.1.23 only logs a failed write. A successful SetClipboardData,
//! not posting a renderer command or reading back an old value, commits a copy.
use prompthub_core::error::AppError;
use windows::Win32::{
    Foundation::{GlobalFree, HANDLE, HGLOBAL},
    System::{
        DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
        Memory::{GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalUnlock},
        Ole::CF_UNICODETEXT,
    },
    UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
};

pub struct Staged {
    memory: Option<HGLOBAL>,
    open: bool,
}

fn unavailable() -> AppError {
    AppError::io("clipboard unavailable")
}

pub fn stage(text: &str) -> Result<Staged, AppError> {
    let size = (text.encode_utf16().count() + 1) * size_of::<u16>();
    // SAFETY: the unique movable allocation has room for every UTF-16 code
    // unit plus the terminator. No pointer survives GlobalUnlock.
    unsafe {
        // GlobalSize can exceed the requested size. Leave no uninitialized
        // tail for another process to read after the terminator.
        let memory = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, size).map_err(|_| unavailable())?;
        let mut staged = Staged {
            memory: Some(memory),
            open: false,
        };
        let ptr = GlobalLock(memory).cast::<u16>();
        if ptr.is_null() {
            return Err(unavailable());
        }
        for (index, unit) in text.encode_utf16().chain([0]).enumerate() {
            ptr.add(index).write(unit);
        }
        // Zero is also the normal return for releasing the last lock.
        let _ = GlobalUnlock(memory);
        // Workers do not own the UI message queue. Only borrow our own
        // foreground window, never NULL or another application's handle.
        let window = GetForegroundWindow();
        let mut process = 0;
        if GetWindowThreadProcessId(window, Some(&mut process)) == 0
            || process != std::process::id()
        {
            return Err(unavailable());
        }
        OpenClipboard(Some(window)).map_err(|_| unavailable())?;
        staged.open = true;
        Ok(staged)
    }
}

pub fn transfer(mut staged: Staged) -> Result<(), AppError> {
    let memory = staged.memory.expect("staged clipboard allocation");
    // SAFETY: stage opened the clipboard on this worker. Windows takes
    // ownership only on successful transfer; Drop handles all other paths.
    unsafe {
        EmptyClipboard().map_err(|_| unavailable())?;
        SetClipboardData(u32::from(CF_UNICODETEXT.0), Some(HANDLE(memory.0)))
            .map_err(|_| unavailable())?;
    }
    staged.memory = None;
    Ok(())
}

impl Drop for Staged {
    fn drop(&mut self) {
        // SAFETY: the guard tracks exactly the resources still owned here.
        unsafe {
            if self.open {
                let _ = CloseClipboard();
            }
            if let Some(memory) = self.memory.take() {
                let _ = GlobalFree(Some(memory));
            }
        }
    }
}
