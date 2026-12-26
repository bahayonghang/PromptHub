use crate::error::AppError;
use crate::models::PromptTypeDefinition;
use crate::services::prompt_type::{self, PromptTypeCreate};
use crate::state::AppState;

use super::{conn, read_conn};

pub fn prompt_type_list(state: &AppState) -> Result<Vec<PromptTypeDefinition>, AppError> {
    read_conn(state).and_then(|conn| prompt_type::list(&conn))
}

pub fn prompt_type_create(
    input: PromptTypeCreate,
    state: &AppState,
) -> Result<PromptTypeDefinition, AppError> {
    conn(state).and_then(|conn| prompt_type::create(&conn, input))
}
