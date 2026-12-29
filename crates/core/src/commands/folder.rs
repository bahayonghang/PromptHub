use crate::error::AppError;
use crate::models::Folder;
use crate::services::folder::{self, CreateFolderInput, FolderChange};
use crate::state::{AppState, AuthorizationSnapshot};

use super::{conn, read_conn};

pub fn folder_list(state: &AppState) -> Result<Vec<Folder>, AppError> {
    read_conn(state).and_then(|conn| folder::list(&conn))
}

pub fn folder_create(input: CreateFolderInput, state: &AppState) -> Result<Folder, AppError> {
    conn(state).and_then(|conn| folder::create(&conn, input))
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
