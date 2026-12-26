use prompthub_core::{
    commands::rules as operations,
    error::CommandResult,
    models::{RuleFileContent, RuleVersionSnapshot},
    services::rules::AddProjectInput,
    state::AppState,
};

#[tauri::command(rename = "rules.list")]
pub fn rules_list(state: tauri::State<'_, AppState>) -> CommandResult<Vec<RuleFileContent>> {
    operations::rules_list(&state).into()
}

#[tauri::command(rename = "rules.scan")]
pub fn rules_scan(state: tauri::State<'_, AppState>) -> CommandResult<Vec<RuleFileContent>> {
    operations::rules_scan(&state).into()
}

#[tauri::command(rename = "rules.read")]
pub fn rules_read(id: String, state: tauri::State<'_, AppState>) -> CommandResult<RuleFileContent> {
    operations::rules_read(id, &state).into()
}

#[tauri::command(rename = "rules.save")]
pub fn rules_save(
    id: String,
    content: String,
    source: Option<String>,
    state: tauri::State<'_, AppState>,
) -> CommandResult<RuleFileContent> {
    operations::rules_save(id, content, source, &state).into()
}

#[tauri::command(rename = "rules.addProject")]
pub fn rules_add_project(
    input: AddProjectInput,
    state: tauri::State<'_, AppState>,
) -> CommandResult<RuleFileContent> {
    operations::rules_add_project(input, &state).into()
}

#[tauri::command(rename = "rules.removeProject")]
pub fn rules_remove_project(id: String, state: tauri::State<'_, AppState>) -> CommandResult<()> {
    operations::rules_remove_project(id, &state).into()
}

#[tauri::command(rename = "rules.deleteVersion")]
pub fn rules_delete_version(
    rule_id: String,
    version_id: String,
    state: tauri::State<'_, AppState>,
) -> CommandResult<Vec<RuleVersionSnapshot>> {
    operations::rules_delete_version(rule_id, version_id, &state).into()
}
