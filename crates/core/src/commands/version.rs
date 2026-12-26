use crate::error::AppError;
use crate::models::{Prompt, PromptVersion};
use crate::services::{prompt, version};
use crate::state::{AppState, AuthorizationSnapshot};

use super::{conn, read_conn};

pub fn prompt_version_list(
    prompt_id: String,
    state: &AppState,
) -> Result<Vec<PromptVersion>, AppError> {
    super::with_access(state, || {
        read_conn(state).and_then(|conn| {
            let key = crate::services::security::unlocked_key(&state.encryption)?;
            let tx = conn
                .unchecked_transaction()
                .map_err(|_| AppError::internal("failed to begin version read"))?;
            let rows = version::list(&tx, &prompt_id)?;
            drop(tx);
            rows.into_iter()
                .map(|revision| prompt::present_version(revision, key.as_deref()))
                .collect()
        })
    })
}

pub fn prompt_version_create(
    prompt_id: String,
    note: Option<String>,
    state: &AppState,
) -> Result<PromptVersion, AppError> {
    super::write_with_access(state, |conn, key| {
        version::create_checked(conn, &prompt_id, note, None, key, |_, revision| {
            prompt::present_version(revision, key)
        })
    })
}

pub fn prompt_version_rollback(
    prompt_id: String,
    version: i64,
    state: &AppState,
) -> Result<Prompt, AppError> {
    super::write_with_access(state, |conn, key| {
        version::rollback_checked(conn, &prompt_id, version, None, key)
    })
}

/// The editor needs the exact new head, not a second read after commit.
pub fn prompt_version_create_at(
    id: &str,
    note: String,
    expected: i64,
    submitted: AuthorizationSnapshot,
    state: &AppState,
) -> Result<Prompt, AppError> {
    if note.trim().is_empty() {
        return Err(AppError::validation("a snapshot name is required"));
    }
    let connection = conn(state)?;
    state.with_admitted_key(submitted, |key| {
        version::create_checked(&connection, id, Some(note), Some(expected), key, |p, _| {
            prompt::present_prompt(p, key)
        })
    })
}

pub fn prompt_version_rollback_at(
    id: &str,
    version: i64,
    expected: i64,
    submitted: AuthorizationSnapshot,
    state: &AppState,
) -> Result<Prompt, AppError> {
    let connection = conn(state)?;
    state.with_admitted_key(submitted, |key| {
        version::rollback_checked(&connection, id, version, Some(expected), key)
    })
}
