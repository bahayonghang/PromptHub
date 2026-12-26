use crate::error::AppError;
use crate::models::DashboardStats;
use crate::services::dashboard;
use crate::state::AppState;

use super::read_conn;

pub fn dashboard_stats(state: &AppState) -> Result<DashboardStats, AppError> {
    read_conn(state).and_then(|conn| dashboard::stats(&conn))
}
