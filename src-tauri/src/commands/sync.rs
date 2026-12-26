use super::into_command;
use prompthub_core::{
    commands::sync as operations,
    commands::CommandRuntimeState,
    error::AppError,
    error::CommandResult,
    services::sync::{
        BackupEntry, ConnectionTestResult, ExportResult, ExportScope, RestoreResult, S3Config,
        WebDavConfig,
    },
    state::AppState,
};
use tauri::Manager;

#[tauri::command(rename = "webdav.test")]
pub async fn sync_webdav_test<R: tauri::Runtime>(
    config: WebDavConfig,
    app: tauri::AppHandle<R>,
) -> CommandResult<ConnectionTestResult> {
    operations::sync_webdav_test(config, &app.state::<AppState>())
        .await
        .into()
}

#[tauri::command(rename = "s3.test")]
pub async fn sync_s3_test<R: tauri::Runtime>(
    config: S3Config,
    app: tauri::AppHandle<R>,
) -> CommandResult<ConnectionTestResult> {
    operations::sync_s3_test(config, &app.state::<AppState>())
        .await
        .into()
}

#[tauri::command(rename = "data.exportZip")]
pub fn sync_export_zip(
    scope: ExportScope,
    state: tauri::State<'_, AppState>,
    runtime: tauri::State<'_, CommandRuntimeState>,
) -> CommandResult<ExportResult> {
    operations::sync_export_zip(scope, &state, &runtime).into()
}

#[tauri::command(rename = "data.exportCancel")]
pub fn sync_export_cancel(
    state: tauri::State<'_, AppState>,
    runtime: tauri::State<'_, CommandRuntimeState>,
) -> CommandResult<()> {
    operations::sync_export_cancel(&state, &runtime).into()
}

#[tauri::command(rename = "backup.create")]
pub fn sync_backup_create(state: tauri::State<'_, AppState>) -> CommandResult<BackupEntry> {
    operations::sync_backup_create(&state).into()
}

#[tauri::command(rename = "backup.list")]
pub fn sync_backup_list(state: tauri::State<'_, AppState>) -> CommandResult<Vec<BackupEntry>> {
    operations::sync_backup_list(&state).into()
}

#[tauri::command(rename = "backup.restore")]
pub async fn sync_backup_restore<R: tauri::Runtime>(
    id: String,
    app: tauri::AppHandle<R>,
) -> CommandResult<RestoreResult> {
    let result = tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<AppState>();
        operations::restore_backup(&state, &id)
    })
    .await;
    into_command(
        result
            .map_err(|e| AppError::internal(format!("restore worker failed: {e}")))
            .and_then(|r| r),
    )
}

#[tauri::command(rename = "backup.delete")]
pub fn sync_backup_delete(id: String, state: tauri::State<'_, AppState>) -> CommandResult<()> {
    operations::sync_backup_delete(id, &state).into()
}
