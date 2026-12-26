use super::into_command;
use super::DesktopRuntime;
use prompthub_core::{
    commands::settings as operations, error::CommandResult, models::Settings, state::AppState,
};
use serde_json::Value;

#[tauri::command(rename = "settings.get")]
pub fn settings_get(state: tauri::State<'_, AppState>) -> CommandResult<Settings> {
    operations::settings_get(&state).into()
}

#[tauri::command(rename = "settings.update")]
pub fn settings_update<R: tauri::Runtime>(
    patch: Value,
    app: tauri::AppHandle<R>,
    state: tauri::State<'_, AppState>,
    runtime: tauri::State<'_, DesktopRuntime>,
) -> CommandResult<Settings> {
    into_command((|| {
        let language_changed = patch.get("language").is_some();
        let close_action_patched = patch.get("closeAction").is_some();
        let result = operations::settings_update(&patch, &state)?;
        if close_action_patched {
            super::window::apply_runtime_close_action(&runtime, result.close_action.as_deref())?;
        }
        if language_changed {
            if let Err(error) = super::window::rebuild_tray_menu(&app, &result.language) {
                eprintln!("PromptHub tray menu rebuild failed: {error}");
            }
        }
        Ok(result)
    })())
}

#[tauri::command(rename = "settings.list_system_fonts")]
pub fn settings_list_system_fonts() -> CommandResult<Vec<String>> {
    CommandResult::Ok(operations::settings_list_system_fonts())
}
