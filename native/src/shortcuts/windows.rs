//! RegisterHotKey(None, ...) posts to the registering thread, not the GPUI
//! window. Keep registration, message delivery and teardown on that thread.
use std::{
    sync::{Arc, Mutex, Weak, mpsc},
    thread::{self, JoinHandle},
};

use nsh_core::keymap::Keystroke;
use prompthub_core::{
    error::AppError,
    services::window::{PlatformFeature, capability_unavailable_error},
};
use tokio::sync::mpsc::UnboundedSender;
use windows::Win32::{
    Foundation::{ERROR_ACCESS_DENIED, ERROR_HOTKEY_ALREADY_REGISTERED, LPARAM, WPARAM},
    System::Threading::GetCurrentThreadId,
    UI::{
        Input::KeyboardAndMouse::{
            MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey,
            UnregisterHotKey,
        },
        WindowsAndMessaging::{
            GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_APP, WM_HOTKEY,
            WM_QUIT,
        },
    },
};

use super::{
    globals::Hotkeys,
    plan::{Action, Plan},
};

fn unavailable() -> AppError {
    capability_unavailable_error(PlatformFeature::Shortcuts)
}

pub fn registration_error(code: windows::core::HRESULT) -> AppError {
    if code == ERROR_HOTKEY_ALREADY_REGISTERED.to_hresult() {
        AppError::conflict("The global shortcut is in use")
    } else if code == ERROR_ACCESS_DENIED.to_hresult() {
        AppError::unauthorized("Windows denied shortcut registration")
    } else {
        unavailable()
    }
}

struct Lease(i32);

impl Lease {
    fn register(id: i32, stroke: Keystroke) -> Result<Self, AppError> {
        let vk = stroke.key.virtual_key().ok_or_else(unavailable)?;
        let m = stroke.modifiers;
        let mut flags = MOD_NOREPEAT;
        for (held, flag) in [
            (m.ctrl, MOD_CONTROL),
            (m.alt, MOD_ALT),
            (m.shift, MOD_SHIFT),
            (m.cmd, MOD_WIN),
        ] {
            if held {
                flags |= flag;
            }
        }
        // SAFETY: no borrowed handles or pointers; the lease is thread-local.
        unsafe { RegisterHotKey(None, id, flags, vk.into()) }
            .map_err(|error| registration_error(error.code()))?;
        Ok(Self(id))
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        // SAFETY: this lease owns exactly this registration on the current thread.
        let _ = unsafe { UnregisterHotKey(None, self.0) };
    }
}

struct Request {
    plan: Arc<Plan>,
    reply: mpsc::Sender<Result<(), AppError>>,
}

pub struct Listener {
    id: u32,
    worker: Option<JoinHandle<()>>,
    pending: Weak<Mutex<Option<Request>>>,
}

impl Listener {
    pub fn start(sender: UnboundedSender<Action>) -> Result<Self, AppError> {
        let (ready, started) = mpsc::channel();
        let inbox = Arc::new(Mutex::new(None::<Request>));
        let pending = Arc::downgrade(&inbox);
        let worker = thread::Builder::new()
            .name("PromptHub shortcuts".into())
            .spawn(move || {
                let mut keys = Hotkeys::default();
                let mut message = MSG::default();
                // SAFETY: create this thread's message queue before publishing its id.
                let id = unsafe {
                    let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
                    GetCurrentThreadId()
                };
                if ready.send(id).is_err() {
                    return;
                }
                // SAFETY: the queue is local and message is writable for each call.
                while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
                    // A full queue can reject even WM_QUIT. In that case the
                    // first pending message still releases all registrations.
                    if Arc::weak_count(&inbox) == 0 {
                        break;
                    }
                    match message.message {
                        WM_APP => {
                            let request = inbox.lock().unwrap().take();
                            if let Some(Request { plan, reply }) = request {
                                let _ = reply.send(keys.replace(&plan, Lease::register));
                            }
                        }
                        WM_HOTKEY => {
                            if let Some(action) = keys.action(message.wParam.0 as i32)
                                && sender.send(action).is_err()
                            {
                                break;
                            }
                        }
                        _ => {}
                    }
                }
            })
            .map_err(|_| unavailable())?;
        let id = started.recv().map_err(|_| unavailable())?;
        Ok(Self {
            id,
            worker: Some(worker),
            pending,
        })
    }

    fn post(&self, message: u32) -> Result<(), AppError> {
        // SAFETY: the message carries no pointers or cross-thread ownership.
        unsafe { PostThreadMessageW(self.id, message, WPARAM(0), LPARAM(0)) }
            .map_err(|_| unavailable())
    }

    pub fn replace(&mut self, plan: Arc<Plan>) -> Result<(), AppError> {
        let (reply, result) = mpsc::channel();
        {
            let inbox = self.pending.upgrade().ok_or_else(unavailable)?;
            let mut pending = inbox.lock().map_err(|_| unavailable())?;
            // Post under the lock: a failed wake never leaves a stale job,
            // and a successful wake observes the matching request.
            self.post(WM_APP)?;
            *pending = Some(Request { plan, reply });
        }
        result.recv().map_err(|_| unavailable())?
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.pending = Weak::new();
        if let Some(worker) = self.worker.take()
            && (worker.is_finished() || self.post(WM_QUIT).is_ok())
        {
            let _ = worker.join();
        }
    }
}
