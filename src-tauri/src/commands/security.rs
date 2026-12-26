use prompthub_core::{
    commands::security as operations, error::CommandResult, services::security::SecurityStatus,
    state::AppState,
};

#[tauri::command(rename = "security.status")]
pub fn security_status(state: tauri::State<'_, AppState>) -> CommandResult<SecurityStatus> {
    operations::security_status(&state).into()
}

#[tauri::command(rename = "security.setMasterPassword")]
pub fn security_set_master_password(
    password: String,
    state: tauri::State<'_, AppState>,
) -> CommandResult<()> {
    operations::security_set_master_password(password, &state).into()
}

#[tauri::command(rename = "security.changeMasterPassword")]
pub fn security_change_master_password(
    current_password: String,
    new_password: String,
    state: tauri::State<'_, AppState>,
) -> CommandResult<()> {
    operations::security_change_master_password(current_password, new_password, &state).into()
}

#[tauri::command(rename = "security.unlock")]
pub fn security_unlock(password: String, state: tauri::State<'_, AppState>) -> CommandResult<()> {
    operations::security_unlock(password, &state).into()
}

#[tauri::command(rename = "security.lock")]
pub fn security_lock(state: tauri::State<'_, AppState>) -> CommandResult<()> {
    operations::security_lock(&state).into()
}
