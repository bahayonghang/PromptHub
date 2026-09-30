use crate::error::CommandResult;
use crate::models::DashboardStats;
use crate::services::dashboard;
use crate::state::AppState;

use super::{into_command, read_conn};

#[tauri::command(rename = "dashboard.stats")]
pub fn dashboard_stats(state: tauri::State<'_, AppState>) -> CommandResult<DashboardStats> {
    into_command(read_conn(&state).and_then(|conn| dashboard::stats(&conn)))
}
