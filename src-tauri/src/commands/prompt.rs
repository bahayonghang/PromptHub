use prompthub_core::{
    commands::prompt as operations,
    error::CommandResult,
    models::{Prompt, PromptCounts, PromptPage, SearchQuery},
    services::prompt::{self, PromptCopy, PromptCreate, PromptUpdate},
    state::AppState,
};
use std::collections::HashMap;

#[tauri::command(rename = "prompt.list")]
pub fn prompt_list(state: tauri::State<'_, AppState>) -> super::LibraryResponse<Vec<Prompt>> {
    super::library_reply(&state, || operations::prompt_list(&state))
}

#[tauri::command(rename = "prompt.get")]
pub fn prompt_get(id: String, state: tauri::State<'_, AppState>) -> super::LibraryResponse<Prompt> {
    super::library_reply(&state, || operations::prompt_get(id, &state))
}

#[tauri::command(rename = "prompt.search")]
pub fn prompt_search(
    query: SearchQuery,
    state: tauri::State<'_, AppState>,
) -> super::LibraryResponse<PromptPage> {
    super::library_reply(&state, || operations::prompt_search(query, &state))
}

#[tauri::command(rename = "prompt.counts")]
pub fn prompt_counts(state: tauri::State<'_, AppState>) -> CommandResult<PromptCounts> {
    operations::prompt_counts(&state).into()
}

#[tauri::command(rename = "prompt.create")]
pub fn prompt_create(
    input: PromptCreate,
    state: tauri::State<'_, AppState>,
) -> super::LibraryResponse<Prompt> {
    super::library_reply(&state, || operations::prompt_create(input, &state))
}

#[tauri::command(rename = "prompt.update")]
pub fn prompt_update(
    id: String,
    patch: PromptUpdate,
    state: tauri::State<'_, AppState>,
) -> super::LibraryResponse<Prompt> {
    super::library_reply(&state, || operations::prompt_update(id, patch, &state))
}

#[tauri::command(rename = "prompt.delete")]
pub fn prompt_delete(id: String, state: tauri::State<'_, AppState>) -> CommandResult<()> {
    operations::prompt_delete(id, &state).into()
}

#[tauri::command(rename = "prompt.duplicate")]
pub fn prompt_duplicate(
    id: String,
    state: tauri::State<'_, AppState>,
) -> super::LibraryResponse<Prompt> {
    super::library_reply(&state, || operations::prompt_duplicate(id, &state))
}

#[tauri::command(rename = "prompt.batchMove")]
pub fn prompt_batch_move(
    ids: Vec<String>,
    folder_id: Option<String>,
    state: tauri::State<'_, AppState>,
) -> CommandResult<()> {
    operations::prompt_batch_move(ids, folder_id, &state).into()
}

#[tauri::command(rename = "prompt.batchTag")]
pub fn prompt_batch_tag(
    ids: Vec<String>,
    tags: Vec<String>,
    state: tauri::State<'_, AppState>,
) -> CommandResult<()> {
    operations::prompt_batch_tag(ids, tags, &state).into()
}

#[tauri::command(rename = "prompt.batchDelete")]
pub fn prompt_batch_delete(
    ids: Vec<String>,
    state: tauri::State<'_, AppState>,
) -> CommandResult<()> {
    operations::prompt_batch_delete(ids, &state).into()
}

#[tauri::command(rename = "prompt.copy")]
pub fn prompt_copy(
    id: String,
    values: HashMap<String, String>,
    state: tauri::State<'_, AppState>,
) -> super::LibraryResponse<PromptCopy> {
    super::library_reply(&state, || operations::prompt_copy(id, values, &state))
}

#[tauri::command(rename = "prompt.incrementUsage")]
pub fn prompt_increment_usage(
    id: String,
    state: tauri::State<'_, AppState>,
) -> CommandResult<prompt::PromptUsage> {
    operations::prompt_increment_usage(id, &state).into()
}

#[tauri::command(rename = "reference.list")]
pub fn reference_list(
    prompt_id: String,
    state: tauri::State<'_, AppState>,
) -> CommandResult<prompthub_core::services::reference::ReferenceList> {
    operations::reference_list(prompt_id, &state).into()
}

#[tauri::command(rename = "tag.list")]
pub fn prompt_tag_list(state: tauri::State<'_, AppState>) -> CommandResult<Vec<String>> {
    operations::prompt_tag_list(&state).into()
}

#[tauri::command(rename = "tag.rename")]
pub fn prompt_tag_rename(
    old: String,
    new: String,
    state: tauri::State<'_, AppState>,
) -> CommandResult<()> {
    operations::prompt_tag_rename(old, new, &state).into()
}

#[tauri::command(rename = "tag.delete")]
pub fn prompt_tag_delete(tag: String, state: tauri::State<'_, AppState>) -> CommandResult<()> {
    operations::prompt_tag_delete(tag, &state).into()
}
