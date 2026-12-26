//! X11 passive grabs on a private connection, never a keyboard hook. Xwayland
//! grabs would only work in X clients and are not global shortcuts.
use std::{
    collections::HashMap,
    env,
    io::{self, Read, Write},
    net::Shutdown,
    os::unix::net::UnixStream,
    sync::{Arc, mpsc},
    thread::{self, JoinHandle},
};

use nsh_core::keymap::Key;
use prompthub_core::{
    error::AppError,
    services::window::{PlatformFeature, capability_unavailable_error},
};
use rustix::event::{PollFd, PollFlags, poll};
use tokio::sync::mpsc::UnboundedSender;
use x11rb::{
    connection::Connection,
    errors::{ConnectError, ReplyError},
    protocol::{
        ErrorKind, Event,
        xproto::{ConnectionExt, GrabMode, Mapping, ModMask, Window},
    },
    rust_connection::RustConnection,
};
use xkeysym::key;

use super::plan::{Action, Plan};

fn unavailable() -> AppError {
    capability_unavailable_error(PlatformFeature::Shortcuts)
}

fn x11_session(session: Option<&str>, wayland_display: bool) -> bool {
    !wayland_display && !session.is_some_and(|name| name.eq_ignore_ascii_case("wayland"))
}

fn connection_error(error: ConnectError) -> AppError {
    match error {
        ConnectError::SetupFailed(_) | ConnectError::SetupAuthenticate(_) => {
            AppError::unauthorized("X11 denied shortcut registration")
        }
        ConnectError::IoError(e) if e.kind() == io::ErrorKind::PermissionDenied => {
            AppError::unauthorized("X11 access denied")
        }
        _ => unavailable(),
    }
}

fn symbol(key: Key) -> u32 {
    match key {
        Key::Char(c) => u32::from(c),
        Key::Enter => key::Return,
        Key::Escape => key::Escape,
        Key::Tab => key::Tab,
        Key::Backspace => key::BackSpace,
        Key::Delete => key::Delete,
        Key::Insert => key::Insert,
        Key::Up => key::Up,
        Key::Down => key::Down,
        Key::Left => key::Left,
        Key::Right => key::Right,
        Key::Home => key::Home,
        Key::End => key::End,
        Key::PageUp => key::Page_Up,
        Key::PageDown => key::Page_Down,
        Key::F(n) => key::F1 + u32::from(n) - 1,
    }
}

type Chord = (u8, u16);
type Bindings = HashMap<Chord, Action>;

struct Keyboard {
    first: u8,
    width: usize,
    symbols: Vec<u32>,
    modifiers: Vec<u8>,
}

impl Keyboard {
    fn read(bus: &RustConnection) -> Result<Self, AppError> {
        let setup = bus.setup();
        let first = setup.min_keycode;
        let count = setup.max_keycode - first + 1;
        let mapping = bus
            .get_keyboard_mapping(first, count)
            .map_err(|_| unavailable())?
            .reply()
            .map_err(|_| unavailable())?;
        let modifiers = bus
            .get_modifier_mapping()
            .map_err(|_| unavailable())?
            .reply()
            .map_err(|_| unavailable())?;
        if mapping.keysyms_per_keycode == 0 || modifiers.keycodes.is_empty() {
            return Err(unavailable());
        }
        Ok(Self {
            first,
            width: mapping.keysyms_per_keycode.into(),
            symbols: mapping.keysyms,
            modifiers: modifiers.keycodes,
        })
    }

    fn modifier(&self, keys: &[u32]) -> Option<u16> {
        let stride = self.modifiers.len() / 8;
        let index = self.modifiers.iter().position(|code| {
            let Some(offset) = code.checked_sub(self.first) else {
                return false;
            };
            self.symbols
                .get(usize::from(offset) * self.width)
                .is_some_and(|key| keys.contains(key))
        })?;
        Some(1 << (index / stride))
    }

    fn resolve(&self, plan: &Plan) -> Result<Bindings, AppError> {
        let mut desired = Bindings::new();
        let locks = u16::from(ModMask::LOCK)
            | self.modifier(&[key::Num_Lock]).unwrap_or_default()
            | self.modifier(&[key::Scroll_Lock]).unwrap_or_default();
        for row in plan.global() {
            let key = symbol(row.stroke.key);
            let index = self
                .symbols
                .chunks_exact(self.width)
                .position(|symbols| symbols[0] == key)
                .ok_or_else(unavailable)?;
            let code = self.first + index as u8;
            let mut mask = 0;
            let modifiers = row.stroke.modifiers;
            if modifiers.ctrl {
                mask |= u16::from(ModMask::CONTROL);
            }
            if modifiers.shift {
                mask |= u16::from(ModMask::SHIFT);
            }
            if modifiers.alt {
                mask |= self
                    .modifier(&[key::Alt_L, key::Alt_R])
                    .ok_or_else(unavailable)?;
            }
            if modifiers.cmd {
                mask |= self
                    .modifier(&[key::Super_L, key::Super_R])
                    .ok_or_else(unavailable)?;
            }
            // XGrabKey matches the exact state, including every active lock.
            let mut extra = locks;
            loop {
                if desired.insert((code, mask | extra), row.action).is_some() {
                    return Err(AppError::conflict("Conflicting global shortcuts"));
                }
                if extra == 0 {
                    break;
                }
                extra = (extra - 1) & locks;
            }
        }
        Ok(desired)
    }
}

fn grab(bus: &RustConnection, root: Window, (code, mask): Chord) -> Result<(), AppError> {
    bus.grab_key(
        false,
        root,
        mask.into(),
        code,
        GrabMode::ASYNC,
        GrabMode::ASYNC,
    )
    .map_err(|_| unavailable())?
    .check()
    .map_err(|error| match error {
        ReplyError::X11Error(e) if e.error_kind == ErrorKind::Access => {
            AppError::conflict("The global shortcut is in use")
        }
        _ => unavailable(),
    })
}

fn replace(
    bus: &RustConnection,
    root: Window,
    active: &mut Bindings,
    plan: &Plan,
) -> Result<(), AppError> {
    let desired = Keyboard::read(bus)?.resolve(plan)?;
    let release = |(code, mask): Chord| {
        let _ = bus.ungrab_key(code, root, mask.into());
    };
    // Keep the previous grabs until every addition (including lock variants)
    // has been acknowledged. A conflict must not disable existing shortcuts.
    let mut staged = Vec::new();
    for &chord in desired.keys().filter(|key| !active.contains_key(*key)) {
        if let Err(error) = grab(bus, root, chord) {
            staged.into_iter().for_each(release);
            bus.flush().map_err(|_| unavailable())?;
            return Err(error);
        }
        staged.push(chord);
    }
    for &chord in active.keys().filter(|key| !desired.contains_key(*key)) {
        release(chord);
    }
    bus.flush().map_err(|_| unavailable())?;
    *active = desired;
    Ok(())
}

struct Request {
    plan: Arc<Plan>,
    reply: mpsc::Sender<Result<(), AppError>>,
}

fn listen(
    bus: RustConnection,
    root: Window,
    sender: UnboundedSender<Action>,
    wake: UnixStream,
    requests: mpsc::Receiver<Request>,
) {
    let mut active = Bindings::new();
    let mut plan = Arc::new(Plan::default());
    let mut released = None;
    let mut fds = [
        PollFd::new(bus.stream(), PollFlags::IN),
        PollFd::new(&wake, PollFlags::IN),
    ];
    loop {
        loop {
            match bus.poll_for_event() {
                Ok(Some(Event::KeyPress(event))) if event.response_type & 0x80 == 0 => {
                    // Core X11 auto-repeat sends a synthetic release/press
                    // pair with identical keycode and server timestamp.
                    let repeat = released.take() == Some((event.detail, event.time));
                    let chord = (event.detail, u16::from(event.state) & 0xff);
                    if !repeat
                        && let Some(&action) = active.get(&chord)
                        && sender.send(action).is_err()
                    {
                        return;
                    }
                }
                Ok(Some(Event::KeyRelease(event))) => {
                    released = Some((event.detail, event.time));
                }
                Ok(Some(Event::MappingNotify(event))) if event.request != Mapping::POINTER => {
                    if replace(&bus, root, &mut active, &plan).is_err() {
                        return;
                    }
                }
                Ok(Some(_)) => {}
                Ok(None) => break,
                Err(_) => return,
            }
        }
        match poll(&mut fds, None) {
            Err(rustix::io::Errno::INTR) => continue,
            Err(_) => return,
            Ok(_) => {}
        }
        if !fds[1].revents().is_empty() {
            if (&wake).read_exact(&mut [0]).is_err() {
                return;
            }
            let Ok(request) = requests.recv() else {
                return;
            };
            let result = replace(&bus, root, &mut active, &request.plan);
            if result.is_ok() {
                plan = request.plan;
            }
            if request.reply.send(result).is_err() {
                return;
            }
        }
    }
}

pub struct Listener {
    requests: mpsc::Sender<Request>,
    wake: UnixStream,
    worker: Option<JoinHandle<()>>,
}

impl Listener {
    pub fn start(sender: UnboundedSender<Action>) -> Result<Self, AppError> {
        if !x11_session(
            env::var("XDG_SESSION_TYPE").ok().as_deref(),
            env::var_os("WAYLAND_DISPLAY").is_some_and(|value| !value.is_empty())
                || env::var_os("WAYLAND_SOCKET").is_some(),
        ) {
            return Err(unavailable());
        }
        let (bus, screen) = x11rb::connect(None).map_err(connection_error)?;
        let root = bus.setup().roots[screen].root;
        let (requests, inbox) = mpsc::channel();
        let (wake, reader) = UnixStream::pair().map_err(|_| unavailable())?;
        let worker = thread::Builder::new()
            .name("PromptHub shortcuts".into())
            .spawn(move || listen(bus, root, sender, reader, inbox))
            .map_err(|_| unavailable())?;
        Ok(Self {
            requests,
            wake,
            worker: Some(worker),
        })
    }

    pub fn replace(&mut self, plan: Arc<Plan>) -> Result<(), AppError> {
        let (reply, result) = mpsc::channel();
        self.requests
            .send(Request { plan, reply })
            .map_err(|_| unavailable())?;
        self.wake.write_all(&[1]).map_err(|_| unavailable())?;
        result.recv().map_err(|_| unavailable())?
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        // Closing the worker's private X11 connection releases all its grabs.
        let _ = self.wake.shutdown(Shutdown::Both);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shortcuts::plan::Binding;
    use prompthub_core::services::window::ShortcutMode;

    #[test]
    fn wayland_never_treats_xwayland_as_a_system_wide_grab() {
        assert!(!x11_session(Some("wayland"), false));
        assert!(!x11_session(None, true));
        assert!(x11_session(Some("x11"), false));
    }

    #[test]
    fn grabs_use_the_server_layout_and_include_lock_variants_but_not_local_keys() {
        let plan = Plan::new(vec![
            Binding::parse(Action::Show, ShortcutMode::Global, "Ctrl+Alt+P").unwrap(),
            Binding::parse(Action::Dashboard, ShortcutMode::Local, "F10").unwrap(),
        ])
        .unwrap();
        let layout = Keyboard {
            first: 20,
            width: 2,
            symbols: vec![
                key::a,
                key::A,
                key::p,
                key::P,
                key::Alt_L,
                0,
                key::Num_Lock,
                0,
            ],
            modifiers: vec![0, 0, 0, 22, 0, 23, 0, 0],
        };
        let keys = layout.resolve(&plan).unwrap();
        assert_eq!(keys.len(), 4);
        for mask in [12, 14, 44, 46] {
            assert_eq!(keys.get(&(21, mask)), Some(&Action::Show));
        }
    }
}
