use super::into_command;
use prompthub_core::{
    commands::data_path as operations,
    commands::CommandRuntimeState,
    error::AppError,
    error::CommandResult,
    services::data_path::{
        ApplyResult, DataPathStatus, PreviewResult, RecoveryPreview, RecoverySource,
    },
    state::AppState,
};
use std::path::PathBuf;

#[tauri::command(rename = "data.getPath")]
pub fn data_path_get_path(state: tauri::State<'_, AppState>) -> CommandResult<String> {
    operations::data_path_get_path(&state).into()
}

#[tauri::command(rename = "data.getStatus")]
pub fn data_path_get_status(state: tauri::State<'_, AppState>) -> CommandResult<DataPathStatus> {
    operations::data_path_get_status(&state).into()
}

#[tauri::command(rename = "data.previewChange")]
pub fn data_path_preview_change(
    target_path: String,
    state: tauri::State<'_, AppState>,
    runtime: tauri::State<'_, CommandRuntimeState>,
) -> CommandResult<PreviewResult> {
    operations::data_path_preview_change(target_path, &state, &runtime).into()
}

#[tauri::command(rename = "data.applyChange")]
pub async fn data_path_apply_change<R: tauri::Runtime>(
    target_path: String,
    action: String,
    confirm_token: String,
    app: tauri::AppHandle<R>,
) -> CommandResult<ApplyResult> {
    use tauri::Manager;
    let result = tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let runtime = app.state::<CommandRuntimeState>();
        operations::apply_change(
            &state,
            &runtime,
            &PathBuf::from(target_path),
            &action,
            &confirm_token,
        )
    })
    .await;
    into_command(
        result
            .map_err(|e| AppError::internal(format!("data handoff worker failed: {e}")))
            .and_then(|r| r),
    )
}

#[tauri::command(rename = "data.recoveryScan")]
pub fn data_path_recovery_scan(
    state: tauri::State<'_, AppState>,
) -> CommandResult<Vec<RecoverySource>> {
    operations::data_path_recovery_scan(&state).into()
}

#[tauri::command(rename = "data.recoveryPreview")]
pub fn data_path_recovery_preview(
    source_path: String,
    state: tauri::State<'_, AppState>,
    runtime: tauri::State<'_, CommandRuntimeState>,
) -> CommandResult<RecoveryPreview> {
    operations::data_path_recovery_preview(source_path, &state, &runtime).into()
}

#[tauri::command(rename = "data.recoveryApply")]
pub async fn data_path_recovery_apply<R: tauri::Runtime>(
    source_path: String,
    confirm_token: String,
    app: tauri::AppHandle<R>,
) -> CommandResult<ApplyResult> {
    use tauri::Manager;
    let result = tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        let runtime = app.state::<CommandRuntimeState>();
        operations::recover(
            &state,
            &runtime,
            &PathBuf::from(source_path),
            &confirm_token,
        )
    })
    .await;
    into_command(
        result
            .map_err(|e| AppError::internal(format!("recovery worker failed: {e}")))
            .and_then(|r| r),
    )
}
