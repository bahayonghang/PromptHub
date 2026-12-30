//! Versioned tag edits for a single non-private prompt.

use std::collections::HashSet;

use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};

use crate::error::AppError;
use crate::models::{Prompt, PromptRevisionSource};
use crate::services::{prompt, version};
use crate::storage::{mapping::get_json_array, time::now_millis};

#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WriteReceipt {
    pub id: String,
    pub current_version: i64,
    pub tags: Vec<String>,
}

impl From<Prompt> for WriteReceipt {
    fn from(prompt: Prompt) -> Self {
        Self {
            id: prompt.id,
            current_version: prompt.current_version,
            tags: prompt.tags,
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

fn public_receipt(conn: &Connection, id: &str) -> Result<WriteReceipt, AppError> {
    conn.query_row(
        "SELECT id,current_version,tags FROM prompts WHERE id=?1 AND is_private=0 AND deleted_at IS NULL",
        [id],
        |row| {
            Ok(WriteReceipt {
                id: row.get("id")?,
                current_version: row.get("current_version")?,
                tags: get_json_array(row, "tags")?,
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
