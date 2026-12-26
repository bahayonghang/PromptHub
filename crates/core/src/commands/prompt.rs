use std::collections::HashMap;

use crate::error::AppError;
use crate::models::{Prompt, PromptCounts, PromptPage, SearchQuery};
use crate::services::prompt::{self, PromptCopy, PromptCreate, PromptUpdate};
use crate::state::AppState;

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

pub fn prompt_counts(state: &AppState) -> Result<PromptCounts, AppError> {
    read_conn(state).and_then(|conn| prompt::counts(&conn))
}

pub fn prompt_create(input: PromptCreate, state: &AppState) -> Result<Prompt, AppError> {
    super::with_access(state, || {
        conn(state).and_then(|conn| prompt::create_secure(&conn, &state.encryption, input))
    })
}

pub fn prompt_update(
    id: String,
    patch: PromptUpdate,
    state: &AppState,
) -> Result<Prompt, AppError> {
    super::with_access(state, || {
        conn(state).and_then(|conn| prompt::update_secure(&conn, &state.encryption, &id, patch))
    })
}

pub fn prompt_delete(id: String, state: &AppState) -> Result<(), AppError> {
    conn(state).and_then(|conn| prompt::delete(&conn, &id))
}

pub fn prompt_duplicate(id: String, state: &AppState) -> Result<Prompt, AppError> {
    super::with_access(state, || {
        conn(state).and_then(|conn| {
            let duplicated = prompt::duplicate(&conn, &id)?;
            let key = crate::services::security::unlocked_key(&state.encryption)?;
            prompt::present_prompt(duplicated, key.as_deref())
        })
    })
}

pub fn prompt_batch_move(
    ids: Vec<String>,
    folder_id: Option<String>,
    state: &AppState,
) -> Result<(), AppError> {
    conn(state).and_then(|conn| prompt::batch_move(&conn, &ids, folder_id.as_deref()))
}

pub fn prompt_batch_tag(
    ids: Vec<String>,
    tags: Vec<String>,
    state: &AppState,
) -> Result<(), AppError> {
    conn(state).and_then(|conn| prompt::batch_tag(&conn, &ids, &tags))
}

pub fn prompt_batch_delete(ids: Vec<String>, state: &AppState) -> Result<(), AppError> {
    conn(state).and_then(|conn| prompt::batch_delete(&conn, &ids))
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

pub fn prompt_tag_rename(old: String, new: String, state: &AppState) -> Result<(), AppError> {
    conn(state).and_then(|conn| prompt::tag_rename(&conn, &old, &new))
}

pub fn prompt_tag_delete(tag: String, state: &AppState) -> Result<(), AppError> {
    conn(state).and_then(|conn| prompt::tag_delete(&conn, &tag))
}
