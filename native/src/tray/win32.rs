use super::{SHOW, Session, unavailable};
use prompthub_core::error::AppError;
use std::{
    cell::{Cell, RefCell},
    sync::atomic::Ordering,
};
use windows::{
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM},
        System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{HSTRING, PCWSTR, w},
};

const CLASS: PCWSTR = w!("PromptHub.Native.Tray");
const ID: u32 = 1;
const CALLBACK: u32 = WM_APP + 1;
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;
const PROBE: usize = 1;
const MENU_STOP: usize = 2;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Gesture {
    Show,
    Menu(i32, i32),
}

pub(crate) fn gesture(position: usize, event: isize) -> Option<Gesture> {
    if event as u32 >> 16 != ID {
        return None;
    }
    match event as u32 & 0xffff {
        WM_LBUTTONDBLCLK | NIN_KEYSELECT => Some(Gesture::Show),
        WM_CONTEXTMENU => Some(Gesture::Menu(
            position as i16 as i32,
            (position >> 16) as i16 as i32,
        )),
        _ => None,
    }
}

struct Icon {
    instance: HINSTANCE,
    taskbar_created: u32,
    data: NOTIFYICONDATAW,
}

impl Icon {
    fn register() -> Result<Self, AppError> {
        // SAFETY: this class and its hidden top-level window live on this thread.
        // A message-only window would miss the TaskbarCreated broadcast.
        unsafe {
            let instance = HINSTANCE(GetModuleHandleW(None).map_err(|_| unavailable())?.0);
            let taskbar_created = RegisterWindowMessageW(w!("TaskbarCreated"));
            let class = WNDCLASSW {
                hInstance: instance,
                lpszClassName: CLASS,
                lpfnWndProc: Some(window_proc),
                ..Default::default()
            };
            if taskbar_created == 0 || RegisterClassW(&class) == 0 {
                return Err(unavailable());
            }
            let mut tip = [0; 128];
            for (slot, unit) in tip.iter_mut().zip("PromptHub".encode_utf16()) {
                *slot = unit;
            }
            let mut icon = Self {
                instance,
                taskbar_created,
                data: NOTIFYICONDATAW {
                    cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                    uID: ID,
                    uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
                    uCallbackMessage: CALLBACK,
                    szTip: tip,
                    Anonymous: NOTIFYICONDATAW_0 {
                        uVersion: NOTIFYICON_VERSION_4,
                    },
                    ..Default::default()
                },
            };
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                CLASS,
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance),
                None,
            )
            .map_err(|_| unavailable())?;
            icon.data.hWnd = hwnd;
            // Vista and later accept a DWORD-aligned PNG as an icon resource.
            #[repr(align(4))]
            struct Png<const N: usize>([u8; N]);
            const PNG: &[u8] = &Png(*include_bytes!("../../../src-tauri/icons/32x32.png")).0;
            icon.data.hIcon = CreateIconFromResourceEx(
                PNG,
                true,
                0x0003_0000,
                GetSystemMetrics(SM_CXSMICON),
                GetSystemMetrics(SM_CYSMICON),
                LR_DEFAULTCOLOR,
            )
            // Copy the shared system icon so both paths own a destroyable handle.
            .or_else(|_| CopyIcon(LoadIconW(None, IDI_APPLICATION)?))
            .map_err(|_| unavailable())?;
            if SetTimer(Some(hwnd), PROBE, 5000, None) == 0 || !icon.add() {
                return Err(unavailable());
            }
            Ok(icon)
        }
    }

    fn notify(&self, command: NOTIFY_ICON_MESSAGE) -> bool {
        // SAFETY: the callback window and owned HICON outlive this synchronous call.
        unsafe { Shell_NotifyIconW(command, &self.data).as_bool() }
    }

    fn add(&self) -> bool {
        self.notify(NIM_ADD) && self.notify(NIM_SETVERSION)
    }

    fn reachable(&self) -> bool {
        // Check the registration without refreshing the image or tooltip. A
        // taskbar restart may have removed it even without a broadcast.
        let probe = NOTIFYICONDATAW {
            cbSize: self.data.cbSize,
            hWnd: self.data.hWnd,
            uID: ID,
            uFlags: NIF_MESSAGE,
            uCallbackMessage: CALLBACK,
            ..Default::default()
        };
        // SAFETY: the probe borrows this worker's live callback window.
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &probe).as_bool() || self.add() }
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        // SAFETY: registration can fail at any stage. Release only handles
        // acquired by this thread, keeping the owner alive until NIM_DELETE.
        unsafe {
            let hwnd = self.data.hWnd;
            let image = self.data.hIcon;
            if !hwnd.is_invalid() {
                let _ = KillTimer(Some(hwnd), PROBE);
                self.notify(NIM_DELETE);
                let _ = DestroyWindow(hwnd);
            }
            if !image.is_invalid() {
                let _ = DestroyIcon(image);
            }
            let _ = UnregisterClassW(CLASS, Some(self.instance));
        }
    }
}

struct Resident {
    session: Session,
    icon: Icon,
    in_menu: Cell<bool>,
    lost: Cell<bool>,
}

thread_local! {
    // No raw user-data pointer. Nested callbacks during TrackPopupMenu borrow
    // the same resident immutably; it is removed before DestroyWindow.
    static CURRENT: RefCell<Option<Resident>> = const { RefCell::new(None) };
}

impl Resident {
    fn stopping(&self) -> bool {
        self.lost.get() || self.session.control.stopping.load(Ordering::Acquire)
    }

    fn popup(&self, x: i32, y: i32) -> windows::core::Result<()> {
        let hwnd = self.icon.data.hWnd;
        // SAFETY: AppendMenuW copies each string. The popup, owner and timer
        // all belong to this worker and survive the nested menu loop.
        unsafe {
            let menu = CreatePopupMenu()?;
            let result = (|| {
                for (id, label) in self.session.menu() {
                    AppendMenuW(menu, MF_STRING, id as usize, &HSTRING::from(label))?;
                }
                // A modal menu can swallow the thread wakeup. Its own timer
                // still reaches window_proc, which ends the menu on shutdown.
                if SetTimer(Some(hwnd), MENU_STOP, 100, None) == 0 {
                    return Err(windows::core::Error::from_thread());
                }
                let _ = SetForegroundWindow(hwnd);
                let command = TrackPopupMenu(
                    menu,
                    TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
                    x,
                    y,
                    None,
                    hwnd,
                    None,
                );
                let _ = KillTimer(Some(hwnd), MENU_STOP);
                let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
                if !self.stopping() {
                    self.session.select(command.0);
                    if command.0 == 0 {
                        self.icon.notify(NIM_SETFOCUS);
                    }
                }
                Ok(())
            })();
            let _ = DestroyMenu(menu);
            result
        }
    }

    fn message(&self, msg: u32, w: WPARAM, l: LPARAM) -> bool {
        if msg == WM_CLOSE {
            self.lost.set(true);
        } else if msg == self.icon.taskbar_created || (msg == WM_TIMER && w.0 == PROBE) {
            if !self.stopping() && !self.icon.reachable() {
                self.lost.set(true);
            }
        } else if msg == CALLBACK && !self.stopping() && !self.in_menu.get() {
            match gesture(w.0, l.0) {
                Some(Gesture::Show) => self.session.select(SHOW),
                Some(Gesture::Menu(x, y)) => {
                    self.in_menu.set(true);
                    if self.popup(x, y).is_err() {
                        self.lost.set(true);
                    }
                    self.in_menu.set(false);
                }
                None => {}
            }
        } else if msg != WM_TIMER {
            return false;
        }
        if self.stopping() {
            // SAFETY: both operations target this thread's message loop only.
            unsafe {
                if self.in_menu.get() {
                    let _ = EndMenu();
                }
                PostQuitMessage(0);
            }
        }
        true
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if CURRENT.with_borrow(|slot| slot.as_ref().is_some_and(|tray| tray.message(msg, w, l))) {
        return LRESULT(0);
    }
    // SAFETY: pass unhandled messages to the default procedure unchanged.
    unsafe { DefWindowProcW(hwnd, msg, w, l) }
}

pub(super) fn install() -> Result<(impl Fn(), impl FnOnce(Session)), AppError> {
    let icon = Icon::register()?;
    // SAFETY: CreateWindowExW already created the message queue. Only a thread
    // ID and an empty wake message cross threads, never an HWND or pointer.
    let id = unsafe { GetCurrentThreadId() };
    let wake = move || unsafe {
        let _ = PostThreadMessageW(id, WM_NULL, WPARAM(0), LPARAM(0));
    };
    let pump = move |session| {
        CURRENT.set(Some(Resident {
            session,
            icon,
            in_menu: Cell::new(false),
            lost: Cell::new(false),
        }));
        let mut msg = MSG::default();
        // SAFETY: dispatch only messages from the worker queue. Zero (quit)
        // and -1 (error) both end the session, even during unexpected loss.
        unsafe {
            while !CURRENT.with_borrow(|slot| slot.as_ref().is_none_or(Resident::stopping))
                && GetMessageW(&mut msg, None, 0, 0).0 > 0
            {
                DispatchMessageW(&msg);
            }
        }
        drop(CURRENT.take());
    };
    Ok((wake, pump))
}
