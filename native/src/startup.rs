use std::path::Path;
use std::sync::{Arc, Mutex};

use prompthub_core::commands::startup::{
    DesktopClaim, claim_desktop, run_startup, state_from_base,
};
use prompthub_core::error::{AppError, LibraryFailure};
use prompthub_core::helper::ipc::DesktopEndpoint;
use prompthub_core::state::AppState;

/// Stop accepting helper work before dropping the last desktop state reference.
pub struct Desktop {
    endpoint: DesktopEndpoint,
    pub state: Arc<AppState>,
}

impl std::ops::Deref for Desktop {
    type Target = AppState;

    fn deref(&self) -> &AppState {
        &self.state
    }
}

/// Resolve the same identity as Tauri and the helper before starting GPUI.
pub fn base() -> Result<std::path::PathBuf, AppError> {
    use prompthub_core::{identity, ownership};
    if !identity::matches(identity::APPLICATION_ID, env!("CARGO_PKG_VERSION")) {
        return Err(AppError::validation("Desktop and helper releases differ"));
    }
    ownership::app_base(ownership::isolated_base()?)
}

pub fn claim() -> Result<Option<DesktopClaim>, AppError> {
    claim_desktop(base()?)
}

/// Explicit development switches never change the installed first-run policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Ordinary,
    Temporary,
    Live,
}

impl Mode {
    pub fn from_process() -> Self {
        match std::env::args_os().nth(1).as_deref() {
            Some(arg) if arg == "--dev-live" => Self::Live,
            Some(arg) if arg == "--dev-temporary" => Self::Temporary,
            _ => Self::Ordinary,
        }
    }

    pub fn claim(self) -> Result<Option<DesktopClaim>, AppError> {
        let isolated = std::env::var_os("PROMPTHUB_TEST_APP_DATA_ROOT").is_some();
        match self {
            Self::Live if isolated => Err(AppError::validation(
                "Unset PROMPTHUB_TEST_APP_DATA_ROOT before running just dev-live.",
            )),
            Self::Temporary if !isolated => Err(AppError::validation(
                "A temporary launch requires PROMPTHUB_TEST_APP_DATA_ROOT.",
            )),
            _ => claim(),
        }
    }

    pub fn activated(self) -> std::process::ExitCode {
        // The Release Windows subsystem has no console. Let the recipe report
        // the acknowledged activation, distinct from a normal window exit.
        if self == Self::Live {
            std::process::ExitCode::from(73)
        } else {
            std::process::ExitCode::SUCCESS
        }
    }
}

/// The app, not a particular mounted view, owns the startup worker's result.
pub struct Launch {
    state: Mutex<LaunchState>,
    mode: Mode,
}

enum LaunchState {
    Pending(DesktopClaim),
    Opened(Result<Arc<Desktop>, AppError>),
    Closed,
}

impl Launch {
    pub fn for_mode(claim: DesktopClaim, mode: Mode) -> Self {
        Self {
            state: Mutex::new(LaunchState::Pending(claim)),
            mode,
        }
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    /// A failed claim can show a reason and quit, but it can never retry,
    /// resolve the pointer or bind a helper listener.
    pub fn failed(error: AppError) -> Self {
        Self {
            state: Mutex::new(LaunchState::Opened(Err(error))),
            mode: Mode::Ordinary,
        }
    }

    pub fn open(&self) -> Result<Arc<Desktop>, AppError> {
        let mut launch = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let LaunchState::Opened(opened) = &*launch {
            return opened.clone();
        }
        let LaunchState::Pending(claim) = std::mem::replace(&mut *launch, LaunchState::Closed)
        else {
            return Err(AppError::conflict("Desktop has closed"));
        };
        let opened = bind(match self.mode {
            Mode::Live => claim.into_existing_state(),
            Mode::Ordinary | Mode::Temporary => claim.into_state(),
        });
        *launch = LaunchState::Opened(opened.clone());
        opened
    }

    pub fn shutdown(&self) {
        let mut launch = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if let LaunchState::Opened(Ok(desktop)) =
            std::mem::replace(&mut *launch, LaunchState::Closed)
        {
            desktop.shutdown();
        }
    }
}

impl Desktop {
    pub fn activations(&self) -> tokio::sync::watch::Receiver<()> {
        self.endpoint.activations()
    }

    pub fn shutdown(&self) {
        self.endpoint.shutdown();
    }
}

/// Open an explicit root without activating another instance.
pub fn open(base: &Path) -> Result<Arc<Desktop>, AppError> {
    bind(state_from_base(base))
}

/// Bind before initialization. Helpers see the same readiness gate as the UI.
fn bind(state: AppState) -> Result<Arc<Desktop>, AppError> {
    let state = Arc::new(state);
    if let Some(error) = state.init_failure() {
        return Err(error);
    }
    let endpoint = DesktopEndpoint::start(state.clone()).map_err(|error| {
        AppError::io(format!("Could not start the desktop endpoint: {error}"))
            .with_library_failure(LibraryFailure::Endpoint)
    })?;
    run_startup(&state)?;
    Ok(Arc::new(Desktop { endpoint, state }))
}
