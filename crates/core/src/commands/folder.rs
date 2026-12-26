use crate::error::AppError;
use crate::models::Folder;
use crate::services::folder::{self, CreateFolderInput, FolderChange, UpdateFolderInput};
use crate::state::{AppState, AuthorizationSnapshot};

use super::{conn, read_conn};

pub fn folder_list(state: &AppState) -> Result<Vec<Folder>, AppError> {
    read_conn(state).and_then(|conn| folder::list(&conn))
}

pub fn folder_create(input: CreateFolderInput, state: &AppState) -> Result<Folder, AppError> {
    conn(state).and_then(|conn| folder::create(&conn, input))
}

pub fn folder_update(
    id: String,
    patch: UpdateFolderInput,
    state: &AppState,
) -> Result<Folder, AppError> {
    conn(state).and_then(|conn| folder::update(&conn, &id, patch))
}

pub fn folder_change_at(
    expected: &[Folder],
    change: FolderChange,
    submitted: AuthorizationSnapshot,
    state: &AppState,
) -> Result<Vec<Folder>, AppError> {
    let connection = conn(state)?;
    state.with_admitted_key(submitted, |key| {
        folder::change(&connection, Some(expected), change, key.is_some())
    })
}

pub fn folder_delete(id: String, state: &AppState) -> Result<(), AppError> {
    super::write_with_access(state, |conn, key| {
        folder::change(conn, None, FolderChange::Delete(id), key.is_some()).map(|_| ())
    })
}

pub fn folder_reorder(ordered_ids: Vec<String>, state: &AppState) -> Result<(), AppError> {
    conn(state).and_then(|conn| folder::reorder(&conn, &ordered_ids))
}
