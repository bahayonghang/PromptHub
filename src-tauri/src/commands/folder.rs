use prompthub_core::{
    commands::folder as operations,
    error::CommandResult,
    models::Folder,
    services::folder::{CreateFolderInput, UpdateFolderInput},
    state::AppState,
};

#[tauri::command(rename = "folder.list")]
pub fn folder_list(state: tauri::State<'_, AppState>) -> CommandResult<Vec<Folder>> {
    operations::folder_list(&state).into()
}

#[tauri::command(rename = "folder.create")]
pub fn folder_create(
    input: CreateFolderInput,
    state: tauri::State<'_, AppState>,
) -> CommandResult<Folder> {
    operations::folder_create(input, &state).into()
}

#[tauri::command(rename = "folder.update")]
pub fn folder_update(
    id: String,
    patch: UpdateFolderInput,
    state: tauri::State<'_, AppState>,
) -> CommandResult<Folder> {
    operations::folder_update(id, patch, &state).into()
}

#[tauri::command(rename = "folder.delete")]
pub fn folder_delete(id: String, state: tauri::State<'_, AppState>) -> CommandResult<()> {
    operations::folder_delete(id, &state).into()
}

#[tauri::command(rename = "folder.reorder")]
pub fn folder_reorder(
    ordered_ids: Vec<String>,
    state: tauri::State<'_, AppState>,
) -> CommandResult<()> {
    operations::folder_reorder(ordered_ids, &state).into()
}
