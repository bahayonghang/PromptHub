use prompthub_core::{
    commands::version as operations,
    models::{Prompt, PromptVersion},
    state::AppState,
};

#[tauri::command(rename = "version.list")]
pub fn prompt_version_list(
    prompt_id: String,
    state: tauri::State<'_, AppState>,
) -> super::LibraryResponse<Vec<PromptVersion>> {
    super::library_reply(&state, || {
        operations::prompt_version_list(prompt_id, &state)
    })
}

#[tauri::command(rename = "version.create")]
pub fn prompt_version_create(
    prompt_id: String,
    note: Option<String>,
    state: tauri::State<'_, AppState>,
) -> super::LibraryResponse<PromptVersion> {
    super::library_reply(&state, || {
        operations::prompt_version_create(prompt_id, note, &state)
    })
}

#[tauri::command(rename = "version.rollback")]
pub fn prompt_version_rollback(
    prompt_id: String,
    version: i64,
    state: tauri::State<'_, AppState>,
) -> super::LibraryResponse<Prompt> {
    super::library_reply(&state, || {
        operations::prompt_version_rollback(prompt_id, version, &state)
    })
}
