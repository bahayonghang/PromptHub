//! Versioned tag edits for a single non-private prompt.

use std::collections::HashSet;

use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};

use crate::error::AppError;
use crate::models::{Prompt, PromptRevisionSource};
use crate::services::{classification, prompt, version};
use crate::storage::{mapping::get_json_array, time::now_millis};

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WriteReceipt {
    pub id: String,
    pub current_version: i64,
    pub tags: Vec<String>,
    pub agents: Vec<String>,
    pub models: Vec<String>,
}

impl From<Prompt> for WriteReceipt {
    fn from(prompt: Prompt) -> Self {
        Self {
            id: prompt.id,
            current_version: prompt.current_version,
            tags: prompt.tags,
            agents: prompt.agents,
            models: prompt.models,
        }
    }
}

/// Normalize only the incoming tags. Appending preserves existing desktop tags verbatim.
pub(crate) fn normalize_tags(tags: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    tags.iter()
        .map(|tag| tag.trim())
        .filter(|tag| !tag.is_empty() && seen.insert(*tag))
        .map(str::to_owned)
        .collect()
}

fn storage_error() -> AppError {
    AppError::internal("PromptHub could not save the tags. Check the library in PromptHub Desktop.")
}

fn classification_storage_error() -> AppError {
    AppError::internal(
        "PromptHub could not save the classification. Check the library in PromptHub Desktop.",
    )
}

fn public_receipt(conn: &Connection, id: &str) -> Result<WriteReceipt, AppError> {
    conn.query_row(
        "SELECT id,current_version,tags,agents,models FROM prompts WHERE id=?1 AND is_private=0 AND deleted_at IS NULL",
        [id],
        |row| {
            Ok(WriteReceipt {
                id: row.get("id")?,
                current_version: row.get("current_version")?,
                tags: get_json_array(row, "tags")?,
                agents: get_json_array(row, "agents")?,
                models: get_json_array(row, "models")?,
            })
        },
    )
    .optional()
    .map_err(|_| storage_error())?
    .ok_or_else(|| AppError::not_found("Prompt not found."))
}

pub fn add(conn: &Connection, id: &str, tags: &[String]) -> Result<WriteReceipt, AppError> {
    edit(conn, id, tags, None)
}

pub fn set(
    conn: &Connection,
    id: &str,
    tags: &[String],
    expected_version: i64,
) -> Result<WriteReceipt, AppError> {
    edit(conn, id, tags, Some(expected_version))
}

fn edit(
    conn: &Connection,
    id: &str,
    tags: &[String],
    expected_version: Option<i64>,
) -> Result<WriteReceipt, AppError> {
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)
        .map_err(|_| storage_error())?;
    let mut receipt = public_receipt(&tx, id)?;
    let incoming = normalize_tags(tags);
    let next = match expected_version {
        Some(version) if version != receipt.current_version => {
            return Err(AppError::conflict(
                "The prompt changed. Read it again and confirm the replacement tags.",
            ));
        }
        Some(_) => incoming,
        None => {
            let mut next = receipt.tags.clone();
            next.extend(
                incoming
                    .into_iter()
                    .filter(|tag| !receipt.tags.contains(tag)),
            );
            next
        }
    };
    if next != receipt.tags {
        tx.execute(
            "UPDATE prompts SET tags=?1, updated_at=?2 WHERE id=?3",
            params![
                serde_json::to_string(&next).map_err(|_| storage_error())?,
                now_millis(),
                id
            ],
        )
        .map_err(|_| storage_error())?;
        let updated = prompt::get(&tx, id).map_err(|_| storage_error())?;
        version::append_snapshot(&tx, &updated, None, PromptRevisionSource::Save, None)
            .map_err(|_| storage_error())?;
        receipt = public_receipt(&tx, id)?;
    }
    tx.commit().map_err(|_| storage_error())?;
    Ok(receipt)
}

pub fn add_classification(
    conn: &Connection,
    id: &str,
    agents: Option<&[String]>,
    models: Option<&[String]>,
) -> Result<WriteReceipt, AppError> {
    edit_classification(conn, id, agents, models, None)
}

pub fn set_classification(
    conn: &Connection,
    id: &str,
    agents: Option<&[String]>,
    models: Option<&[String]>,
    expected_version: i64,
) -> Result<WriteReceipt, AppError> {
    edit_classification(conn, id, agents, models, Some(expected_version))
}

fn edit_classification(
    conn: &Connection,
    id: &str,
    agents: Option<&[String]>,
    models: Option<&[String]>,
    expected_version: Option<i64>,
) -> Result<WriteReceipt, AppError> {
    if agents.is_none() && models.is_none() {
        return Err(AppError::validation(
            "At least one of agents or models is required.",
        ));
    }
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)
        .map_err(|_| classification_storage_error())?;
    let mut receipt = public_receipt(&tx, id).map_err(|error| {
        if error.code == crate::error::ErrorCode::NotFound {
            error
        } else {
            classification_storage_error()
        }
    })?;
    if let Some(version) = expected_version {
        if version != receipt.current_version {
            return Err(AppError::conflict(
                "The prompt changed. Read it again and confirm the replacement classification.",
            ));
        }
    }
    let (next_agents, next_models) = match expected_version {
        Some(_) => (
            agents
                .map(classification::normalize_agents)
                .unwrap_or_else(|| receipt.agents.clone()),
            models
                .map(classification::normalize_models)
                .unwrap_or_else(|| receipt.models.clone()),
        ),
        None => (
            agents
                .map(|incoming| classification::merge_agents(&receipt.agents, incoming))
                .unwrap_or_else(|| receipt.agents.clone()),
            models
                .map(|incoming| classification::merge_models(&receipt.models, incoming))
                .unwrap_or_else(|| receipt.models.clone()),
        ),
    };
    if next_agents != receipt.agents || next_models != receipt.models {
        tx.execute(
            "UPDATE prompts SET agents=?1, models=?2, updated_at=?3 WHERE id=?4",
            params![
                serde_json::to_string(&next_agents).map_err(|_| classification_storage_error())?,
                serde_json::to_string(&next_models).map_err(|_| classification_storage_error())?,
                now_millis(),
                id
            ],
        )
        .map_err(|_| classification_storage_error())?;
        let updated = prompt::get(&tx, id).map_err(|_| classification_storage_error())?;
        version::append_snapshot(&tx, &updated, None, PromptRevisionSource::Save, None)
            .map_err(|_| classification_storage_error())?;
        receipt = public_receipt(&tx, id).map_err(|_| classification_storage_error())?;
    }
    tx.commit().map_err(|_| classification_storage_error())?;
    Ok(receipt)
}
