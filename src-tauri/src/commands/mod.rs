//! Runtime Bridge adapters. Typed storage and authorization live in prompthub-core.

pub mod dashboard;
pub mod data_path;
pub mod evaluation;
pub mod events;
pub mod folder;
pub mod media;
pub mod portable;
pub mod prompt;
pub mod prompt_type;
pub mod rules;
pub mod security;
pub mod settings;
pub mod sync;
pub mod updater;
pub mod version;
pub mod window;

use prompthub_core::{
    commands::ensure_ready,
    error::{AppError, CommandResult},
    services::window::{CloseAction, ShortcutRegistry},
    state::AppState,
};
use std::sync::{atomic::AtomicBool, Mutex};

pub struct DesktopRuntime {
    pub close_action: Mutex<CloseAction>,
    /// True once the system tray icon was created successfully (Req 20, 23.5).
    pub tray_available: AtomicBool,
    pub shortcuts: Mutex<ShortcutRegistry>,
    pub update_bytes: Mutex<Option<Vec<u8>>>,
}

impl Default for DesktopRuntime {
    fn default() -> Self {
        Self {
            close_action: Mutex::new(CloseAction::Ask),
            tray_available: AtomicBool::new(false),
            shortcuts: Mutex::new(ShortcutRegistry::new()),
            update_bytes: Mutex::new(None),
        }
    }
}

// Only the wire envelope leaves the host. A completed operation can queue
// behind another invocation; recheck at the last JSON publication boundary.
pub struct LibraryResponse<T>(
    Result<(prompthub_core::state::AuthorizationSubscription, T), AppError>,
);

impl<T: serde::Serialize> tauri::ipc::IpcResponse for LibraryResponse<T> {
    fn body(self) -> tauri::Result<tauri::ipc::InvokeResponseBody> {
        let error = match self.0 {
            Err(error) => error,
            Ok((authorization, value)) => {
                let body = CommandResult::Ok(value).body()?;
                if authorization.is_current() {
                    return Ok(body);
                }
                AppError::unauthorized("library access changed before delivery")
            }
        };
        CommandResult::<()>::Err(error).body()
    }
}

fn library_reply<T>(
    state: &AppState,
    operation: impl FnOnce() -> Result<T, AppError>,
) -> LibraryResponse<T> {
    LibraryResponse(
        state
            .subscribe_authorization()
            .and_then(|authorization| operation().map(|value| (authorization, value))),
    )
}

async fn library_reply_async<T>(
    state: &AppState,
    operation: impl std::future::Future<Output = Result<T, AppError>>,
) -> LibraryResponse<T> {
    let authorization = match state.subscribe_authorization() {
        Ok(authorization) => authorization,
        Err(error) => return LibraryResponse(Err(error)),
    };
    LibraryResponse(operation.await.map(|value| (authorization, value)))
}

pub(crate) fn into_command<T>(result: Result<T, AppError>) -> CommandResult<T> {
    result.into()
}
pub(crate) fn ensure_app_ready<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
) -> Result<(), AppError> {
    use tauri::Manager as _;

    let state = app.state::<AppState>();
    ensure_ready(&state)
}
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppStatus {
    pub ready: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub init_error: Option<String>,
}

#[tauri::command]
pub fn app_status(state: tauri::State<'_, AppState>) -> CommandResult<AppStatus> {
    CommandResult::Ok(AppStatus {
        ready: state.is_ready(),
        init_error: state.init_error(),
    })
}
