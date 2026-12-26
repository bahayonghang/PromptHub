use serde_json::Value;

use crate::error::AppError;
use crate::models::Settings;
use crate::services::settings;
use crate::state::AppState;

use super::{conn, read_conn};

pub fn settings_get(state: &AppState) -> Result<Settings, AppError> {
    read_conn(state).and_then(|conn| settings::get(&conn))
}

pub fn settings_update(patch: &Value, state: &AppState) -> Result<Settings, AppError> {
    conn(state).and_then(|conn| settings::update(&conn, &state.encryption, patch))
}

pub fn settings_list_system_fonts() -> Vec<String> {
    settings::list_system_fonts()
}
