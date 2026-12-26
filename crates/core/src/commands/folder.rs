use crate::error::AppError;
use crate::models::Folder;
use crate::services::folder::{self, CreateFolderInput, UpdateFolderInput};
use crate::state::AppState;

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

pub fn folder_delete(id: String, state: &AppState) -> Result<(), AppError> {
    conn(state).and_then(|conn| folder::delete(&conn, &id))
}

pub fn folder_reorder(ordered_ids: Vec<String>, state: &AppState) -> Result<(), AppError> {
    conn(state).and_then(|conn| folder::reorder(&conn, &ordered_ids))
}
