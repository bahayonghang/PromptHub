use prompthub_core::{
    commands::dashboard as operations, error::CommandResult, models::DashboardStats,
    state::AppState,
};

#[tauri::command(rename = "dashboard.stats")]
pub fn dashboard_stats(state: tauri::State<'_, AppState>) -> CommandResult<DashboardStats> {
    operations::dashboard_stats(&state).into()
}
