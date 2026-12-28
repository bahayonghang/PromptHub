//! Session-only user bindings. Fixed editor commands belong to the editor.
#[cfg(any(windows, target_os = "macos", test))]
mod globals;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(target_os = "macos", test))]
mod macos;
mod panel;
mod plan;
#[cfg(windows)]
mod windows;
pub(crate) mod words;

#[cfg(target_os = "linux")]
use linux::Listener;
#[cfg(any(windows, target_os = "macos", target_os = "linux"))]
use std::cell::RefCell;
use std::{rc::Rc, sync::Arc};
#[cfg(windows)]
use windows::Listener;

use nsh_core::{element::on_key_with, prelude::*};
use prompthub_core::error::{AppError, ErrorCode};
use tokio::sync::mpsc::UnboundedSender;

pub use panel::section;
pub use plan::Action;
use plan::Plan;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Feedback {
    Idle,
    Applying,
    Applied,
    Failed(ErrorCode),
}

pub struct Bindings {
    sender: UnboundedSender<Action>,
    active: Signal<Arc<Plan>>,
    last: Signal<Option<Action>>,
    feedback: Signal<Feedback>,
    #[cfg(any(windows, target_os = "linux"))]
    listener: RefCell<Option<Listener>>,
    #[cfg(target_os = "macos")]
    listener: RefCell<macos::Listener>,
}

impl Bindings {
    pub fn new(sender: UnboundedSender<Action>) -> Rc<Self> {
        Rc::new(Self {
            sender,
            active: signal(Arc::default()),
            last: signal(None),
            feedback: signal(Feedback::Idle),
            #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
            listener: RefCell::default(),
        })
    }

    /// Mount once in the content window. An NSH effect disposes its old
    /// bindings before a focus, visibility, modal or configuration change.
    pub fn mount_local(&self, enabled: impl Fn() -> bool + 'static) {
        let active = self.active;
        let sender = self.sender.clone();
        let enabled = Rc::new(enabled);
        effect(move || {
            for &row in active.get().local(enabled()) {
                let enabled = enabled.clone();
                let sender = sender.clone();
                on_key_with(&row.stroke.to_string(), plan::local_options(), move |_| {
                    if enabled() {
                        let _ = sender.send(row.action);
                    }
                });
            }
        });
    }

    pub fn triggered(&self, action: Action) {
        self.last.set(Some(action));
    }

    fn apply(
        self: &Rc<Self>,
        owner: Owner,
        next: Result<Plan, AppError>,
        done: impl FnOnce() + 'static,
    ) {
        if self.feedback.get_untracked() == Feedback::Applying {
            return;
        }
        let next = match next {
            Ok(plan) => Arc::new(plan),
            Err(error) => return self.feedback.set(Feedback::Failed(error.code)),
        };
        let globals_changed = self
            .active
            .with_untracked(|current| current.global().ne(next.global()));
        if !globals_changed {
            self.commit(next, done);
            return;
        }
        let bindings = self.clone();
        self.feedback.set(Feedback::Applying);
        // A route change may dispose the form, not the pending registration.
        owner.run(|| {
            spawn(async move {
                match bindings.install(&next).await {
                    Ok(()) => bindings.commit(next, done),
                    Err(error) => bindings.feedback.set(Feedback::Failed(error.code)),
                }
            });
        });
    }

    fn commit(&self, next: Arc<Plan>, done: impl FnOnce()) {
        batch(|| {
            self.active.set(next);
            self.feedback.set(Feedback::Applied);
            done();
        });
    }

    #[cfg(any(windows, target_os = "linux"))]
    async fn install(&self, next: &Arc<Plan>) -> Result<(), AppError> {
        let listener = self.listener.take();
        let global = next.global().next().is_some();
        let sender = self.sender.clone();
        let next = next.clone();
        let (listener, result) = blocking(move || {
            if !global {
                drop(listener);
                return (None, Ok(()));
            }
            if let Some(mut existing) = listener {
                let result = existing.replace(next);
                return (Some(existing), result);
            }
            let started = Listener::start(sender).and_then(|mut listener| {
                listener.replace(next)?;
                Ok(listener)
            });
            match started {
                Ok(listener) => (Some(listener), Ok(())),
                Err(error) => (None, Err(error)),
            }
        })
        .await
        .map_err(|_| AppError::internal("Shortcut worker stopped"))?;
        self.listener.replace(listener);
        result
    }

    #[cfg(target_os = "macos")]
    async fn install(&self, next: &Arc<Plan>) -> Result<(), AppError> {
        // NSH's reactive engine runs separately from the AppKit event loop.
        let mut listener = self.listener.take();
        let next = next.clone();
        let sender = self.sender.clone();
        let (listener, result) = nsh_core::element::run_on_main_thread(move || {
            let result = listener.replace(&next, sender);
            (listener, result)
        })
        .await
        .map_err(|_| AppError::internal("Shortcut event loop stopped"))?;
        self.listener.replace(listener);
        result
    }

    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    async fn install(&self, _: &Arc<Plan>) -> Result<(), AppError> {
        use prompthub_core::services::window::{PlatformFeature, capability_unavailable_error};
        Err(capability_unavailable_error(PlatformFeature::Shortcuts))
    }
}
