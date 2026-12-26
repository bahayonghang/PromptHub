//! Register only the requested combinations, never an input-monitoring tap.
use nsh_core::keymap::{Key, Keystroke};
use prompthub_core::error::AppError;

#[cfg(target_os = "macos")]
pub use native::Listener;

/// Carbon uses the same US physical key positions as NSH, but not USB or Windows codes.
fn carbon(stroke: Keystroke) -> Result<(u32, u32), AppError> {
    const LETTERS: [u8; 26] = [
        0, 11, 8, 2, 14, 3, 5, 4, 34, 38, 40, 37, 46, 45, 31, 35, 12, 15, 1, 17, 32, 9, 13, 7, 16,
        6,
    ];
    const DIGITS: [u8; 10] = [29, 18, 19, 20, 21, 23, 22, 26, 28, 25];
    const FUNCTION: [u8; 20] = [
        122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111, 105, 107, 113, 106, 64, 79, 80, 90,
    ];
    let code = match stroke.key {
        Key::Char(c @ 'a'..='z') => LETTERS[c as usize - 'a' as usize],
        Key::Char(c @ '0'..='9') => DIGITS[c as usize - '0' as usize],
        Key::F(n @ 1..=20) => FUNCTION[usize::from(n - 1)],
        Key::Char('=') => 24,
        Key::Char('-') => 27,
        Key::Char(']') => 30,
        Key::Char('[') => 33,
        Key::Char('\'') => 39,
        Key::Char(';') => 41,
        Key::Char('\\') => 42,
        Key::Char(',') => 43,
        Key::Char('/') => 44,
        Key::Char('.') => 47,
        Key::Char(' ') => 49,
        Key::Char('`') => 50,
        Key::Enter => 36,
        Key::Tab => 48,
        Key::Backspace => 51,
        Key::Escape => 53,
        Key::Insert => 114,
        Key::Home => 115,
        Key::PageUp => 116,
        Key::Delete => 117,
        Key::End => 119,
        Key::PageDown => 121,
        Key::Left => 123,
        Key::Right => 124,
        Key::Down => 125,
        Key::Up => 126,
        _ => return Err(AppError::validation("Unsupported macOS shortcut key")),
    };
    let m = stroke.modifiers;
    let flags = (u32::from(m.cmd) << 8)
        | (u32::from(m.shift) << 9)
        | (u32::from(m.alt) << 11)
        | (u32::from(m.ctrl) << 12);
    Ok((u32::from(code), flags))
}

#[cfg(target_os = "macos")]
mod native {
    use std::{
        cell::RefCell,
        collections::HashSet,
        ffi::c_void,
        ptr::{NonNull, null_mut},
        rc::{Rc, Weak},
    };

    use dispatch2::{DispatchQueue, MainThreadBound};
    use objc2::MainThreadMarker;
    use prompthub_core::services::window::{PlatformFeature, capability_unavailable_error};
    use tokio::sync::mpsc::UnboundedSender;

    use super::{AppError, Keystroke, carbon};
    use crate::shortcuts::{
        globals::Hotkeys,
        plan::{Action, Plan},
    };

    const SIGNATURE: u32 = u32::from_be_bytes(*b"PHub");
    const KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
    const PRESSED: u32 = 5;
    const RELEASED: u32 = 6;
    const NOT_HANDLED: i32 = -9874;

    #[repr(C, packed(2))]
    struct HotKeyId {
        signature: u32,
        id: u32,
    }

    #[repr(C, packed(2))]
    struct EventType {
        class: u32,
        kind: u32,
    }

    type Handle = *mut c_void;

    #[link(name = "Carbon", kind = "framework")]
    unsafe extern "C" {
        fn GetApplicationEventTarget() -> Handle;
        fn InstallEventHandler(
            target: Handle,
            handler: unsafe extern "C" fn(Handle, Handle, Handle) -> i32,
            count: usize,
            events: *const EventType,
            data: Handle,
            out: *mut Handle,
        ) -> i32;
        fn RemoveEventHandler(handler: Handle) -> i32;
        fn GetEventParameter(
            event: Handle,
            name: u32,
            kind: u32,
            actual_kind: *mut u32,
            size: usize,
            actual_size: *mut usize,
            value: Handle,
        ) -> i32;
        fn GetEventKind(event: Handle) -> u32;
        fn RegisterEventHotKey(
            code: u32,
            flags: u32,
            id: HotKeyId,
            target: Handle,
            options: u32,
            out: *mut Handle,
        ) -> i32;
        fn UnregisterEventHotKey(key: Handle) -> i32;
    }

    fn unavailable() -> AppError {
        capability_unavailable_error(PlatformFeature::Shortcuts)
    }

    struct Lease(NonNull<c_void>);

    impl Lease {
        fn register(id: i32, stroke: Keystroke) -> Result<Self, AppError> {
            let (code, flags) = carbon(stroke)?;
            let key = HotKeyId {
                signature: SIGNATURE,
                id: id as u32,
            };
            let mut handle = null_mut();
            // SAFETY: registration and release run on the application event thread.
            let status = unsafe {
                RegisterEventHotKey(
                    code,
                    flags,
                    key,
                    GetApplicationEventTarget(),
                    0,
                    &mut handle,
                )
            };
            match status {
                0 => NonNull::new(handle).map(Self).ok_or_else(unavailable),
                -9878 => Err(AppError::conflict("The global shortcut is in use")),
                -54 | -5000 => Err(AppError::unauthorized("Shortcut registration denied")),
                _ => Err(unavailable()),
            }
        }
    }

    impl Drop for Lease {
        fn drop(&mut self) {
            // SAFETY: only this lease owns the successful registration.
            unsafe { UnregisterEventHotKey(self.0.as_ptr()) };
        }
    }

    struct State {
        sender: UnboundedSender<Action>,
        keys: RefCell<Hotkeys<Lease>>,
        held: RefCell<HashSet<i32>>,
    }

    // The single application event target outlives windows. Carbon never
    // holds a Rust pointer, even if a handler is called during teardown.
    thread_local! {
        static CURRENT: RefCell<Weak<State>> = const { RefCell::new(Weak::new()) };
    }

    unsafe extern "C" fn event(_: Handle, event: Handle, _: Handle) -> i32 {
        let Some(state) = CURRENT.with_borrow(Weak::upgrade) else {
            return NOT_HANDLED;
        };
        let mut key = HotKeyId {
            signature: 0,
            id: 0,
        };
        // SAFETY: the callback borrows this event and writes a typed EventHotKeyID.
        let status = unsafe {
            GetEventParameter(
                event,
                u32::from_be_bytes(*b"----"),
                u32::from_be_bytes(*b"hkid"),
                null_mut(),
                size_of::<HotKeyId>(),
                null_mut(),
                (&raw mut key).cast(),
            )
        };
        if status != 0 || key.signature != SIGNATURE {
            return NOT_HANDLED;
        }
        let id = key.id as i32;
        let Some(action) = state
            .keys
            .try_borrow()
            .ok()
            .and_then(|keys| keys.action(id))
        else {
            return NOT_HANDLED;
        };
        // SAFETY: the event remains valid until this callback returns.
        if unsafe { GetEventKind(event) } == RELEASED {
            state.held.borrow_mut().remove(&id);
        } else if state.held.borrow_mut().insert(id) {
            let _ = state.sender.send(action);
        }
        0
    }

    #[derive(Default)]
    pub struct Listener(Option<MainThreadBound<Registration>>);

    impl Listener {
        pub fn replace(
            &mut self,
            plan: &Plan,
            sender: UnboundedSender<Action>,
        ) -> Result<(), AppError> {
            let mtm = MainThreadMarker::new().ok_or_else(unavailable)?;
            if plan.global().next().is_none() {
                self.0 = None;
            } else if let Some(registration) = &self.0 {
                registration.get(mtm).replace(plan)?;
            } else {
                let registration = Registration::start(sender)?;
                registration.replace(plan)?;
                self.0 = Some(MainThreadBound::new(registration, mtm));
            }
            Ok(())
        }
    }

    impl Drop for Listener {
        fn drop(&mut self) {
            // GPUI may be joining the NSH engine at shutdown. Never block
            // that thread waiting for the main queue to release the leases.
            if let Some(registration) = self.0.take() {
                DispatchQueue::main().exec_async(move || drop(registration));
            }
        }
    }

    struct Registration {
        handler: NonNull<c_void>,
        state: Rc<State>,
    }

    impl Registration {
        fn start(sender: UnboundedSender<Action>) -> Result<Self, AppError> {
            if CURRENT.with_borrow(Weak::upgrade).is_some() {
                return Err(AppError::conflict(
                    "An application shortcut listener is active",
                ));
            }
            let events = [PRESSED, RELEASED].map(|kind| EventType {
                class: KEYBOARD,
                kind,
            });
            let mut handler = null_mut();
            // SAFETY: Carbon copies the event specs. No borrowed user data escapes.
            let status = unsafe {
                InstallEventHandler(
                    GetApplicationEventTarget(),
                    event,
                    events.len(),
                    events.as_ptr(),
                    null_mut(),
                    &mut handler,
                )
            };
            if status != 0 {
                return Err(unavailable());
            }
            let handler = NonNull::new(handler).ok_or_else(unavailable)?;
            let state = Rc::new(State {
                sender,
                keys: RefCell::default(),
                held: RefCell::default(),
            });
            CURRENT.set(Rc::downgrade(&state));
            Ok(Self { handler, state })
        }

        fn replace(&self, plan: &Plan) -> Result<(), AppError> {
            let mut keys = self.state.keys.borrow_mut();
            keys.replace(plan, Lease::register)?;
            self.state
                .held
                .borrow_mut()
                .retain(|&id| keys.action(id).is_some());
            Ok(())
        }
    }

    impl Drop for Registration {
        fn drop(&mut self) {
            CURRENT.set(Weak::new());
            // SAFETY: detach on the same thread before dropping the leases.
            unsafe { RemoveEventHandler(self.handler.as_ptr()) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcuts::{
        globals::Hotkeys,
        plan::{Action, Binding, Plan},
    };
    use prompthub_core::{error::ErrorCode, services::window::ShortcutMode};

    #[test]
    fn command_and_control_register_separately_and_local_keys_stay_local() {
        use std::cell::RefCell;

        let rows = [
            (Action::Show, ShortcutMode::Global, "Command+Option+K"),
            (Action::NewPrompt, ShortcutMode::Global, "Control+Shift+K"),
            (Action::Dashboard, ShortcutMode::Local, "Command+J"),
        ];
        let plan = Plan::new(
            rows.into_iter()
                .map(|(action, mode, key)| Binding::parse(action, mode, key).unwrap())
                .collect(),
        )
        .unwrap();
        let installed = RefCell::new(Vec::new());
        let mut keys = Hotkeys::default();
        keys.replace(&plan, |id, stroke| {
            installed.borrow_mut().push((id, carbon(stroke)?));
            Ok(())
        })
        .unwrap();
        let actual: Vec<_> = installed
            .into_inner()
            .into_iter()
            .map(|(id, stroke)| (keys.action(id), stroke))
            .collect();
        assert_eq!(
            actual,
            [
                (Some(Action::Show), (0x28, 0x0900)),
                (Some(Action::NewPrompt), (0x28, 0x1200)),
            ]
        );
        assert_eq!(plan.local(true).next().unwrap().action, Action::Dashboard);
        assert!(plan.local(false).next().is_none());
    }

    #[test]
    fn unmappable_keys_never_alias_an_available_key_or_replace_it() {
        let parse = |raw| Binding::parse(Action::Show, ShortcutMode::Global, raw).unwrap();
        let mut keys = Hotkeys::default();
        let original = Plan::new(vec![parse("Alt+F20")]).unwrap();
        let id = std::cell::Cell::new(None);
        keys.replace(&original, |key, stroke| {
            id.set(Some(key));
            carbon(stroke)
        })
        .unwrap();
        let blocked = Plan::new(vec![parse("Cmd+Left"), parse("Alt+F21")]).unwrap();
        let error = keys
            .replace(&blocked, |_, stroke| carbon(stroke))
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::Validation);
        assert_eq!(keys.action(id.get().unwrap()), Some(Action::Show));
    }
}
