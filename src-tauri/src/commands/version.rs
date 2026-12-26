use prompthub_core::{
    commands::version as operations,
    error::CommandResult,
    models::{Prompt, PromptVersion},
    state::AppState,
};

#[tauri::command(rename = "version.list")]
pub fn prompt_version_list(
    prompt_id: String,
    state: tauri::State<'_, AppState>,
) -> CommandResult<Vec<PromptVersion>> {
    operations::prompt_version_list(prompt_id, &state).into()
}

#[tauri::command(rename = "version.create")]
pub fn prompt_version_create(
    prompt_id: String,
    note: Option<String>,
    state: tauri::State<'_, AppState>,
) -> CommandResult<PromptVersion> {
    operations::prompt_version_create(prompt_id, note, &state).into()
}

#[tauri::command(rename = "version.rollback")]
pub fn prompt_version_rollback(
    prompt_id: String,
    version: i64,
    state: tauri::State<'_, AppState>,
) -> CommandResult<Prompt> {
    operations::prompt_version_rollback(prompt_id, version, &state).into()
}
