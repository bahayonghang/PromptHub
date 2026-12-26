use prompthub_core::{
    commands::prompt_type as operations, error::CommandResult, models::PromptTypeDefinition,
    services::prompt_type::PromptTypeCreate, state::AppState,
};

#[tauri::command(rename = "promptType.list")]
pub fn prompt_type_list(
    state: tauri::State<'_, AppState>,
) -> CommandResult<Vec<PromptTypeDefinition>> {
    operations::prompt_type_list(&state).into()
}

#[tauri::command(rename = "promptType.create")]
pub fn prompt_type_create(
    input: PromptTypeCreate,
    state: tauri::State<'_, AppState>,
) -> CommandResult<PromptTypeDefinition> {
    operations::prompt_type_create(input, &state).into()
}
