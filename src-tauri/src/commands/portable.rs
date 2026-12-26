use prompthub_core::{
    commands::portable as operations,
    error::CommandResult,
    services::portable::{
        BundlePreview, ImportConflictPolicy, PortableExportResult, PortableImportResult,
    },
    state::AppState,
};

#[tauri::command(rename = "prompt.bundleExport")]
pub fn prompt_bundle_export(
    destination: Option<String>,
    state: tauri::State<'_, AppState>,
) -> CommandResult<PortableExportResult> {
    operations::prompt_bundle_export(destination, &state).into()
}

#[tauri::command(rename = "prompt.bundlePreview")]
pub fn prompt_bundle_preview(
    file_path: String,
    state: tauri::State<'_, AppState>,
) -> CommandResult<BundlePreview> {
    operations::prompt_bundle_preview(file_path, &state).into()
}

#[tauri::command(rename = "prompt.bundleImport")]
pub fn prompt_bundle_import(
    file_path: String,
    policy: ImportConflictPolicy,
    state: tauri::State<'_, AppState>,
) -> CommandResult<PortableImportResult> {
    operations::prompt_bundle_import(file_path, policy, &state).into()
}
