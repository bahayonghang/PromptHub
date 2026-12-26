use std::collections::HashMap;

use crate::error::AppError;
use crate::models::{Prompt, PromptCounts, PromptPage, SearchQuery};
use crate::services::prompt::{self, PromptCopy, PromptCreate, PromptUpdate};
use crate::state::{AppState, AuthorizationSnapshot};

use super::{conn, read_conn};

pub fn prompt_list(state: &AppState) -> Result<Vec<Prompt>, AppError> {
    super::with_access(state, || {
        read_conn(state).and_then(|conn| prompt::list_secure(&conn, &state.encryption))
    })
}

pub fn prompt_get(id: String, state: &AppState) -> Result<Prompt, AppError> {
    super::with_access(state, || {
        read_conn(state).and_then(|conn| prompt::get_secure(&conn, &state.encryption, &id))
    })
}

pub fn prompt_search(query: SearchQuery, state: &AppState) -> Result<PromptPage, AppError> {
    super::with_access(state, || {
        read_conn(state).and_then(|conn| prompt::search_secure(&conn, &state.encryption, query))
    })
}

/// Desktop quick-open needs only public metadata, not a paginated count or
/// decrypted descriptions. The caller also fences delivery after UI dispatch.
pub fn prompt_suggestions(
    keyword: &str,
    state: &AppState,
) -> Result<Vec<prompt::Suggestion>, AppError> {
    super::with_access(state, || {
        read_conn(state).and_then(|conn| prompt::suggestions(&conn, keyword))
    })
}

pub fn prompt_counts(state: &AppState) -> Result<PromptCounts, AppError> {
    read_conn(state).and_then(|conn| prompt::counts(&conn))
}

pub fn prompt_create(input: PromptCreate, state: &AppState) -> Result<Prompt, AppError> {
    prompt_create_at(input, state.authorization_snapshot()?, state)
}

/// A queued create must not borrow a newer unlock while waiting for a worker or connection.
pub fn prompt_create_at(
    input: PromptCreate,
    submitted: AuthorizationSnapshot,
    state: &AppState,
) -> Result<Prompt, AppError> {
    let connection = conn(state)?;
    state.with_admitted_key(submitted, |key| {
        prompt::create_with_key(&connection, key, input)
    })
}

pub fn prompt_update(
    id: String,
    patch: PromptUpdate,
    state: &AppState,
) -> Result<Prompt, AppError> {
    super::write_with_access(state, |conn, key| {
        prompt::update_with_key(conn, key, &id, patch)
    })
}

pub fn prompt_delete(id: String, state: &AppState) -> Result<(), AppError> {
    conn(state).and_then(|conn| prompt::delete(&conn, &id))
}

pub fn prompt_duplicate(id: String, state: &AppState) -> Result<Prompt, AppError> {
    super::write_with_access(state, |conn, key| {
        let duplicated = prompt::duplicate(conn, &id)?;
        prompt::present_prompt(duplicated, key)
    })
}

// Queued editor actions belong to the generation that admitted the draft,
// not the one a worker happens to observe after acquiring a connection.
fn editor_write<T>(
    id: &str,
    submitted: AuthorizationSnapshot,
    state: &AppState,
    apply: impl FnOnce(&rusqlite::Connection, Option<&[u8]>) -> Result<T, AppError>,
) -> Result<T, AppError> {
    let connection = conn(state)?;
    state.with_admitted_key(submitted, |key| {
        prompt::require_editor_access(&connection, id, key)?;
        apply(&connection, key)
    })
}

pub fn prompt_update_at(
    id: String,
    patch: PromptUpdate,
    submitted: AuthorizationSnapshot,
    state: &AppState,
) -> Result<Prompt, AppError> {
    editor_write(&id, submitted, state, |conn, key| {
        prompt::update_with_key(conn, key, &id, patch)
    })
}

pub fn prompt_update_fields_at(
    id: &str,
    patch: PromptUpdate,
    guard: prompt::EditorGuard,
    submitted: AuthorizationSnapshot,
    state: &AppState,
) -> Result<Prompt, AppError> {
    if guard.previous_tags.is_some() != patch.tags.is_some()
        || (guard.clear_folder && patch.folder_id.is_some())
    {
        return Err(AppError::validation("inconsistent editor patch"));
    }
    editor_write(id, submitted, state, |conn, key| {
        prompt::update_guarded(conn, key, id, patch, guard)
    })
}

/// Use editor admission even for metadata-only changes. Return only the
/// projection affected by the save, never the Prompt's content.
pub fn prompt_favorite_at(
    id: &str,
    favorite: bool,
    submitted: AuthorizationSnapshot,
    state: &AppState,
) -> Result<prompt::FavoriteChange, AppError> {
    editor_write(id, submitted, state, |conn, _| {
        prompt::set_favorite(conn, id, favorite)
    })
}

pub fn prompt_duplicate_at(
    id: String,
    submitted: AuthorizationSnapshot,
    state: &AppState,
) -> Result<Prompt, AppError> {
    editor_write(&id, submitted, state, |conn, key| {
        prompt::present_prompt(prompt::duplicate(conn, &id)?, key)
    })
}

pub fn prompt_delete_at(
    id: String,
    submitted: AuthorizationSnapshot,
    state: &AppState,
) -> Result<(), AppError> {
    editor_write(&id, submitted, state, |conn, _| prompt::delete(conn, &id))
}

/// The selection is a snapshot of explicit identities and versions, not a query.
pub fn prompt_batch_at(
    selected: &std::collections::BTreeMap<String, i64>,
    change: prompt::BatchChange<'_>,
    submitted: AuthorizationSnapshot,
    state: &AppState,
) -> Result<(), AppError> {
    if selected.is_empty() {
        return Err(AppError::validation("select at least one prompt"));
    }
    let connection = conn(state)?;
    state.with_admitted_key(submitted, |key| {
        let ids = selected
            .iter()
            .map(|(id, version)| (id.as_str(), Some(*version)));
        prompt::apply_batch(&connection, ids, change, key.is_some())
    })
}

pub fn prompt_batch_move(
    ids: Vec<String>,
    folder_id: Option<String>,
    state: &AppState,
) -> Result<(), AppError> {
    super::write_with_access(state, |conn, key| {
        prompt::apply_batch(
            conn,
            prompt::unversioned(&ids),
            prompt::BatchChange::Move(folder_id.as_deref()),
            key.is_some(),
        )
    })
}

pub fn prompt_batch_tag(
    ids: Vec<String>,
    tags: Vec<String>,
    state: &AppState,
) -> Result<(), AppError> {
    super::write_with_access(state, |conn, key| {
        prompt::apply_batch(
            conn,
            prompt::unversioned(&ids),
            prompt::BatchChange::AddTags(&tags),
            key.is_some(),
        )
    })
}

pub fn prompt_batch_delete(ids: Vec<String>, state: &AppState) -> Result<(), AppError> {
    super::write_with_access(state, |conn, key| {
        prompt::apply_batch(
            conn,
            prompt::unversioned(&ids),
            prompt::BatchChange::Delete,
            key.is_some(),
        )
    })
}

pub fn prompt_copy(
    id: String,
    values: HashMap<String, String>,
    state: &AppState,
) -> Result<PromptCopy, AppError> {
    super::with_access(state, || {
        read_conn(state)
            .and_then(|conn| prompt::copy_secure(&conn, &state.encryption, &id, &values))
    })
}

pub fn prompt_increment_usage(
    id: String,
    state: &AppState,
) -> Result<prompt::PromptUsage, AppError> {
    conn(state).and_then(|conn| prompt::increment_usage(&conn, &id))
}

pub fn reference_list(
    prompt_id: String,
    state: &AppState,
) -> Result<crate::services::reference::ReferenceList, AppError> {
    read_conn(state).and_then(|conn| crate::services::reference::list(&conn, &prompt_id))
}

pub fn prompt_tag_list(state: &AppState) -> Result<Vec<String>, AppError> {
    read_conn(state).and_then(|conn| prompt::tag_list(&conn))
}

pub fn prompt_tag_at(
    old: &str,
    new: Option<&str>,
    submitted: AuthorizationSnapshot,
    state: &AppState,
) -> Result<(), AppError> {
    if new.is_some_and(|name| name.trim().is_empty()) {
        return Err(AppError::validation("missing tag name"));
    }
    let connection = conn(state)?;
    state.with_admitted_key(submitted, |key| {
        prompt::apply_tag(&connection, old, new, key.is_some())
    })
}

pub fn prompt_tag_rename(old: String, new: String, state: &AppState) -> Result<(), AppError> {
    prompt_tag_at(&old, Some(&new), state.authorization_snapshot()?, state)
}

pub fn prompt_tag_delete(tag: String, state: &AppState) -> Result<(), AppError> {
    prompt_tag_at(&tag, None, state.authorization_snapshot()?, state)
}
