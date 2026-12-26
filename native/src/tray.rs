use prompthub_core::{error::AppError, services::window::tray_menu_labels};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
#[cfg(any(not(target_os = "macos"), test))]
use std::{sync::mpsc, thread};
use tokio::sync::mpsc::UnboundedSender;

#[cfg(target_os = "linux")]
#[path = "tray/linux.rs"]
mod linux;
#[cfg(target_os = "macos")]
#[path = "tray/macos.rs"]
mod macos;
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
    #[cfg(target_os = "macos")]
    status: Option<Arc<dispatch2::MainThreadBound<macos::Status>>>,
    #[cfg(any(not(target_os = "macos"), test))]
    worker: Option<Worker>,
    #[cfg(target_os = "linux")]
    refresh_menu: bool,
}

#[cfg(any(not(target_os = "macos"), test))]
struct Worker {
    wake: Box<dyn Fn() + Send + Sync>,
    thread: thread::JoinHandle<()>,
}

fn unavailable() -> AppError {
    AppError::capability_unavailable("PromptHub tray unavailable")
}

impl Tray {
    #[cfg(windows)]
    pub fn start(language: &'static str, sender: UnboundedSender<Event>) -> Result<Self, AppError> {
        Self::with_backend(language, sender, win32::install)
    }

    #[cfg(target_os = "macos")]
    pub fn start(language: &'static str, sender: UnboundedSender<Event>) -> Result<Self, AppError> {
        let control = Arc::new(Control {
            language: Mutex::new(language),
            stopping: AtomicBool::new(false),
        });
        let status = macos::Status::install(|| Session {
            control: control.clone(),
            sender,
        })?;
        Ok(Self {
            control,
            status: Some(Arc::new(status)),
            #[cfg(test)]
            worker: None,
        })
    }

    #[cfg(target_os = "linux")]
    pub fn start(language: &'static str, sender: UnboundedSender<Event>) -> Result<Self, AppError> {
        let mut tray = Self::with_backend(language, sender, linux::install)?;
        tray.refresh_menu = true;
        Ok(tray)
    }

    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    pub fn start(_: &'static str, _: UnboundedSender<Event>) -> Result<Self, AppError> {
        use prompthub_core::services::window::{PlatformFeature, capability_unavailable_error};
        Err(capability_unavailable_error(PlatformFeature::Tray))
    }

    pub fn language(&self, language: &'static str) {
        *self.control.language.lock().unwrap() = language;
        #[cfg(target_os = "linux")]
        if self.refresh_menu
            && let Some(worker) = &self.worker
        {
            (worker.wake)();
        }
        #[cfg(target_os = "macos")]
        if let Some(status) = self.status.clone() {
            dispatch2::DispatchQueue::main().exec_async(move || {
                status.get_on_main(macos::Status::refresh);
            });
        }
    }

    // Only the wake function crosses back. The pump and its native resources
    // are constructed, run and destroyed on the same thread.
    #[cfg(any(not(target_os = "macos"), test))]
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
                #[cfg(target_os = "macos")]
                status: None,
                #[cfg(target_os = "linux")]
                refresh_menu: false,
                worker: Some(Worker {
                    wake: Box::new(wake),
                    thread: worker,
                }),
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
        // The AppKit loop can be joining the engine that owns this Tray.
        // Enqueue release rather than synchronously waiting for that loop.
        #[cfg(target_os = "macos")]
        if let Some(status) = self.status.take() {
            dispatch2::DispatchQueue::main().exec_async(move || drop(status));
        }
        #[cfg(any(not(target_os = "macos"), test))]
        if let Some(worker) = self.worker.take() {
            (worker.wake)();
            let _ = worker.thread.join();
        }
    }
}
