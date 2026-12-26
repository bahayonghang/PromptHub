use prompthub_core::{error::AppError, services::window::tray_menu_labels};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
};
use tokio::sync::mpsc::UnboundedSender;

#[cfg(windows)]
#[path = "tray/win32.rs"]
pub(crate) mod win32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Show,
    Exit,
    Unavailable,
}

const SHOW: i32 = 1;
const EXIT: i32 = 2;

struct Control {
    language: Mutex<&'static str>,
    stopping: AtomicBool,
}

pub(crate) struct Session {
    control: Arc<Control>,
    sender: UnboundedSender<Event>,
}

impl Session {
    pub(crate) fn menu(&self) -> [(i32, &'static str); 2] {
        let (show, exit) = tray_menu_labels(*self.control.language.lock().unwrap());
        [(SHOW, show), (EXIT, exit)]
    }

    pub(crate) fn select(&self, command: i32) {
        let event = match command {
            SHOW => Event::Show,
            EXIT => Event::Exit,
            _ => return,
        };
        let _ = self.sender.send(event);
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if !self.control.stopping.load(Ordering::Acquire) {
            let _ = self.sender.send(Event::Unavailable);
        }
    }
}

pub struct Tray {
    control: Arc<Control>,
    wake: Box<dyn Fn() + Send + Sync>,
    worker: Option<JoinHandle<()>>,
}

fn unavailable() -> AppError {
    AppError::capability_unavailable("PromptHub tray unavailable")
}

impl Tray {
    #[cfg(windows)]
    pub fn start(
        language: &'static str,
        sender: UnboundedSender<Event>,
    ) -> Result<Self, AppError> {
        Self::with_backend(language, sender, win32::install)
    }

    #[cfg(not(windows))]
    pub fn start(_: &'static str, _: UnboundedSender<Event>) -> Result<Self, AppError> {
        use prompthub_core::services::window::{PlatformFeature, capability_unavailable_error};
        Err(capability_unavailable_error(PlatformFeature::Tray))
    }

    pub fn language(&self, language: &'static str) {
        *self.control.language.lock().unwrap() = language;
    }

    // Only the wake function crosses back. The pump and its native resources
    // are constructed, run and destroyed on the same thread.
    pub(crate) fn with_backend<W, P>(
        language: &'static str,
        sender: UnboundedSender<Event>,
        install: impl FnOnce() -> Result<(W, P), AppError> + Send + 'static,
    ) -> Result<Self, AppError>
    where
        W: Fn() + Send + Sync + 'static,
        P: FnOnce(Session),
    {
        let control = Arc::new(Control {
            language: Mutex::new(language),
            stopping: AtomicBool::new(false),
        });
        let shared = control.clone();
        let (ready, wait) = mpsc::sync_channel(0);
        let worker = thread::Builder::new()
            .name("prompthub-tray".into())
            .spawn(move || match install() {
                Ok((wake, pump)) => {
                    if ready.send(Ok(wake)).is_ok() {
                        pump(Session {
                            control: shared,
                            sender,
                        });
                    }
                }
                Err(error) => {
                    let _ = ready.send(Err(error));
                }
            })
            .map_err(|_| unavailable())?;
        match wait.recv().unwrap_or_else(|_| Err(unavailable())) {
            Ok(wake) => Ok(Self {
                control,
                wake: Box::new(wake),
                worker: Some(worker),
            }),
            Err(error) => {
                let _ = worker.join();
                Err(error)
            }
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        self.control.stopping.store(true, Ordering::Release);
        (self.wake)();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
