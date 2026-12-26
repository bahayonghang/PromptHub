use crate::error::AppError;
use crate::models::{RuleFileContent, RuleVersionSnapshot};
use crate::services::rules::{self, AddProjectInput};
use crate::state::AppState;

use super::{conn, read_conn};

fn managed_dir(state: &AppState) -> std::path::PathBuf {
    state.paths.rule.join("managed")
}

fn versions_dir(state: &AppState) -> std::path::PathBuf {
    state.paths.rule.join("versions")
}

pub fn rules_list(state: &AppState) -> Result<Vec<RuleFileContent>, AppError> {
    read_conn(state).and_then(|conn| rules::list(&conn))
}

pub fn rules_scan(state: &AppState) -> Result<Vec<RuleFileContent>, AppError> {
    scan_with_state(state)
}

pub fn rules_read(id: String, state: &AppState) -> Result<RuleFileContent, AppError> {
    read_conn(state).and_then(|conn| rules::read(&conn, &id))
}

pub fn rules_save(
    id: String,
    content: String,
    source: Option<String>,
    state: &AppState,
) -> Result<RuleFileContent, AppError> {
    conn(state).and_then(|conn| {
        rules::save(
            &conn,
            &id,
            &content,
            source.as_deref(),
            &versions_dir(state),
        )
    })
}

pub fn rules_add_project(
    input: AddProjectInput,
    state: &AppState,
) -> Result<RuleFileContent, AppError> {
    conn(state).and_then(|conn| {
        rules::add_project(&conn, input, &managed_dir(state), &versions_dir(state))
    })
}

pub fn rules_remove_project(id: String, state: &AppState) -> Result<(), AppError> {
    conn(state).and_then(|conn| rules::remove_project(&conn, &id))
}

pub fn rules_delete_version(
    rule_id: String,
    version_id: String,
    state: &AppState,
) -> Result<Vec<RuleVersionSnapshot>, AppError> {
    conn(state).and_then(|conn| rules::delete_version(&conn, &rule_id, &version_id))
}

fn scan_with_state(state: &AppState) -> Result<Vec<RuleFileContent>, crate::error::AppError> {
    conn(state).and_then(|conn| rules::scan(&conn))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pending_scan_cannot_write_rule_status() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = crate::commands::startup::state_from_base(tmp.path());
        crate::commands::startup::run_startup(&state).unwrap();
        state
            .begin_handoff(std::time::Duration::ZERO)
            .unwrap()
            .pending_restart();
        assert_eq!(scan_with_state(&state).unwrap_err().code_str(), "CONFLICT");
        assert_eq!(
            crate::commands::read_conn(&state)
                .unwrap()
                .query_row("SELECT COUNT(*) FROM rules", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            0
        );
    }
}
