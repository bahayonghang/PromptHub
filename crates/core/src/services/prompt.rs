//! Prompt_Service: prompt CRUD operations (Requirement 6).
//!
//! This module owns the create/read/list/update/delete business rules for
//! prompts. The functions are written against a borrowed [`rusqlite::Connection`]
//! rather than reaching into global [`crate::state::AppState`], so they are
//! directly unit-testable with an in-memory pool (`storage::create_memory_pool`
//! + `storage::init_schema`) and so the Command_Layer (task 17.1) can hand them a
//!   pooled connection.
//!
//! ## Validation (no mutation on error — Req 2.3)
//!
//! Every validation runs *before* any database write, so a rejected request
//! never mutates persistent data:
//!
//! - `title` and `userPrompt` must be non-empty after trimming (Req 6.13).
//! - `promptType`, when supplied, must be one of `text` / `image` / `video`
//!   (Req 6.14); it is validated by parsing the string through the
//!   [`PromptType`] enum via serde so the wire spellings stay authoritative.
//!   When omitted on create it defaults to `text` (Req 6.6).
//!
//! ## Partial update strategy (Req 6.4)
//!
//! [`update`] uses a typed [`PromptUpdate`] patch where each field is an
//! `Option<T>`: `Some` replaces the field, `None` leaves it unchanged. The
//! implementation reads the existing prompt (returning `NOT_FOUND` when absent),
//! overlays the supplied fields, refreshes `updatedAt`, and writes the full row
//! back. Because it starts from the stored values, unsupplied fields are
//! preserved by construction (Property 7). Nullable text fields (description,
//! systemPrompt, folderId, source, notes) cannot be reset to NULL through this
//! patch shape; that is an accepted limitation for this task's scope.
//!
//! Timestamps are stored as epoch milliseconds and read back as ISO_8601 strings
//! through [`crate::storage::mapping::prompt_from_row`] (Requirement 4.9).

use std::collections::BTreeMap;
use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};

use crate::error::AppError;
use crate::models::{
    Prompt, PromptCounts, PromptListItem, PromptMessage, PromptPage, PromptRevisionSource,
    PromptType, PromptVersion, TrashPromptDetail, TrashSearchQuery, Variable,
};
use crate::models::{SearchQuery, SortField, SortOrder, TrashSortField};
use crate::state::EncryptionState;
use crate::storage::mapping::{prompt_from_row, prompt_list_item_from_row};
use crate::storage::time::now_millis;

/// Arguments for creating a prompt (Req 6.1, 6.6, 6.7).
///
/// `title` and `userPrompt` are required; every other field is optional and
/// takes its documented default when omitted. `promptType` is accepted as a raw
/// string so an out-of-domain value can be rejected with a structured
/// `VALIDATION` error (Req 6.14) rather than failing deserialization opaquely.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PromptCreate {
    /// Prompt title (required, non-empty after trimming).
    pub title: String,
    /// User prompt body (required, non-empty after trimming).
    pub user_prompt: String,
    /// Optional free-form description.
    pub description: Option<String>,
    /// Prompt kind; defaults to `text` when omitted, validated against the domain.
    pub prompt_type: Option<String>,
    /// Optional custom organizational type whose base kind must match `promptType`.
    pub type_definition_id: Option<String>,
    /// Optional system prompt.
    pub system_prompt: Option<String>,
    /// Ordered chat messages. Empty or omitted for a simple text prompt.
    pub messages: Option<Vec<PromptMessage>>,
    /// Declared variables/placeholders.
    pub variables: Option<Vec<Variable>>,
    /// Free-form tags.
    pub tags: Option<Vec<String>>,
    /// Target Agents assigned to this prompt.
    pub agents: Option<Vec<String>>,
    /// Target Models assigned to this prompt.
    pub models: Option<Vec<String>>,
    /// Containing folder, or `None` for the root level.
    pub folder_id: Option<String>,
    /// Image file references.
    pub images: Option<Vec<String>>,
    /// Video file references.
    pub videos: Option<Vec<String>>,
    /// Favorite flag (default `false`).
    pub is_favorite: Option<bool>,
    /// Pinned flag (default `false`).
    pub is_pinned: Option<bool>,
    /// Encrypt content fields at rest (requires an unlocked master key).
    pub is_private: Option<bool>,
    /// Initial usage count (default `0`).
    pub usage_count: Option<i64>,
    /// Optional source URL or reference.
    pub source: Option<String>,
    /// Optional personal notes.
    pub notes: Option<String>,
}

/// Partial-update patch for a prompt (Req 6.4).
///
/// Each `Some` field replaces the stored value; each `None` field is left
/// unchanged. `promptType`, when supplied, is validated against the domain
/// (Req 6.14).
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PromptUpdate {
    /// Replacement title.
    pub title: Option<String>,
    /// Replacement user prompt.
    pub user_prompt: Option<String>,
    /// Replacement description.
    pub description: Option<String>,
    /// Replacement prompt kind (validated against the domain).
    pub prompt_type: Option<String>,
    /// Omitted preserves the reference; null clears it; a string assigns it.
    pub type_definition_id: Option<Option<String>>,
    /// Replacement system prompt.
    pub system_prompt: Option<String>,
    /// Replacement ordered chat messages.
    pub messages: Option<Vec<PromptMessage>>,
    /// Replacement variables.
    pub variables: Option<Vec<Variable>>,
    /// Replacement tags.
    pub tags: Option<Vec<String>>,
    /// Replacement Target Agents.
    pub agents: Option<Vec<String>>,
    /// Replacement Target Models.
    pub models: Option<Vec<String>>,
    /// Replacement folder association.
    pub folder_id: Option<String>,
    /// Replacement image references.
    pub images: Option<Vec<String>>,
    /// Replacement video references.
    pub videos: Option<Vec<String>>,
    /// Replacement favorite flag.
    pub is_favorite: Option<bool>,
    /// Replacement pinned flag.
    pub is_pinned: Option<bool>,
    /// Replacement private-content flag.
    pub is_private: Option<bool>,
    /// Replacement usage count.
    pub usage_count: Option<i64>,
    /// Replacement source.
    pub source: Option<String>,
    /// Replacement notes.
    pub notes: Option<String>,
    /// Replacement last-AI-response.
    pub last_ai_response: Option<String>,
}

/// Maps a raw rusqlite error into an `INTERNAL` [`AppError`].
fn db_err(context: &str, e: rusqlite::Error) -> AppError {
    AppError::internal(format!("{context}: {e}"))
}

/// Serializes a slice to a JSON array TEXT column value (`[]` when empty).
fn json_array<T: Serialize>(items: &[T]) -> String {
    serde_json::to_string(items).unwrap_or_else(|_| "[]".to_string())
}

/// Validates and resolves a supplied `promptType` string against the domain.
///
/// Returns a `VALIDATION` error when the value is not one of `text`, `image`,
/// or `video` (Req 6.14). Parsing goes through serde so the wire spellings in
/// [`PromptType`] remain the single source of truth.
fn parse_prompt_type(raw: &str) -> Result<PromptType, AppError> {
    serde_json::from_value::<PromptType>(serde_json::Value::String(raw.to_string())).map_err(|_| {
        AppError::validation(format!(
            "invalid promptType `{raw}`; expected one of `text`, `image`, `video`"
        ))
    })
}

/// Returns the wire-spelling stored in the `prompt_type` column for a [`PromptType`].
fn prompt_type_wire(prompt_type: PromptType) -> &'static str {
    match prompt_type {
        PromptType::Text => "text",
        PromptType::Image => "image",
        PromptType::Video => "video",
    }
}

fn resolve_prompt_type_reference(
    conn: &Connection,
    requested_prompt_type: Option<PromptType>,
    type_definition_id: Option<String>,
    fallback_prompt_type: PromptType,
) -> Result<(PromptType, Option<String>), AppError> {
    let Some(id) = type_definition_id else {
        return Ok((requested_prompt_type.unwrap_or(fallback_prompt_type), None));
    };
    let definition = crate::services::prompt_type::get(conn, &id)?;
    if requested_prompt_type.is_some_and(|prompt_type| prompt_type != definition.base_kind) {
        return Err(AppError::validation(format!(
            "promptType does not match prompt type definition `{id}`"
        )));
    }
    Ok((definition.base_kind, Some(id)))
}

fn validate_messages(messages: &[PromptMessage]) -> Result<(), AppError> {
    for (index, message) in messages.iter().enumerate() {
        if !matches!(message.role.as_str(), "system" | "user" | "assistant") {
            return Err(AppError::validation(format!(
                "messages[{index}].role must be system, user, or assistant"
            )));
        }
        if message.content.trim().is_empty() {
            return Err(AppError::validation(format!(
                "messages[{index}].content is required"
            )));
        }
    }
    Ok(())
}

pub(crate) const INSERT_PROMPT: &str = "INSERT INTO prompts \
     (id, title, description, prompt_type, type_definition_id, system_prompt, user_prompt, messages, variables, tags, \
      agents, models, folder_id, images, videos, is_favorite, is_pinned, is_private, current_version, usage_count, \
      source, notes, last_ai_response, created_at, updated_at) \
     VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25)";

/// Creates a prompt and returns the stored record (Req 6.1, 6.6, 6.7).
///
/// Validates non-empty `title`/`userPrompt` (Req 6.13) and the optional
/// `promptType` (Req 6.14) before writing. Generates a UUID identifier, sets
/// `createdAt` equal to `updatedAt` at creation (Req 6.1), defaults `promptType`
/// to `text`, and persists variables, tags, image/video references, the
/// favorite/pinned flags, usage count, source, and notes (Req 6.7).
pub fn create(conn: &Connection, input: PromptCreate) -> Result<Prompt, AppError> {
    let scan = crate::services::reference::ReferenceScan::from_create(&input);
    create_inner(conn, input, scan)
}

fn create_inner(
    conn: &Connection,
    input: PromptCreate,
    scan: crate::services::reference::ReferenceScan,
) -> Result<Prompt, AppError> {
    if input.title.trim().is_empty() {
        return Err(AppError::validation("title is required"));
    }
    let messages = input.messages.unwrap_or_default();
    validate_messages(&messages)?;
    if input.user_prompt.trim().is_empty() && messages.is_empty() {
        return Err(AppError::validation(
            "userPrompt or at least one chat message is required",
        ));
    }
    let requested_prompt_type = match input.prompt_type.as_deref() {
        Some(raw) => parse_prompt_type(raw)?,
        None => PromptType::Text,
    };
    let (prompt_type, type_definition_id) = resolve_prompt_type_reference(
        conn,
        input
            .prompt_type
            .as_deref()
            .map(parse_prompt_type)
            .transpose()?,
        input.type_definition_id,
        requested_prompt_type,
    )?;

    let id = uuid::Uuid::new_v4().to_string();
    let now = now_millis();
    let variables = json_array(&input.variables.unwrap_or_default());
    let messages = json_array(&messages);
    let tags = json_array(&input.tags.unwrap_or_default());
    let agents = json_array(&crate::services::classification::normalize_agents(
        &input.agents.unwrap_or_default(),
    ));
    let models = json_array(&crate::services::classification::normalize_models(
        &input.models.unwrap_or_default(),
    ));
    let images = json_array(&input.images.unwrap_or_default());
    let videos = json_array(&input.videos.unwrap_or_default());

    let tx = conn
        .unchecked_transaction()
        .map_err(|e| db_err("failed to begin create-prompt transaction", e))?;
    tx.execute(
        INSERT_PROMPT,
        params![
            id,
            input.title,
            input.description,
            prompt_type_wire(prompt_type),
            type_definition_id,
            input.system_prompt,
            input.user_prompt,
            messages,
            variables,
            tags,
            agents,
            models,
            input.folder_id,
            images,
            videos,
            input.is_favorite.unwrap_or(false),
            input.is_pinned.unwrap_or(false),
            input.is_private.unwrap_or(false),
            0_i64,
            input.usage_count.unwrap_or(0),
            input.source,
            input.notes,
            None::<String>,
            now,
            now,
        ],
    )
    .map_err(|e| db_err("failed to insert prompt", e))?;
    let created = get(&tx, &id)?;
    crate::services::version::append_snapshot(
        &tx,
        &created,
        None,
        PromptRevisionSource::Create,
        None,
    )?;
    crate::services::reference::resolve_and_store(&tx, &id, &scan)?;
    let saved = get(&tx, &id)?;
    tx.commit()
        .map_err(|e| db_err("failed to commit create-prompt transaction", e))?;
    Ok(saved)
}

/// Fetches an active prompt by identifier (Req 6.2), returning `NOT_FOUND` when
/// absent or in Trash (Req 6.12).
pub fn get(conn: &Connection, id: &str) -> Result<Prompt, AppError> {
    conn.query_row(
        "SELECT * FROM prompts WHERE id = ?1 AND deleted_at IS NULL",
        [id],
        prompt_from_row,
    )
    .optional()
    .map_err(|e| db_err("failed to read prompt", e))?
    .ok_or_else(|| AppError::not_found(format!("prompt `{id}` not found")))
}

/// Editing requires access to the full record, even for a title-only change.
/// Check the stored flag without decoding a second copy of the Prompt body.
pub(crate) fn require_editor_access(
    conn: &Connection,
    id: &str,
    key: Option<&[u8]>,
) -> Result<(), AppError> {
    if key.is_none() {
        let private: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM prompts WHERE id = ?1 AND is_private = 1 AND deleted_at IS NULL)",
                [id],
                |row| row.get(0),
            )
            .map_err(|e| db_err("failed to check prompt privacy", e))?;
        if private {
            return Err(AppError::unauthorized("Unlock the library before editing."));
        }
    }
    Ok(())
}

/// The helper cannot distinguish a private or trashed row from a missing id.
pub(crate) fn get_non_private(conn: &Connection, id: &str) -> Result<Prompt, AppError> {
    conn.query_row(
        "SELECT * FROM prompts WHERE id = ?1 AND is_private = 0 AND deleted_at IS NULL",
        [id],
        prompt_from_row,
    )
    .optional()
    .map_err(|_| AppError::internal("PromptHub could not read this prompt."))?
    .ok_or_else(|| AppError::not_found("Prompt not found."))
}

/// Returns all active stored prompts (Req 6.3), or an empty vector when none exist.
///
/// Ordered by creation time ascending for a stable, intuitive listing.
pub fn list(conn: &Connection) -> Result<Vec<Prompt>, AppError> {
    let mut stmt = conn
        .prepare("SELECT * FROM prompts WHERE deleted_at IS NULL ORDER BY created_at ASC, id ASC")
        .map_err(|e| db_err("failed to prepare prompt list", e))?;
    let rows = stmt
        .query_map([], prompt_from_row)
        .map_err(|e| db_err("failed to query prompts", e))?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| db_err("failed to map prompt rows", e))
}

/// Applies a partial update to an existing prompt and returns it (Req 6.4).
///
/// Supplied fields replace their stored values; unsupplied fields are preserved.
/// `updatedAt` is always refreshed to the current time. Returns `NOT_FOUND` when
/// the prompt does not exist (Req 6.12); a supplied invalid `promptType` is
/// rejected with `VALIDATION` before any write (Req 6.14).
pub fn update(conn: &Connection, id: &str, patch: PromptUpdate) -> Result<Prompt, AppError> {
    let existing = get(conn, id)?;
    let scan = crate::services::reference::ReferenceScan::from_update(&patch, &existing);
    update_checked(conn, id, patch, scan, EditorGuard::default())
}

/// Compare tags and classification against the editor's original selection and
/// distinguish an explicit folder removal from a patch that leaves the folder unchanged.
#[derive(Default)]
pub struct EditorGuard {
    pub previous_tags: Option<Vec<String>>,
    pub previous_agents: Option<Vec<String>>,
    pub previous_models: Option<Vec<String>>,
    pub clear_folder: bool,
}

fn update_checked(
    conn: &Connection,
    id: &str,
    patch: PromptUpdate,
    scan: crate::services::reference::ReferenceScan,
    guard: EditorGuard,
) -> Result<Prompt, AppError> {
    // Validate the optional promptType before touching the database so a rejected
    // request never mutates stored data (Req 2.3).
    let new_prompt_type = match patch.prompt_type.as_deref() {
        Some(raw) => Some(parse_prompt_type(raw)?),
        None => None,
    };

    // Read omitted fields under the write lock so a desktop body save preserves
    // tags committed by another writer while this save was waiting.
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)
        .map_err(|e| db_err("failed to begin update-prompt transaction", e))?;
    let existing = get(&tx, id)?;

    let title = patch.title.unwrap_or_else(|| existing.title.clone());
    let description = patch.description.or_else(|| existing.description.clone());
    let type_definition_id = patch
        .type_definition_id
        .unwrap_or_else(|| existing.type_definition_id.clone());
    let (prompt_type, type_definition_id) = resolve_prompt_type_reference(
        &tx,
        new_prompt_type,
        type_definition_id,
        existing.prompt_type,
    )?;
    let system_prompt = patch
        .system_prompt
        .or_else(|| existing.system_prompt.clone());
    let user_prompt = patch
        .user_prompt
        .unwrap_or_else(|| existing.user_prompt.clone());
    let messages = patch.messages.unwrap_or_else(|| existing.messages.clone());
    validate_messages(&messages)?;
    if user_prompt.trim().is_empty() && messages.is_empty() {
        return Err(AppError::validation(
            "userPrompt or at least one chat message is required",
        ));
    }
    let variables = patch
        .variables
        .unwrap_or_else(|| existing.variables.clone());
    if guard
        .previous_tags
        .zip(patch.tags.as_ref())
        .is_some_and(|(before, after)| before != existing.tags && *after != existing.tags)
    {
        return Err(AppError::conflict("tags changed during editing")
            .with_details(serde_json::json!({ "field": "tags" })));
    }
    let tags = patch.tags.unwrap_or_else(|| existing.tags.clone());
    let normalized_agents = patch
        .agents
        .as_deref()
        .map(crate::services::classification::normalize_agents);
    if guard
        .previous_agents
        .as_deref()
        .zip(normalized_agents.as_deref())
        .is_some_and(|(before, after)| {
            let before = crate::services::classification::normalize_agents(before);
            before != existing.agents && after != existing.agents.as_slice()
        })
    {
        return Err(AppError::conflict("agents changed during editing")
            .with_details(serde_json::json!({ "field": "agents" })));
    }
    let agents = normalized_agents.unwrap_or_else(|| existing.agents.clone());
    let normalized_models = patch
        .models
        .as_deref()
        .map(crate::services::classification::normalize_models);
    if guard
        .previous_models
        .as_deref()
        .zip(normalized_models.as_deref())
        .is_some_and(|(before, after)| {
            let before = crate::services::classification::normalize_models(before);
            before != existing.models && after != existing.models.as_slice()
        })
    {
        return Err(AppError::conflict("models changed during editing")
            .with_details(serde_json::json!({ "field": "models" })));
    }
    let models = normalized_models.unwrap_or_else(|| existing.models.clone());
    let folder_id = if guard.clear_folder {
        None
    } else {
        patch.folder_id.or_else(|| existing.folder_id.clone())
    };
    let images = patch.images.unwrap_or_else(|| existing.images.clone());
    let videos = patch.videos.unwrap_or_else(|| existing.videos.clone());
    let is_favorite = patch.is_favorite.unwrap_or(existing.is_favorite);
    let is_pinned = patch.is_pinned.unwrap_or(existing.is_pinned);
    let is_private = patch.is_private.unwrap_or(existing.is_private);
    let usage_count = patch.usage_count.unwrap_or(existing.usage_count);
    let source = patch.source.or_else(|| existing.source.clone());
    let notes = patch.notes.or_else(|| existing.notes.clone());
    let last_ai_response = patch
        .last_ai_response
        .or_else(|| existing.last_ai_response.clone());

    let revision_changed = title != existing.title
        || description != existing.description
        || prompt_type != existing.prompt_type
        || type_definition_id != existing.type_definition_id
        || system_prompt != existing.system_prompt
        || user_prompt != existing.user_prompt
        || messages != existing.messages
        || variables != existing.variables
        || tags != existing.tags
        || agents != existing.agents
        || models != existing.models
        || folder_id != existing.folder_id
        || images != existing.images
        || videos != existing.videos
        || is_favorite != existing.is_favorite
        || is_pinned != existing.is_pinned
        || is_private != existing.is_private
        || source != existing.source
        || notes != existing.notes
        || last_ai_response != existing.last_ai_response;
    if !revision_changed && usage_count == existing.usage_count {
        return Ok(existing);
    }

    let now = now_millis();
    tx.execute(
        "UPDATE prompts SET \
         title=?1, description=?2, prompt_type=?3, type_definition_id=?4, system_prompt=?5, user_prompt=?6, messages=?7, \
         variables=?8, tags=?9, agents=?10, models=?11, folder_id=?12, images=?13, videos=?14, is_favorite=?15, \
         is_pinned=?16, is_private=?17, usage_count=?18, source=?19, notes=?20, last_ai_response=?21, \
         updated_at=?22 \
         WHERE id=?23 AND deleted_at IS NULL",
        params![
            title,
            description,
            prompt_type_wire(prompt_type),
            type_definition_id,
            system_prompt,
            user_prompt,
            json_array(&messages),
            json_array(&variables),
            json_array(&tags),
            json_array(&agents),
            json_array(&models),
            folder_id,
            json_array(&images),
            json_array(&videos),
            is_favorite,
            is_pinned,
            is_private,
            usage_count,
            source,
            notes,
            last_ai_response,
            now,
            id,
        ],
    )
    .map_err(|e| db_err("failed to update prompt", e))?;
    let updated = get(&tx, id)?;
    if revision_changed {
        crate::services::version::append_snapshot(
            &tx,
            &updated,
            None,
            PromptRevisionSource::Save,
            None,
        )?;
    }
    crate::services::reference::resolve_and_store(&tx, id, &scan)?;
    tx.commit()
        .map_err(|e| db_err("failed to commit update-prompt transaction", e))?;
    get(conn, id)
}

fn required_private_key(key: Option<&[u8]>) -> Result<&[u8], AppError> {
    key.ok_or_else(|| AppError::unauthorized("unlock the prompt library to access private content"))
}

fn encrypt_optional(value: Option<String>, key: &[u8]) -> Result<Option<String>, AppError> {
    value
        .map(|value| crate::services::security::encrypt(&value, key))
        .transpose()
}

fn decrypt_optional(value: Option<String>, key: &[u8]) -> Result<Option<String>, AppError> {
    value
        .map(|value| crate::services::security::decrypt(&value, key))
        .transpose()
}

fn encrypt_messages(
    messages: Vec<PromptMessage>,
    key: &[u8],
) -> Result<Vec<PromptMessage>, AppError> {
    messages
        .into_iter()
        .map(|mut message| {
            message.content = crate::services::security::encrypt(&message.content, key)?;
            Ok(message)
        })
        .collect()
}

fn decrypt_messages(
    messages: Vec<PromptMessage>,
    key: &[u8],
) -> Result<Vec<PromptMessage>, AppError> {
    messages
        .into_iter()
        .map(|mut message| {
            message.content = crate::services::security::decrypt(&message.content, key)?;
            Ok(message)
        })
        .collect()
}

pub(crate) fn present_prompt(mut prompt: Prompt, key: Option<&[u8]>) -> Result<Prompt, AppError> {
    if !prompt.is_private {
        return Ok(prompt);
    }
    let Some(key) = key else {
        prompt.description = None;
        prompt.system_prompt = None;
        prompt.user_prompt.clear();
        prompt.messages.clear();
        prompt.source = None;
        prompt.notes = None;
        prompt.last_ai_response = None;
        prompt.is_locked = true;
        return Ok(prompt);
    };

    prompt.description = decrypt_optional(prompt.description, key)?;
    prompt.system_prompt = decrypt_optional(prompt.system_prompt, key)?;
    prompt.user_prompt = crate::services::security::decrypt(&prompt.user_prompt, key)?;
    prompt.messages = decrypt_messages(prompt.messages, key)?;
    prompt.source = decrypt_optional(prompt.source, key)?;
    prompt.notes = decrypt_optional(prompt.notes, key)?;
    prompt.last_ai_response = decrypt_optional(prompt.last_ai_response, key)?;
    prompt.is_locked = false;
    Ok(prompt)
}

fn present_list_item(
    mut item: PromptListItem,
    key: Option<&[u8]>,
) -> Result<PromptListItem, AppError> {
    if !item.is_private {
        return Ok(item);
    }
    let Some(key) = key else {
        item.description = None;
        item.is_locked = true;
        return Ok(item);
    };
    item.description = decrypt_optional(item.description, key)?;
    item.is_locked = false;
    Ok(item)
}

pub(crate) fn present_version(
    mut version: PromptVersion,
    key: Option<&[u8]>,
) -> Result<PromptVersion, AppError> {
    if !version.is_private {
        return Ok(version);
    }
    let Some(key) = key else {
        version.description = None;
        version.system_prompt = None;
        version.user_prompt.clear();
        version.messages.clear();
        version.source = None;
        version.notes = None;
        version.ai_response = None;
        return Ok(version);
    };

    version.description = decrypt_optional(version.description, key)?;
    version.system_prompt = decrypt_optional(version.system_prompt, key)?;
    version.user_prompt = crate::services::security::decrypt(&version.user_prompt, key)?;
    version.messages = decrypt_messages(version.messages, key)?;
    version.source = decrypt_optional(version.source, key)?;
    version.notes = decrypt_optional(version.notes, key)?;
    version.ai_response = decrypt_optional(version.ai_response, key)?;
    Ok(version)
}

pub fn create_secure(
    conn: &Connection,
    encryption: &Mutex<EncryptionState>,
    input: PromptCreate,
) -> Result<Prompt, AppError> {
    crate::services::security::with_current_key(encryption, |key| create_with_key(conn, key, input))
}

pub(crate) fn create_with_key(
    conn: &Connection,
    key: Option<&[u8]>,
    mut input: PromptCreate,
) -> Result<Prompt, AppError> {
    let scan = crate::services::reference::ReferenceScan::from_create(&input);
    if input.is_private.unwrap_or(false) {
        let key = required_private_key(key)?;
        input.description = encrypt_optional(input.description, key)?;
        input.system_prompt = encrypt_optional(input.system_prompt, key)?;
        input.user_prompt = crate::services::security::encrypt(&input.user_prompt, key)?;
        input.messages = Some(encrypt_messages(input.messages.unwrap_or_default(), key)?);
        input.source = encrypt_optional(input.source, key)?;
        input.notes = encrypt_optional(input.notes, key)?;
    }
    let stored = create_inner(conn, input, scan)?;
    present_prompt(stored, key)
}

pub fn update_secure(
    conn: &Connection,
    encryption: &Mutex<EncryptionState>,
    id: &str,
    patch: PromptUpdate,
) -> Result<Prompt, AppError> {
    crate::services::security::with_current_key(encryption, |key| {
        update_with_key(conn, key, id, patch)
    })
}

pub(crate) fn update_with_key(
    conn: &Connection,
    key: Option<&[u8]>,
    id: &str,
    patch: PromptUpdate,
) -> Result<Prompt, AppError> {
    update_guarded(conn, key, id, patch, EditorGuard::default())
}

pub(crate) fn update_guarded(
    conn: &Connection,
    key: Option<&[u8]>,
    id: &str,
    mut patch: PromptUpdate,
    guard: EditorGuard,
) -> Result<Prompt, AppError> {
    let existing = present_prompt(get(conn, id)?, key)?;
    let scan = crate::services::reference::ReferenceScan::from_update(&patch, &existing);
    let desired_private = patch.is_private.unwrap_or(existing.is_private);

    match (existing.is_private, desired_private) {
        (false, true) => {
            let key = required_private_key(key)?;
            patch.description =
                encrypt_optional(patch.description.take().or(existing.description), key)?;
            patch.system_prompt =
                encrypt_optional(patch.system_prompt.take().or(existing.system_prompt), key)?;
            patch.user_prompt = Some(crate::services::security::encrypt(
                patch
                    .user_prompt
                    .as_deref()
                    .unwrap_or(&existing.user_prompt),
                key,
            )?);
            patch.messages = Some(encrypt_messages(
                patch.messages.take().unwrap_or(existing.messages),
                key,
            )?);
            patch.source = encrypt_optional(patch.source.take().or(existing.source), key)?;
            patch.notes = encrypt_optional(patch.notes.take().or(existing.notes), key)?;
            patch.last_ai_response = encrypt_optional(
                patch.last_ai_response.take().or(existing.last_ai_response),
                key,
            )?;
        }
        (true, false) => {
            required_private_key(key)?;
            let current = existing;
            patch.description = patch.description.or(current.description);
            patch.system_prompt = patch.system_prompt.or(current.system_prompt);
            patch.user_prompt = Some(patch.user_prompt.unwrap_or(current.user_prompt));
            patch.messages = Some(patch.messages.unwrap_or(current.messages));
            patch.source = patch.source.or(current.source);
            patch.notes = patch.notes.or(current.notes);
            patch.last_ai_response = patch.last_ai_response.or(current.last_ai_response);
        }
        (true, true) => {
            let touches_content = patch.description.is_some()
                || patch.system_prompt.is_some()
                || patch.user_prompt.is_some()
                || patch.messages.is_some()
                || patch.source.is_some()
                || patch.notes.is_some()
                || patch.last_ai_response.is_some();
            if touches_content {
                let key = required_private_key(key)?;
                patch.description = encrypt_optional(patch.description, key)?;
                patch.system_prompt = encrypt_optional(patch.system_prompt, key)?;
                patch.user_prompt = patch
                    .user_prompt
                    .map(|value| crate::services::security::encrypt(&value, key))
                    .transpose()?;
                patch.messages = patch
                    .messages
                    .map(|messages| encrypt_messages(messages, key))
                    .transpose()?;
                patch.source = encrypt_optional(patch.source, key)?;
                patch.notes = encrypt_optional(patch.notes, key)?;
                patch.last_ai_response = encrypt_optional(patch.last_ai_response, key)?;
            }
        }
        (false, false) => {}
    }

    let stored = update_checked(conn, id, patch, scan, guard)?;
    present_prompt(stored, key)
}

pub fn get_secure(
    conn: &Connection,
    encryption: &Mutex<EncryptionState>,
    id: &str,
) -> Result<Prompt, AppError> {
    let key = crate::services::security::unlocked_key(encryption)?;
    present_prompt(get(conn, id)?, key.as_deref())
}

pub fn list_secure(
    conn: &Connection,
    encryption: &Mutex<EncryptionState>,
) -> Result<Vec<Prompt>, AppError> {
    let key = crate::services::security::unlocked_key(encryption)?;
    list(conn)?
        .into_iter()
        .map(|prompt| present_prompt(prompt, key.as_deref()))
        .collect()
}

pub fn search_secure(
    conn: &Connection,
    encryption: &Mutex<EncryptionState>,
    query: SearchQuery,
) -> Result<PromptPage, AppError> {
    let key = crate::services::security::unlocked_key(encryption)?;
    let mut page = search(conn, query)?;
    page.items = page
        .items
        .into_iter()
        .map(|item| present_list_item(item, key.as_deref()))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(page)
}

// A page and a sidebar refresh are independent. Within each, every query
// must see the same committed rows even while the helper accepts writes.
fn library_snapshot<T>(
    conn: &Connection,
    read: impl FnOnce(&Transaction<'_>) -> Result<T, AppError>,
) -> Result<T, AppError> {
    let snapshot = conn
        .unchecked_transaction()
        .map_err(|e| db_err("failed to open library snapshot", e))?;
    let value = read(&snapshot)?;
    snapshot
        .commit()
        .map_err(|e| db_err("failed to finish library snapshot", e))?;
    Ok(value)
}

/// Folder, tag, and library totals for the sidebar. One round trip.
pub fn counts(conn: &Connection) -> Result<PromptCounts, AppError> {
    library_snapshot(conn, sidebar_counts)
}

fn favorite_count(conn: &Connection) -> Result<u64, AppError> {
    conn.query_row(
        "SELECT COUNT(*) FROM prompts WHERE is_favorite = 1 AND deleted_at IS NULL",
        [],
        |row| row.get(0),
    )
    .map_err(|e| db_err("failed to count favorite prompts", e))
}

/// Public, body-free metadata from the same transaction as the revision.
#[derive(Debug)]
pub struct FavoriteChange {
    pub current_version: i64,
    pub updated_at: String,
    pub favorites: u64,
}

pub(crate) fn set_favorite(
    conn: &Connection,
    id: &str,
    favorite: bool,
) -> Result<FavoriteChange, AppError> {
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)
        .map_err(|e| db_err("failed to begin favorite transaction", e))?;
    // Snapshot the stored record, not a redacted or decrypted presentation.
    // Retrying an already committed request must not append another revision.
    let mut prompt = get(&tx, id)?;
    if prompt.is_favorite != favorite {
        let now = now_millis();
        tx.execute(
            "UPDATE prompts SET is_favorite = ?1, updated_at = ?2 WHERE id = ?3",
            params![favorite, now, id],
        )
        .map_err(|e| db_err("failed to update favorite", e))?;
        prompt.is_favorite = favorite;
        prompt.updated_at = crate::storage::time::millis_to_iso8601(now);
        prompt.current_version = crate::services::version::append_snapshot(
            &tx,
            &prompt,
            None,
            PromptRevisionSource::Save,
            None,
        )?
        .version;
    }
    let result = FavoriteChange {
        current_version: prompt.current_version,
        updated_at: prompt.updated_at,
        favorites: favorite_count(&tx)?,
    };
    tx.commit()
        .map_err(|e| db_err("failed to commit favorite transaction", e))?;
    Ok(result)
}

fn sidebar_counts(conn: &Transaction<'_>) -> Result<PromptCounts, AppError> {
    let total: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM prompts WHERE deleted_at IS NULL",
            [],
            |row| row.get(0),
        )
        .map_err(|e| db_err("failed to count prompts", e))?;
    let trash: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM prompts WHERE deleted_at IS NOT NULL",
            [],
            |row| row.get(0),
        )
        .map_err(|e| db_err("failed to count trashed prompts", e))?;
    let favorites = favorite_count(conn)?;

    let mut folders = BTreeMap::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT folders.id, COUNT(prompts.id)
                 FROM folders
                 LEFT JOIN prompts ON prompts.folder_id = folders.id AND prompts.deleted_at IS NULL
                 GROUP BY folders.id",
            )
            .map_err(|e| db_err("failed to prepare folder counts", e))?;
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })
            .map_err(|e| db_err("failed to query folder counts", e))?;
        for row in rows {
            let (id, n) = row.map_err(|e| db_err("failed to read folder count", e))?;
            folders.insert(
                id,
                u64::try_from(n).map_err(|_| AppError::internal("folder count was negative"))?,
            );
        }
    }

    let mut tags = BTreeMap::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT value, COUNT(DISTINCT prompts.id)
                 FROM prompts, json_each(prompts.tags)
                 WHERE prompts.deleted_at IS NULL
                 GROUP BY value",
            )
            .map_err(|e| db_err("failed to prepare tag counts", e))?;
        let rows = stmt
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })
            .map_err(|e| db_err("failed to query tag counts", e))?;
        for row in rows {
            let (name, n) = row.map_err(|e| db_err("failed to read tag count", e))?;
            tags.insert(
                name,
                u64::try_from(n).map_err(|_| AppError::internal("tag count was negative"))?,
            );
        }
    }

    let mut agent_rows = Vec::new();
    let mut model_rows = Vec::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT agents, models FROM prompts WHERE deleted_at IS NULL ORDER BY created_at ASC, id ASC",
            )
            .map_err(|e| db_err("failed to prepare classification counts", e))?;
        let rows = stmt
            .query_map([], |row| {
                Ok((
                    crate::storage::mapping::get_json_array::<String>(row, "agents")?,
                    crate::storage::mapping::get_json_array::<String>(row, "models")?,
                ))
            })
            .map_err(|e| db_err("failed to query classification counts", e))?;
        for row in rows {
            let (agents, models) =
                row.map_err(|e| db_err("failed to read classification row", e))?;
            agent_rows.push(agents);
            model_rows.push(models);
        }
    }
    let (agents, unassigned_agents) =
        crate::services::classification::aggregate_classification_counts(
            agent_rows,
            crate::services::classification::TARGET_AGENT_PRESETS,
        );
    let (models, unassigned_models) =
        crate::services::classification::aggregate_classification_counts(
            model_rows,
            crate::services::classification::TARGET_MODEL_PRESETS,
        );

    Ok(PromptCounts {
        folders,
        tags,
        agents,
        models,
        unassigned_agents,
        unassigned_models,
        total: u64::try_from(total).map_err(|_| AppError::internal("prompt count was negative"))?,
        favorites,
        trash: u64::try_from(trash).map_err(|_| AppError::internal("trash count was negative"))?,
    })
}

/// Permanently deletes a single trashed prompt inside an active transaction,
/// clearing incoming references and explicit `prompt_label_history` entries
/// while preserving `test_sets`-owned evaluation records.
fn permanent_delete_row(tx: &Transaction<'_>, id: &str) -> Result<(), AppError> {
    crate::services::reference::mark_incoming_missing(tx, id)?;
    tx.execute(
        "DELETE FROM prompt_label_history WHERE prompt_id = ?1",
        [id],
    )
    .map_err(|e| db_err("failed to delete prompt label history", e))?;
    let affected = tx
        .execute(
            "DELETE FROM prompts WHERE id = ?1 AND deleted_at IS NOT NULL",
            [id],
        )
        .map_err(|e| db_err("failed to permanently delete prompt", e))?;
    if affected == 0 {
        return Err(AppError::conflict(
            "move prompt to Trash before permanently deleting it",
        ));
    }
    Ok(())
}

/// Moves an active prompt to Trash without mutating its revisions, metadata,
/// folder assignment, or incoming reference edges.
pub fn move_to_trash(conn: &Connection, id: &str, unlocked: bool) -> Result<(), AppError> {
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)
        .map_err(|e| db_err("failed to begin move-to-trash transaction", e))?;
    apply_one(&tx, id, None, BatchChange::Trash, unlocked)?;
    tx.commit()
        .map_err(|e| db_err("failed to commit move-to-trash transaction", e))
}

/// Restores a trashed prompt back to the Active Library losslessly.
pub fn restore_from_trash(conn: &Connection, id: &str, unlocked: bool) -> Result<(), AppError> {
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)
        .map_err(|e| db_err("failed to begin restore-from-trash transaction", e))?;
    apply_one(&tx, id, None, BatchChange::Restore, unlocked)?;
    tx.commit()
        .map_err(|e| db_err("failed to commit restore-from-trash transaction", e))
}

/// Permanently deletes a single authorized trashed prompt.
pub fn delete_permanent(conn: &Connection, id: &str, unlocked: bool) -> Result<(), AppError> {
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)
        .map_err(|e| db_err("failed to begin permanent-delete transaction", e))?;
    delete_permanent_in_tx(&tx, id, unlocked)?;
    tx.commit()
        .map_err(|e| db_err("failed to commit permanent-delete transaction", e))
}

pub(crate) fn delete_permanent_in_tx(
    tx: &Transaction<'_>,
    id: &str,
    unlocked: bool,
) -> Result<(), AppError> {
    apply_one(tx, id, None, BatchChange::PermanentDelete, unlocked)
}

/// Permanently deletes every trashed prompt atomically. Refuses with
/// `UNAUTHORIZED` (deleting zero rows) if Trash holds any private prompt while
/// locked.
pub fn empty_trash(conn: &Connection, unlocked: bool) -> Result<u64, AppError> {
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)
        .map_err(|e| db_err("failed to begin empty-trash transaction", e))?;
    if !unlocked {
        let has_private: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM prompts WHERE deleted_at IS NOT NULL AND is_private = 1)",
                [],
                |row| row.get(0),
            )
            .map_err(|e| db_err("failed to inspect trashed private prompts", e))?;
        if has_private {
            return Err(AppError::unauthorized(
                "Unlock the library before emptying Trash.",
            ));
        }
    }
    let ids: Vec<String> = {
        let mut stmt = tx
            .prepare("SELECT id FROM prompts WHERE deleted_at IS NOT NULL")
            .map_err(|e| db_err("failed to list trashed prompts", e))?;
        let rows = stmt
            .query_map([], |row| row.get(0))
            .map_err(|e| db_err("failed to read trashed prompts", e))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|e| db_err("failed to collect trashed prompts", e))?
    };
    for id in &ids {
        permanent_delete_row(&tx, id)?;
    }
    tx.commit()
        .map_err(|e| db_err("failed to commit empty-trash transaction", e))?;
    Ok(ids.len() as u64)
}

/// Clones a prompt, preserving private ciphertext and starting new revision history.
pub fn duplicate(conn: &Connection, id: &str) -> Result<Prompt, AppError> {
    duplicate_with_title(conn, id, None)
}

/// Clones a prompt using an optional trimmed custom title, preserving stored
/// outgoing references by target identity for both public and private prompts.
pub fn duplicate_with_title(
    conn: &Connection,
    id: &str,
    title: Option<&str>,
) -> Result<Prompt, AppError> {
    let custom_title = match title {
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Err(AppError::validation("title is required"));
            }
            Some(trimmed)
        }
        None => None,
    };
    let source = get(conn, id)?;
    let duplicate_id = uuid::Uuid::new_v4().to_string();
    let now = now_millis();
    let title = custom_title.map_or_else(|| format!("{} copy", source.title), str::to_owned);
    let agents = crate::services::classification::normalize_agents(&source.agents);
    let models = crate::services::classification::normalize_models(&source.models);
    let tx = conn
        .unchecked_transaction()
        .map_err(|error| db_err("failed to begin duplicate transaction", error))?;
    tx.execute(
        "INSERT INTO prompts (id,title,description,prompt_type,type_definition_id,system_prompt,user_prompt,messages,variables,tags,agents,models,folder_id,images,videos,is_favorite,is_pinned,is_private,current_version,usage_count,source,notes,last_ai_response,created_at,updated_at) \
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,0,0,?19,?20,?21,?22,?22)",
        params![
            duplicate_id,
            title,
            source.description,
            prompt_type_wire(source.prompt_type),
            source.type_definition_id,
            source.system_prompt,
            source.user_prompt,
            json_array(&source.messages),
            json_array(&source.variables),
            json_array(&source.tags),
            json_array(&agents),
            json_array(&models),
            source.folder_id,
            json_array(&source.images),
            json_array(&source.videos),
            source.is_favorite,
            source.is_pinned,
            source.is_private,
            source.source,
            source.notes,
            source.last_ai_response,
            now,
        ],
    )
    .map_err(|error| db_err("failed to duplicate prompt", error))?;
    let duplicated = get(&tx, &duplicate_id)?;
    crate::services::version::append_snapshot(
        &tx,
        &duplicated,
        Some(format!("Duplicated from {}", source.id)),
        PromptRevisionSource::Create,
        None,
    )?;
    crate::services::reference::copy_outgoing(&tx, &source.id, &duplicate_id)?;
    tx.commit()
        .map_err(|error| db_err("failed to commit duplicate transaction", error))?;
    get(conn, &duplicate_id)
}

/// Per-dimension classification operation for [`BatchChange::SetClassification`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClassificationMutation<'a> {
    /// Append normalized entries while preserving existing custom casing.
    Add(&'a [String]),
    /// Replace the dimension with normalized entries (empty clears it).
    Replace(&'a [String]),
}

/// Target Agent / Target Model mutation specification for atomic batch updates.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ClassificationBatchChange<'a> {
    pub agents: Option<ClassificationMutation<'a>>,
    pub models: Option<ClassificationMutation<'a>>,
}

#[derive(Clone, Copy)]
pub enum BatchChange<'a> {
    Move(Option<&'a str>),
    AddTags(&'a [String]),
    SetClassification(ClassificationBatchChange<'a>),
    Trash,
    Restore,
    PermanentDelete,
}

/// Read targets only after acquiring the write lock. A stale, deleted or
/// inaccessible target rolls back the whole set, including its snapshots.
pub(crate) fn apply_batch(
    conn: &Connection,
    selected: &BTreeMap<String, i64>,
    change: BatchChange<'_>,
    unlocked: bool,
) -> Result<(), AppError> {
    if let BatchChange::SetClassification(spec) = change {
        if spec.agents.is_none() && spec.models.is_none() {
            return Err(AppError::validation(
                "specify at least one agent or model change",
            ));
        }
    }
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)
        .map_err(|e| db_err("failed to begin batch", e))?;
    for (id, &version) in selected {
        apply_one(&tx, id, Some(version), change, unlocked)?;
    }
    tx.commit().map_err(|e| db_err("failed to commit batch", e))
}

pub(crate) fn apply_one(
    tx: &Transaction<'_>,
    id: &str,
    version: Option<i64>,
    change: BatchChange<'_>,
    unlocked: bool,
) -> Result<(), AppError> {
    let (current, private, deleted_at): (i64, bool, Option<i64>) = tx
        .query_row(
            "SELECT current_version, is_private, deleted_at FROM prompts WHERE id = ?1",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(|e| db_err("failed to check batch target", e))?
        .ok_or_else(|| AppError::not_found("missing batch target"))?;
    let active_only = matches!(
        change,
        BatchChange::Move(_) | BatchChange::AddTags(_) | BatchChange::SetClassification(_)
    );
    if active_only && deleted_at.is_some() {
        return Err(AppError::not_found("missing batch target"));
    }
    if private && !unlocked {
        return Err(AppError::unauthorized("Unlock the library before editing."));
    }
    if version.is_some_and(|expected| expected != current) {
        return Err(AppError::conflict("batch target changed"));
    }
    let note = match change {
        BatchChange::Trash => {
            if deleted_at.is_some() {
                return Err(AppError::conflict("prompt is already in Trash"));
            }
            tx.execute(
                "UPDATE prompts SET deleted_at = ?1 WHERE id = ?2 AND deleted_at IS NULL",
                params![now_millis(), id],
            )
            .map_err(|e| db_err("failed to move prompt to Trash", e))?;
            return Ok(());
        }
        BatchChange::Restore => {
            if deleted_at.is_none() {
                return Err(AppError::conflict("prompt is not in Trash"));
            }
            tx.execute(
                "UPDATE prompts SET deleted_at = NULL WHERE id = ?1 AND deleted_at IS NOT NULL",
                [id],
            )
            .map_err(|e| db_err("failed to restore prompt from Trash", e))?;
            return Ok(());
        }
        BatchChange::PermanentDelete => {
            if deleted_at.is_none() {
                return Err(AppError::conflict(
                    "move prompt to Trash before permanently deleting it",
                ));
            }
            permanent_delete_row(tx, id)?;
            return Ok(());
        }
        BatchChange::Move(folder) => {
            let changed = tx
                .execute(
                    "UPDATE prompts SET folder_id = ?1, updated_at = ?2 WHERE id = ?3 AND deleted_at IS NULL AND folder_id IS NOT ?1",
                    params![folder, now_millis(), id],
                )
                .map_err(|e| db_err("failed to move prompt", e))?;
            if changed == 0 {
                return Ok(());
            }
            "Batch folder move"
        }
        BatchChange::AddTags(tags) => {
            let raw: String = tx
                .query_row(
                    "SELECT tags FROM prompts WHERE id = ?1 AND deleted_at IS NULL",
                    [id],
                    |row| row.get(0),
                )
                .map_err(|e| db_err("failed to read tags", e))?;
            let mut next: Vec<String> =
                serde_json::from_str(&raw).map_err(|_| AppError::parse("invalid prompt tags"))?;
            let before = next.len();
            for tag in tags
                .iter()
                .map(|tag| tag.trim())
                .filter(|tag| !tag.is_empty())
            {
                if !next.iter().any(|existing| existing == tag) {
                    next.push(tag.to_owned());
                }
            }
            if next.len() == before {
                return Ok(());
            }
            tx.execute(
                "UPDATE prompts SET tags = ?1, updated_at = ?2 WHERE id = ?3 AND deleted_at IS NULL",
                params![json_array(&next), now_millis(), id],
            )
            .map_err(|e| db_err("failed to tag prompt", e))?;
            "Batch tag update"
        }
        BatchChange::SetClassification(spec) => {
            if spec.agents.is_none() && spec.models.is_none() {
                return Err(AppError::validation(
                    "specify at least one agent or model change",
                ));
            }
            let (existing_agents, existing_models): (Vec<String>, Vec<String>) = tx
                .query_row(
                    "SELECT agents, models FROM prompts WHERE id = ?1 AND deleted_at IS NULL",
                    [id],
                    |row| {
                        Ok((
                            crate::storage::mapping::get_json_array(row, "agents")?,
                            crate::storage::mapping::get_json_array(row, "models")?,
                        ))
                    },
                )
                .map_err(|e| db_err("failed to read prompt classification", e))?;
            let next_agents = match spec.agents {
                Some(ClassificationMutation::Add(additions)) => {
                    crate::services::classification::merge_agents(&existing_agents, additions)
                }
                Some(ClassificationMutation::Replace(values)) => {
                    crate::services::classification::normalize_agents(values)
                }
                None => existing_agents.clone(),
            };
            let next_models = match spec.models {
                Some(ClassificationMutation::Add(additions)) => {
                    crate::services::classification::merge_models(&existing_models, additions)
                }
                Some(ClassificationMutation::Replace(values)) => {
                    crate::services::classification::normalize_models(values)
                }
                None => existing_models.clone(),
            };
            if next_agents == existing_agents && next_models == existing_models {
                return Ok(());
            }
            tx.execute(
                "UPDATE prompts SET agents = ?1, models = ?2, updated_at = ?3 WHERE id = ?4 AND deleted_at IS NULL",
                params![json_array(&next_agents), json_array(&next_models), now_millis(), id],
            )
            .map_err(|e| db_err("failed to update prompt classification", e))?;
            "Batch classification update"
        }
    };
    let updated = get(tx, id)?;
    crate::services::version::append_snapshot(
        tx,
        &updated,
        Some(note.into()),
        PromptRevisionSource::Save,
        None,
    )?;
    Ok(())
}

fn trash_sort_column(field: TrashSortField) -> &'static str {
    match field {
        TrashSortField::DeletedAt => "prompts.deleted_at",
        TrashSortField::Title => "prompts.title",
    }
}

/// Non-FTS Trash listing and case-insensitive substring search over public
/// title, unlocked description, and tags. Locked private descriptions are
/// redacted before matching so ciphertext and plaintext are never probed.
pub fn search_trash_secure(
    conn: &Connection,
    encryption: &Mutex<EncryptionState>,
    query: TrashSearchQuery,
) -> Result<PromptPage, AppError> {
    let key = crate::services::security::unlocked_key(encryption)?;
    library_snapshot(conn, |snapshot| {
        let limit = query.limit.map(|l| l.clamp(1, 100)).unwrap_or(50);
        let offset = query.offset.unwrap_or(0);
        let field = query.sort_by.unwrap_or_default();
        let order = query.sort_order.unwrap_or_default();
        let needle = query
            .keyword
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_lowercase);
        let sql = format!(
            "SELECT prompts.id, prompts.title, prompts.description, prompts.prompt_type, \
             prompts.type_definition_id, prompts.tags, prompts.agents, prompts.models, \
             prompts.folder_id, prompts.is_favorite, \
             prompts.is_pinned, prompts.is_private, prompts.current_version, prompts.usage_count, \
             prompts.created_at, prompts.updated_at, prompts.deleted_at \
             FROM prompts WHERE prompts.deleted_at IS NOT NULL \
             ORDER BY {} {}, prompts.id ASC",
            trash_sort_column(field),
            sort_direction(order)
        );
        let mut stmt = snapshot
            .prepare(&sql)
            .map_err(|e| db_err("failed to prepare trash search", e))?;
        let rows = stmt
            .query_map([], crate::storage::mapping::trash_list_item_from_row)
            .map_err(|e| db_err("failed to query trashed prompts", e))?;
        let raw_items = rows
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|e| db_err("failed to map trashed prompt rows", e))?;
        if let Some(needle) = needle {
            let mut matched = Vec::new();
            for item in raw_items {
                let item = present_list_item(item, key.as_deref())?;
                let title_hit = item.title.to_lowercase().contains(&needle);
                let desc_hit = item
                    .description
                    .as_deref()
                    .is_some_and(|desc| desc.to_lowercase().contains(&needle));
                let tag_hit = item
                    .tags
                    .iter()
                    .any(|tag| tag.to_lowercase().contains(&needle));
                let agent_hit = item
                    .agents
                    .iter()
                    .any(|agent| agent.to_lowercase().contains(&needle));
                let model_hit = item
                    .models
                    .iter()
                    .any(|model| model.to_lowercase().contains(&needle));
                if title_hit || desc_hit || tag_hit || agent_hit || model_hit {
                    matched.push(item);
                }
            }
            let total = matched.len() as u64;
            let items: Vec<PromptListItem> = matched
                .into_iter()
                .skip(offset as usize)
                .take(limit as usize)
                .collect();
            let has_more = u64::from(offset) + (items.len() as u64) < total;
            Ok(PromptPage {
                items,
                total,
                limit,
                offset,
                has_more,
            })
        } else {
            let total = raw_items.len() as u64;
            let items = raw_items
                .into_iter()
                .skip(offset as usize)
                .take(limit as usize)
                .map(|item| present_list_item(item, key.as_deref()))
                .collect::<Result<Vec<_>, _>>()?;
            let has_more = u64::from(offset) + (items.len() as u64) < total;
            Ok(PromptPage {
                items,
                total,
                limit,
                offset,
                has_more,
            })
        }
    })
}

/// Authorized read-only detail projection for a trashed prompt, carrying
/// `deleted_at`, surviving `folder_name`, and redacted-when-locked content.
pub fn get_trash_detail(
    conn: &Connection,
    key: Option<&[u8]>,
    id: &str,
) -> Result<TrashPromptDetail, AppError> {
    let row = conn
        .query_row(
            "SELECT p.*, f.name AS folder_name \
             FROM prompts p \
             LEFT JOIN folders f ON f.id = p.folder_id \
             WHERE p.id = ?1 AND p.deleted_at IS NOT NULL",
            [id],
            |row| {
                let prompt = prompt_from_row(row)?;
                let deleted_at =
                    crate::storage::time::millis_to_iso8601(row.get::<_, i64>("deleted_at")?);
                let folder_name: Option<String> = row.get("folder_name")?;
                Ok((prompt, deleted_at, folder_name))
            },
        )
        .optional()
        .map_err(|e| db_err("failed to read trashed prompt detail", e))?
        .ok_or_else(|| AppError::not_found(format!("trashed prompt `{id}` not found")))?;
    let (prompt, deleted_at, folder_name) = row;
    Ok(TrashPromptDetail {
        prompt: present_prompt(prompt, key)?,
        deleted_at,
        folder_name,
    })
}

// --- search (task 4.3; Req 5.3–5.10) ---------------------------------------

/// Builds a safe FTS5 `MATCH` expression from a raw keyword (Req 5.3, 5.7).
///
/// The keyword is split on whitespace and each token is wrapped in double quotes
/// (with any embedded double quote doubled, the FTS5 escape) so it is treated as
/// a literal phrase rather than an operator. The quoted phrases are joined with a
/// space, which FTS5 interprets as implicit AND, so every token must be present.
/// This neutralizes query operators and special characters (`*`, `:`, `(`, `^`,
/// `OR`, etc.) by quoting them.
///
/// Returns `None` when the keyword is empty or whitespace-only, signalling that no
/// FTS constraint should be applied. The resulting expression is still bound as a
/// SQL parameter (never interpolated); if FTS5 cannot parse it (for example a
/// phrase that tokenizes to nothing), [`search`] catches the step error and
/// returns a structured parse error instead of panicking (Req 5.7).
fn build_fts_match(keyword: &str) -> Option<String> {
    let tokens: Vec<String> = keyword
        .split_whitespace()
        .map(|token| format!("\"{}\"", token.replace('"', "\"\"")))
        .collect();
    if tokens.is_empty() {
        None
    } else {
        Some(tokens.join(" "))
    }
}

#[derive(Debug)]
pub struct Suggestion {
    pub id: String,
    pub title: String,
}

/// The palette has no filters, page cursor, or total. Like the default
/// desktop search, an empty query includes private titles, never their text.
pub(crate) fn suggestions(conn: &Connection, keyword: &str) -> Result<Vec<Suggestion>, AppError> {
    let expression = build_fts_match(keyword);
    let sql = if expression.is_some() {
        "SELECT prompts.id, prompts.title FROM prompts
         JOIN prompts_fts ON prompts_fts.rowid = prompts.rowid
         WHERE prompts_fts MATCH ?1 AND prompts.deleted_at IS NULL
         ORDER BY prompts.updated_at DESC, prompts.id ASC LIMIT 5"
    } else {
        "SELECT id, title FROM prompts WHERE deleted_at IS NULL ORDER BY updated_at DESC, id ASC LIMIT 5"
    };
    let mut statement = conn
        .prepare(sql)
        .map_err(|e| db_err("failed to prepare prompt suggestions", e))?;
    let rows = statement
        .query_map(rusqlite::params_from_iter(expression.iter()), |row| {
            Ok(Suggestion {
                id: row.get(0)?,
                title: row.get(1)?,
            })
        })
        .map_err(|e| db_err("failed to query prompt suggestions", e))?;
    rows.collect::<Result<_, _>>()
        .map_err(|e| db_err("failed to read prompt suggestions", e))
}

/// Maps the SQL column a [`SortField`] sorts by. The value is a fixed string from
/// a closed whitelist, so it is safe to assemble into the `ORDER BY` clause.
fn sort_column(field: SortField) -> &'static str {
    match field {
        SortField::Title => "prompts.title",
        SortField::CreatedAt => "prompts.created_at",
        SortField::UpdatedAt => "prompts.updated_at",
        SortField::UsageCount => "prompts.usage_count",
    }
}

/// Maps a [`SortOrder`] to its SQL direction keyword (fixed whitelist).
fn sort_direction(order: SortOrder) -> &'static str {
    match order {
        SortOrder::Asc => "ASC",
        SortOrder::Desc => "DESC",
    }
}

/// Searches prompts with full-text keyword, conjunctive filters, sorting, and
/// pagination (Requirements 5.3–5.10).
///
/// - **Keyword (5.3, 5.7):** a non-empty keyword is turned into a quoted FTS5
///   `MATCH` expression by [`build_fts_match`] and bound as a parameter against
///   the `prompts_fts` index; matching is case-insensitive (the FTS5 tokenizer
///   lowercases). An empty/whitespace keyword applies no FTS constraint. If FTS5
///   cannot parse the expression, a structured `PARSE` error is returned rather
///   than panicking.
/// - **Filters (5.4):** `tags`, `folderId`, and `isFavorite` combine with any
///   keyword using conjunctive `AND` logic. Each required tag must be present in
///   the prompt's JSON tags array (exact membership via `json_each`, so a tag is
///   not matched as a substring of another).
/// - **Sorting (5.5, 5.8):** orders by the requested field/direction; a missing
///   sort field or order falls back to `updatedAt` descending.
/// - **Pagination (5.6, 5.9):** the limit is clamped to `1..=100` (default 50)
///   and the offset defaults to 0.
///
/// All values are bound as SQL parameters; only the `ORDER BY` column/direction
/// (from a closed whitelist) are assembled into the statement text.
pub fn search(conn: &Connection, query: SearchQuery) -> Result<PromptPage, AppError> {
    library_snapshot(conn, |snapshot| {
        search_scoped(snapshot, query, SearchScope::Desktop)
    })
}

pub(crate) enum SearchScope {
    Desktop,
    NonPrivate,
}

#[derive(Clone, Copy)]
enum ClassificationColumn {
    Agents,
    Models,
}

impl ClassificationColumn {
    const fn as_sql(self) -> &'static str {
        match self {
            Self::Agents => "agents",
            Self::Models => "models",
        }
    }
}

/// Collects all distinct raw stored values in `prompts.<column>` (for active
/// prompts) whose case-insensitive key matches `requested`. Runs inside the
/// active read snapshot so Unicode case-insensitive OR filtering matches
/// [`crate::services::classification`] identically without custom SQLite
/// functions.
fn matching_classification_values(
    conn: &Transaction<'_>,
    column: ClassificationColumn,
    requested: &[String],
) -> Result<Vec<String>, AppError> {
    let column = column.as_sql();
    let target_keys: std::collections::HashSet<String> = requested
        .iter()
        .map(|value| crate::services::classification::classification_key(value))
        .collect();
    let sql = format!(
        "SELECT DISTINCT j.value FROM prompts, json_each(prompts.{column}) AS j \
         WHERE prompts.deleted_at IS NULL AND prompts.{column} != '[]'"
    );
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| db_err("failed to prepare classification filter lookup", e))?;
    let rows = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|e| db_err("failed to query classification filter lookup", e))?;
    let mut matched = Vec::new();
    for row in rows {
        let value = row.map_err(|e| db_err("failed to read classification value", e))?;
        if target_keys.contains(&crate::services::classification::classification_key(&value)) {
            matched.push(value);
        }
    }
    Ok(matched)
}

pub(crate) fn search_scoped(
    conn: &Transaction<'_>,
    query: SearchQuery,
    scope: SearchScope,
) -> Result<PromptPage, AppError> {
    let unassigned_agents = query.unassigned_agents == Some(true);
    let unassigned_models = query.unassigned_models == Some(true);
    let agents = query
        .agents
        .as_deref()
        .map(crate::services::classification::normalize_agents)
        .unwrap_or_default();
    let models = query
        .models
        .as_deref()
        .map(crate::services::classification::normalize_models)
        .unwrap_or_default();
    if unassigned_agents && !agents.is_empty() {
        return Err(AppError::validation(
            "unassignedAgents cannot be combined with specific agents",
        ));
    }
    if unassigned_models && !models.is_empty() {
        return Err(AppError::validation(
            "unassignedModels cannot be combined with specific models",
        ));
    }

    let match_expr = query.keyword.as_deref().and_then(build_fts_match);
    let has_keyword = match_expr.is_some();

    let limit = query.limit.map(|l| l.clamp(1, 100)).unwrap_or(50);
    let offset = query.offset.unwrap_or(0);

    let mut from_sql = String::from(" FROM prompts");
    if has_keyword {
        from_sql.push_str(" JOIN prompts_fts ON prompts_fts.rowid = prompts.rowid");
    }

    let mut clauses: Vec<String> = vec!["prompts.deleted_at IS NULL".to_string()];
    let mut params: Vec<rusqlite::types::Value> = Vec::new();

    if matches!(scope, SearchScope::NonPrivate) {
        clauses.push("prompts.is_private = 0".to_string());
    }
    if let Some(expr) = match_expr {
        clauses.push("prompts_fts MATCH ?".to_string());
        params.push(rusqlite::types::Value::Text(expr));
    }
    if let Some(tags) = &query.tags {
        for tag in tags {
            // Exact membership: a tag matches only when it equals an element of
            // the JSON tags array, never as a substring of another tag.
            clauses.push("EXISTS (SELECT 1 FROM json_each(prompts.tags) WHERE value = ?)".into());
            params.push(rusqlite::types::Value::Text(tag.clone()));
        }
    }
    if unassigned_agents {
        clauses.push(
            "(prompts.agents = '[]' OR NOT EXISTS (SELECT 1 FROM json_each(prompts.agents) WHERE TRIM(CAST(value AS TEXT), char(9, 10, 11, 12, 13, 32)) != ''))"
                .to_string(),
        );
    } else if !agents.is_empty() {
        let matched = matching_classification_values(conn, ClassificationColumn::Agents, &agents)?;
        if matched.is_empty() {
            return Ok(PromptPage {
                items: Vec::new(),
                total: 0,
                limit,
                offset,
                has_more: false,
            });
        }
        let placeholders = vec!["?"; matched.len()].join(", ");
        clauses.push(format!(
            "EXISTS (SELECT 1 FROM json_each(prompts.agents) WHERE value IN ({placeholders}))"
        ));
        for value in matched {
            params.push(rusqlite::types::Value::Text(value));
        }
    }
    if unassigned_models {
        clauses.push(
            "(prompts.models = '[]' OR NOT EXISTS (SELECT 1 FROM json_each(prompts.models) WHERE TRIM(CAST(value AS TEXT), char(9, 10, 11, 12, 13, 32)) != ''))"
                .to_string(),
        );
    } else if !models.is_empty() {
        let matched = matching_classification_values(conn, ClassificationColumn::Models, &models)?;
        if matched.is_empty() {
            return Ok(PromptPage {
                items: Vec::new(),
                total: 0,
                limit,
                offset,
                has_more: false,
            });
        }
        let placeholders = vec!["?"; matched.len()].join(", ");
        clauses.push(format!(
            "EXISTS (SELECT 1 FROM json_each(prompts.models) WHERE value IN ({placeholders}))"
        ));
        for value in matched {
            params.push(rusqlite::types::Value::Text(value));
        }
    }
    if let Some(folder_id) = &query.folder_id {
        clauses.push("prompts.folder_id = ?".to_string());
        params.push(rusqlite::types::Value::Text(folder_id.clone()));
    }
    if let Some(is_favorite) = query.is_favorite {
        clauses.push("prompts.is_favorite = ?".to_string());
        params.push(rusqlite::types::Value::Integer(i64::from(is_favorite)));
    }
    if !clauses.is_empty() {
        from_sql.push_str(" WHERE ");
        from_sql.push_str(&clauses.join(" AND "));
    }

    let count_sql = format!("SELECT COUNT(*){from_sql}");
    let total: i64 = conn
        .query_row(
            &count_sql,
            rusqlite::params_from_iter(params.iter()),
            |row| row.get(0),
        )
        .map_err(|e| {
            if has_keyword {
                AppError::parse(format!("search keyword could not be parsed: {e}"))
            } else {
                db_err("failed to count search results", e)
            }
        })?;

    let field = query.sort_by.unwrap_or_default();
    let order = query.sort_order.unwrap_or_default();
    let mut sql = format!(
        "SELECT prompts.id, prompts.title, prompts.description, prompts.prompt_type, \
         prompts.type_definition_id, prompts.tags, prompts.agents, prompts.models, \
         prompts.folder_id, prompts.is_favorite, \
         prompts.is_pinned, prompts.is_private, prompts.current_version, prompts.usage_count, \
         prompts.created_at, prompts.updated_at{from_sql}"
    );
    // `prompts.id` is a stable secondary key so equal sort values order
    // deterministically.
    sql.push_str(&format!(
        " ORDER BY {} {}, prompts.id ASC LIMIT ? OFFSET ?",
        sort_column(field),
        sort_direction(order)
    ));
    params.push(rusqlite::types::Value::Integer(i64::from(limit)));
    params.push(rusqlite::types::Value::Integer(i64::from(offset)));

    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| db_err("failed to prepare prompt search", e))?;
    let mut rows = stmt
        .query(rusqlite::params_from_iter(params.iter()))
        .map_err(|e| db_err("failed to execute prompt search", e))?;

    let mut out = Vec::new();
    loop {
        // The FTS5 expression is parsed lazily on the first step, so a malformed
        // keyword surfaces here as a step error — classified as a structured parse
        // error rather than allowed to panic (Req 5.7).
        match rows.next() {
            Ok(Some(row)) => out.push(
                prompt_list_item_from_row(row)
                    .map_err(|e| db_err("failed to map prompt list row", e))?,
            ),
            Ok(None) => break,
            Err(e) if has_keyword => {
                return Err(AppError::parse(format!(
                    "search keyword could not be parsed: {e}"
                )))
            }
            Err(e) => return Err(db_err("failed to read search results", e)),
        }
    }
    let total =
        u64::try_from(total).map_err(|_| AppError::internal("search result count was negative"))?;
    let has_more = u64::from(offset) + (out.len() as u64) < total;
    Ok(PromptPage {
        items: out,
        total,
        limit,
        offset,
        has_more,
    })
}

// --- copy + tag operations (task 4.2; Req 6.8–6.11) ------------------------

/// Usage count after [`increment_usage`].
///
/// `updated_at` is intentionally omitted: a copy must not reshuffle
/// "recently updated" order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptUsage {
    /// Prompt id whose usage was incremented.
    pub id: String,
    /// Stored `usage_count` after the increment.
    pub usage_count: i64,
}

/// Substituted prompt text returned by [`copy`] (Req 6.11).
///
/// Mirrors the Reference_App's resolved-content shape: the system prompt is
/// optional, the user prompt is always present, and placeholders have been
/// substituted in each. The desktop combines them for the clipboard.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptCopy {
    /// System prompt with placeholders substituted, when the prompt has one.
    pub system_prompt: Option<String>,
    /// User prompt with placeholders substituted.
    pub user_prompt: String,
    /// Chat messages after expansion then substitution.
    #[serde(default)]
    pub messages: Vec<crate::models::PromptMessage>,
    /// Tokens that could not be expanded.
    #[serde(default)]
    pub unexpanded: Vec<crate::services::reference::UnexpandedReference>,
}

/// Substitutes `{{name}}` placeholders in `text` using `values` (Req 6.11).
///
/// A placeholder is a `{{ ... }}` span; the part before an optional `:default`
/// segment, trimmed of surrounding whitespace, is treated as the variable name
/// (so `{{name}}`, `{{ name }}`, and `{{name:default}}` all resolve to `name`,
/// matching the Reference_App's substitution regex). When the name has a value
/// in `values`, the whole placeholder is replaced by that value; otherwise the
/// placeholder is copied through unchanged. An unterminated `{{` is also left
/// intact.
pub(crate) fn substitute_placeholders(
    text: &str,
    values: &std::collections::HashMap<String, String>,
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find("{{") {
        out.push_str(&rest[..open]);
        let after_open = &rest[open + 2..];
        match after_open.find("}}") {
            Some(close) => {
                let inner = &after_open[..close];
                let name = inner.split(':').next().unwrap_or("").trim();
                match values.get(name) {
                    Some(value) => out.push_str(value),
                    // No supplied value: leave the placeholder exactly as written.
                    None => {
                        out.push_str("{{");
                        out.push_str(inner);
                        out.push_str("}}");
                    }
                }
                rest = &after_open[close + 2..];
            }
            // Unterminated `{{`: copy it literally and stop scanning for more.
            None => {
                out.push_str("{{");
                out.push_str(after_open);
                rest = "";
                break;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Returns the substituted system/user prompt text for a prompt (Req 6.11).
///
/// Fetches the prompt (returning `NOT_FOUND` when absent — Req 6.12) and applies
/// [`substitute_placeholders`] to both its system and user prompt, leaving any
/// placeholder without a supplied value unchanged. This is a read-only operation
/// and never mutates stored data.
pub fn copy(
    conn: &Connection,
    id: &str,
    values: &std::collections::HashMap<String, String>,
) -> Result<PromptCopy, AppError> {
    let encryption = Mutex::new(EncryptionState::default());
    copy_secure(conn, &encryption, id, values)
}

pub fn copy_secure(
    conn: &Connection,
    encryption: &Mutex<EncryptionState>,
    id: &str,
    values: &std::collections::HashMap<String, String>,
) -> Result<PromptCopy, AppError> {
    let prompt = get_secure(conn, encryption, id)?;
    if prompt.is_locked {
        return Err(AppError::unauthorized(
            "unlock the prompt library to copy private content",
        ));
    }
    // Expand @@references first, then substitute {{placeholders}} once over the
    // assembled text, including chat messages. Expanded bodies use this prompt's
    // values, not the referenced prompt's declared defaults.
    let (expanded, unexpanded) =
        crate::services::reference::expand_copy(conn, encryption, &prompt)?;
    Ok(PromptCopy {
        system_prompt: expanded
            .system_prompt
            .as_deref()
            .map(|text| substitute_placeholders(text, values)),
        user_prompt: substitute_placeholders(&expanded.user_prompt, values),
        messages: expanded
            .messages
            .into_iter()
            .map(|message| crate::models::PromptMessage {
                role: message.role,
                content: substitute_placeholders(&message.content, values),
            })
            .collect(),
        unexpanded,
    })
}

/// Increments `usage_count` by one for `id` without touching `updated_at`.
///
/// Missing rows return `NOT_FOUND`. This is separate from [`copy`]: clipboard
/// writes happen in the desktop, and a failed write must not count as a use.
///
/// The increment and one `prompt_usage_events` row (schema v8) commit in a
/// single transaction, so the event history always agrees with the counter.
/// The event's `used_at` shares the epoch-millisecond basis of
/// `prompts.created_at`.
pub fn increment_usage(conn: &Connection, id: &str) -> Result<PromptUsage, AppError> {
    let tx = conn
        .unchecked_transaction()
        .map_err(|e| db_err("failed to begin increment-usage transaction", e))?;
    let usage_count: i64 = tx
        .query_row(
            "UPDATE prompts SET usage_count = usage_count + 1 WHERE id = ?1 AND deleted_at IS NULL RETURNING usage_count",
            [id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| db_err("failed to increment prompt usage", e))?
        .ok_or_else(|| AppError::not_found(format!("prompt `{id}` not found")))?;
    tx.execute(
        "INSERT INTO prompt_usage_events (id, prompt_id, used_at) VALUES (?1, ?2, ?3)",
        params![uuid::Uuid::new_v4().to_string(), id, now_millis()],
    )
    .map_err(|e| db_err("failed to record prompt usage event", e))?;
    tx.commit()
        .map_err(|e| db_err("failed to commit increment-usage transaction", e))?;
    Ok(PromptUsage {
        id: id.to_string(),
        usage_count,
    })
}

/// Reads every prompt's `(id, tags)` pair, parsing the stored JSON tag arrays.
///
/// Tag columns are written as JSON arrays by [`json_array`]; a value that fails
/// to parse is treated as an empty tag list so a single malformed row cannot
/// break tag aggregation. Shared with the Dashboard_Service's tag distribution.
pub(crate) fn tag_rows(conn: &Connection) -> Result<Vec<(String, Vec<String>)>, AppError> {
    let mut stmt = conn
        .prepare("SELECT id, tags FROM prompts WHERE deleted_at IS NULL")
        .map_err(|e| db_err("failed to prepare tag query", e))?;
    let rows = stmt
        .query_map([], |row| {
            let id: String = row.get(0)?;
            let tags_json: String = row.get(1)?;
            Ok((id, tags_json))
        })
        .map_err(|e| db_err("failed to query tags", e))?;

    let mut out = Vec::new();
    for row in rows {
        let (id, tags_json) = row.map_err(|e| db_err("failed to read tag row", e))?;
        let tags: Vec<String> = serde_json::from_str(&tags_json).unwrap_or_default();
        out.push((id, tags));
    }
    Ok(out)
}

/// Returns the distinct set of tags across all prompts, sorted (Req 6.8).
///
/// Flattens every prompt's tag array, deduplicates, and returns the result in
/// sorted order for a stable listing; returns an empty vector when no tags exist.
pub fn tag_list(conn: &Connection) -> Result<Vec<String>, AppError> {
    use std::collections::HashSet;

    let mut distinct: HashSet<String> = HashSet::new();
    for (_, tags) in tag_rows(conn)? {
        distinct.extend(tags);
    }
    let mut result: Vec<String> = distinct.into_iter().collect();
    result.sort();
    Ok(result)
}

/// Replaces tag `old` with `new` on every prompt that carries `old`, without
/// creating a duplicate on prompts that already carry `new` (Req 6.9).
///
/// Only prompts that actually carry `old` are rewritten, so the operation is
/// idempotent (a second call finds no `old` tag and changes nothing) and bumps
/// `updatedAt` only on prompts it modifies. When `old == new` the call is a
/// no-op. All writes run in a single transaction so a mid-run failure rolls back
/// fully (Req 4.8).
pub fn tag_rename(conn: &Connection, old: &str, new: &str) -> Result<(), AppError> {
    apply_tag(conn, old, Some(new), true)
}

/// Removes tag `tag` from every prompt that carries it (Req 6.10).
///
/// Only prompts that carry the tag are rewritten. All writes run in a single
/// transaction so a mid-run failure rolls back fully (Req 4.8).
pub fn tag_delete(conn: &Connection, tag: &str) -> Result<(), AppError> {
    apply_tag(conn, tag, None, true)
}

pub(crate) fn apply_tag(
    conn: &Connection,
    old: &str,
    new: Option<&str>,
    unlocked: bool,
) -> Result<(), AppError> {
    if new == Some(old) {
        return Ok(());
    }
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)
        .map_err(|e| db_err("failed to begin tag change", e))?;
    // Read and merge only after acquiring the writer lock: a helper may
    // have appended other tags while this operation waited for admission.
    let rows = {
        let mut statement = tx
            .prepare(
                "SELECT id, tags, is_private FROM prompts
                 WHERE deleted_at IS NULL
                   AND EXISTS (SELECT 1 FROM json_each(prompts.tags) WHERE value = ?1)",
            )
            .map_err(|e| db_err("failed to prepare tag change", e))?;
        let rows = statement
            .query_map([old], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, bool>(2)?,
                ))
            })
            .map_err(|e| db_err("failed to query tag change", e))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|e| db_err("failed to read tag change", e))?
    };
    let now = now_millis();
    for (id, raw, private) in rows {
        if private && !unlocked {
            return Err(AppError::unauthorized("Unlock the library before editing."));
        }
        let tags: Vec<String> =
            serde_json::from_str(&raw).map_err(|_| AppError::parse("invalid prompt tags"))?;
        // Rename deduplicates in first-seen order; removal retains all
        // unrelated entries, including any duplicates in older data.
        let mut seen = std::collections::HashSet::new();
        let updated: Vec<_> = tags
            .iter()
            .filter_map(|tag| if tag == old { new } else { Some(tag.as_str()) })
            .filter(|&tag| new.is_none() || seen.insert(tag))
            .collect();
        tx.execute(
            "UPDATE prompts SET tags = ?1, updated_at = ?2 WHERE id = ?3",
            params![json_array(&updated), now, id],
        )
        .map_err(|e| db_err("failed to change tag on prompt", e))?;
        let prompt = get(&tx, &id)?;
        let note = match new {
            Some(new) => format!("Renamed tag {old} to {new}"),
            None => format!("Deleted tag {old}"),
        };
        crate::services::version::append_snapshot(
            &tx,
            &prompt,
            Some(note),
            PromptRevisionSource::Save,
            None,
        )?;
    }
    tx.commit()
        .map_err(|e| db_err("failed to commit tag change", e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorCode;
    use crate::storage::{create_memory_pool, init_schema, DbPool};
    use rusqlite::params;

    /// Builds an in-memory pool with the schema initialized.
    fn schema_pool() -> DbPool {
        let pool = create_memory_pool().expect("memory pool");
        init_schema(&pool.get().expect("conn")).expect("schema");
        pool
    }

    fn sample_create() -> PromptCreate {
        PromptCreate {
            title: "My Prompt".into(),
            user_prompt: "Hello {{name}}".into(),
            description: Some("a description".into()),
            prompt_type: None,
            type_definition_id: None,
            system_prompt: Some("be helpful".into()),
            messages: None,
            variables: Some(vec![Variable {
                name: "name".into(),
                r#type: "text".into(),
                label: Some("Name".into()),
                default_value: None,
                options: None,
                required: true,
            }]),
            tags: Some(vec!["a".into(), "b".into()]),
            agents: None,
            models: None,
            folder_id: None,
            images: Some(vec!["img1.png".into()]),
            videos: Some(vec![]),
            is_favorite: Some(true),
            is_pinned: Some(false),
            is_private: Some(false),
            usage_count: Some(3),
            source: Some("https://example.com".into()),
            notes: Some("note".into()),
        }
    }

    #[test]
    fn create_then_get_round_trips_all_fields() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();

        let created = create(&conn, sample_create()).unwrap();

        // Generated id is a non-empty UUID; timestamps equal at creation (Req 6.1).
        assert!(!created.id.is_empty());
        assert_eq!(created.created_at, created.updated_at);
        assert!(created.created_at.ends_with('Z'));

        // Persisted fields (Req 6.7) survive the round-trip.
        assert_eq!(created.title, "My Prompt");
        assert_eq!(created.user_prompt, "Hello {{name}}");
        assert_eq!(created.description.as_deref(), Some("a description"));
        assert_eq!(created.prompt_type, PromptType::Text); // default (Req 6.6)
        assert_eq!(created.system_prompt.as_deref(), Some("be helpful"));
        assert_eq!(created.variables.len(), 1);
        assert_eq!(created.tags, vec!["a".to_string(), "b".to_string()]);
        assert_eq!(created.images, vec!["img1.png".to_string()]);
        assert!(created.videos.is_empty());
        assert!(created.is_favorite);
        assert!(!created.is_pinned);
        assert_eq!(created.usage_count, 3);
        assert_eq!(created.source.as_deref(), Some("https://example.com"));
        assert_eq!(created.notes.as_deref(), Some("note"));
        assert_eq!(created.current_version, 1);

        // get by id returns an equal record (Req 6.2).
        let fetched = get(&conn, &created.id).unwrap();
        assert_eq!(fetched, created);
    }

    #[test]
    fn create_defaults_prompt_type_to_text() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let created = create(&conn, sample_create()).unwrap();
        assert_eq!(created.prompt_type, PromptType::Text);
    }

    #[test]
    fn create_accepts_valid_explicit_prompt_type() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let input = PromptCreate {
            prompt_type: Some("image".into()),
            ..sample_create()
        };
        let created = create(&conn, input).unwrap();
        assert_eq!(created.prompt_type, PromptType::Image);
    }

    #[test]
    fn create_rejects_empty_title() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let input = PromptCreate {
            title: "   ".into(),
            ..sample_create()
        };
        let err = create(&conn, input).unwrap_err();
        assert_eq!(err.code, ErrorCode::Validation);
        // No record was created (Req 6.13).
        assert!(list(&conn).unwrap().is_empty());
    }

    #[test]
    fn create_rejects_empty_user_prompt() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let input = PromptCreate {
            user_prompt: "".into(),
            ..sample_create()
        };
        let err = create(&conn, input).unwrap_err();
        assert_eq!(err.code, ErrorCode::Validation);
        assert!(list(&conn).unwrap().is_empty());
    }

    #[test]
    fn create_rejects_invalid_message_role_and_empty_content() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let bad_role = create(
            &conn,
            PromptCreate {
                title: "Chat".into(),
                user_prompt: String::new(),
                messages: Some(vec![PromptMessage {
                    role: "tool".into(),
                    content: "Hello".into(),
                }]),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert_eq!(bad_role.code, ErrorCode::Validation);
        assert!(list(&conn).unwrap().is_empty());

        let empty_content = create(
            &conn,
            PromptCreate {
                title: "Chat".into(),
                user_prompt: String::new(),
                messages: Some(vec![PromptMessage {
                    role: "user".into(),
                    content: "  ".into(),
                }]),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert_eq!(empty_content.code, ErrorCode::Validation);
        assert!(list(&conn).unwrap().is_empty());
    }

    #[test]
    fn create_accepts_chat_only_messages_with_empty_user_prompt() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let messages = vec![
            PromptMessage {
                role: "system".into(),
                content: "Be brief".into(),
            },
            PromptMessage {
                role: "user".into(),
                content: "Hello".into(),
            },
            PromptMessage {
                role: "assistant".into(),
                content: "Hi".into(),
            },
        ];
        let created = create(
            &conn,
            PromptCreate {
                title: "Chat only".into(),
                user_prompt: String::new(),
                messages: Some(messages.clone()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(created.user_prompt, "");
        assert_eq!(created.messages, messages);
        assert_eq!(list(&conn).unwrap().len(), 1);
    }

    #[test]
    fn update_rejects_clearing_user_prompt_and_messages() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let created = create(
            &conn,
            PromptCreate {
                title: "Keep body".into(),
                user_prompt: "original".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let before = get(&conn, &created.id).unwrap();

        let err = update(
            &conn,
            &created.id,
            PromptUpdate {
                user_prompt: Some(String::new()),
                messages: Some(vec![]),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::Validation);
        assert_eq!(get(&conn, &created.id).unwrap(), before);
    }

    #[test]
    fn create_rejects_invalid_prompt_type() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let input = PromptCreate {
            prompt_type: Some("audio".into()),
            ..sample_create()
        };
        let err = create(&conn, input).unwrap_err();
        assert_eq!(err.code, ErrorCode::Validation);
        // No record was created (Req 6.14).
        assert!(list(&conn).unwrap().is_empty());
    }

    #[test]
    fn list_returns_empty_when_no_prompts() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        assert!(list(&conn).unwrap().is_empty());
    }

    #[test]
    fn list_returns_all_prompts() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let a = create(&conn, sample_create()).unwrap();
        let b = create(
            &conn,
            PromptCreate {
                title: "Second".into(),
                user_prompt: "body".into(),
                ..Default::default()
            },
        )
        .unwrap();

        let all = list(&conn).unwrap();
        assert_eq!(all.len(), 2);
        let ids: Vec<&str> = all.iter().map(|p| p.id.as_str()).collect();
        assert!(ids.contains(&a.id.as_str()));
        assert!(ids.contains(&b.id.as_str()));
    }

    #[test]
    fn get_missing_id_returns_not_found() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let err = get(&conn, "does-not-exist").unwrap_err();
        assert_eq!(err.code, ErrorCode::NotFound);
    }

    #[test]
    fn update_partial_patch_preserves_other_fields_and_bumps_updated_at() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let created = create(&conn, sample_create()).unwrap();

        // Force a strictly later timestamp than `created`.
        conn.execute(
            "UPDATE prompts SET created_at = created_at - 1000, updated_at = updated_at - 1000 \
             WHERE id = ?1",
            params![created.id],
        )
        .unwrap();
        let baseline = get(&conn, &created.id).unwrap();

        let patch = PromptUpdate {
            title: Some("Renamed".into()),
            ..Default::default()
        };
        let updated = update(&conn, &created.id, patch).unwrap();

        // Supplied field changed.
        assert_eq!(updated.title, "Renamed");
        // Unsupplied fields preserved (Property 7 / Req 6.4).
        assert_eq!(updated.user_prompt, baseline.user_prompt);
        assert_eq!(updated.description, baseline.description);
        assert_eq!(updated.system_prompt, baseline.system_prompt);
        assert_eq!(updated.variables, baseline.variables);
        assert_eq!(updated.tags, baseline.tags);
        assert_eq!(updated.images, baseline.images);
        assert_eq!(updated.is_favorite, baseline.is_favorite);
        assert_eq!(updated.usage_count, baseline.usage_count);
        assert_eq!(updated.source, baseline.source);
        assert_eq!(updated.notes, baseline.notes);
        // createdAt unchanged, updatedAt refreshed forward.
        assert_eq!(updated.created_at, baseline.created_at);
        assert!(
            updated.updated_at > baseline.updated_at,
            "updatedAt should advance: {} !> {}",
            updated.updated_at,
            baseline.updated_at
        );
    }

    #[test]
    fn update_can_change_prompt_type_and_rejects_invalid() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let created = create(&conn, sample_create()).unwrap();

        let updated = update(
            &conn,
            &created.id,
            PromptUpdate {
                prompt_type: Some("video".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(updated.prompt_type, PromptType::Video);

        // Invalid promptType rejected with VALIDATION; stored value unchanged.
        let err = update(
            &conn,
            &created.id,
            PromptUpdate {
                prompt_type: Some("nope".into()),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::Validation);
        assert_eq!(
            get(&conn, &created.id).unwrap().prompt_type,
            PromptType::Video
        );
    }

    #[test]
    fn update_missing_id_returns_not_found() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let err = update(&conn, "missing", PromptUpdate::default()).unwrap_err();
        assert_eq!(err.code, ErrorCode::NotFound);
    }

    #[test]
    fn delete_removes_prompt_and_returns_ok() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let created = create(&conn, sample_create()).unwrap();

        assert_eq!(
            delete_permanent(&conn, &created.id, false)
                .unwrap_err()
                .code,
            ErrorCode::Conflict
        );
        move_to_trash(&conn, &created.id, false).unwrap();
        assert_eq!(
            get(&conn, &created.id).unwrap_err().code,
            ErrorCode::NotFound
        );
        assert!(list(&conn).unwrap().is_empty());
        assert_eq!(counts(&conn).unwrap().trash, 1);
        delete_permanent(&conn, &created.id, false).unwrap();
        assert_eq!(counts(&conn).unwrap().trash, 0);
    }

    #[test]
    fn delete_missing_id_returns_not_found() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let err = move_to_trash(&conn, "missing", false).unwrap_err();
        assert_eq!(err.code, ErrorCode::NotFound);
        let err = delete_permanent(&conn, "missing", false).unwrap_err();
        assert_eq!(err.code, ErrorCode::NotFound);
    }

    #[test]
    fn delete_cascades_version_history() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let created = create(&conn, sample_create()).unwrap();

        // Creation records the first immutable revision automatically.
        let before: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM prompt_versions WHERE prompt_id = ?1",
                params![created.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(before, 1);

        move_to_trash(&conn, &created.id, false).unwrap();
        let trashed_versions: i64 = conn
            .query_row("SELECT COUNT(*) FROM prompt_versions", [], |row| row.get(0))
            .unwrap();
        assert_eq!(
            trashed_versions, 1,
            "moving a prompt to Trash should preserve its versions"
        );

        delete_permanent(&conn, &created.id, false).unwrap();

        let after: i64 = conn
            .query_row("SELECT COUNT(*) FROM prompt_versions", [], |row| row.get(0))
            .unwrap();
        assert_eq!(
            after, 0,
            "permanently deleting a trashed prompt should cascade to its versions"
        );
    }

    #[test]
    fn duplicate_and_batch_operations_are_atomic_and_revisioned() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let first = create(&conn, sample_create()).unwrap();
        let second = create(
            &conn,
            PromptCreate {
                title: "Second".into(),
                user_prompt: "body".into(),
                ..Default::default()
            },
        )
        .unwrap();
        conn.execute(
            "INSERT INTO folders (id,name,created_at) VALUES ('folder','Folder',0)",
            [],
        )
        .unwrap();

        let copy = duplicate(&conn, &first.id).unwrap();
        assert_ne!(copy.id, first.id);
        assert_eq!(copy.title, format!("{} copy", first.title));
        assert_eq!(
            crate::services::version::list(&conn, &copy.id)
                .unwrap()
                .len(),
            1
        );

        let mut selected = BTreeMap::from([
            (first.id.clone(), first.current_version),
            (second.id.clone(), second.current_version),
        ]);
        apply_batch(&conn, &selected, BatchChange::Move(Some("folder")), false).unwrap();
        let tags = ["shared".into()];
        let change = BatchChange::AddTags(&tags);
        let stale = apply_batch(&conn, &selected, change, false).unwrap_err();
        assert_eq!(stale.code, ErrorCode::Conflict);
        for version in selected.values_mut() {
            *version += 1;
        }
        apply_batch(&conn, &selected, change, false).unwrap();
        for (id, version) in &mut selected {
            let prompt = get(&conn, id).unwrap();
            assert_eq!(prompt.folder_id.as_deref(), Some("folder"));
            assert!(prompt.tags.contains(&"shared".into()));
            assert_eq!(crate::services::version::list(&conn, id).unwrap().len(), 3);
            *version = prompt.current_version;
        }

        let before = get(&conn, &first.id).unwrap();
        // The missing target sorts after both UUIDs, forcing rollback of the moves.
        selected.insert("missing".into(), 1);
        let err = apply_batch(&conn, &selected, BatchChange::Move(None), false).unwrap_err();
        assert_eq!(err.code, ErrorCode::NotFound);
        assert_eq!(get(&conn, &first.id).unwrap(), before);

        selected.remove("missing");
        apply_batch(&conn, &selected, BatchChange::Trash, false).unwrap();
        assert_eq!(get(&conn, &first.id).unwrap_err().code, ErrorCode::NotFound);
        assert_eq!(
            get(&conn, &second.id).unwrap_err().code,
            ErrorCode::NotFound
        );
        assert_eq!(counts(&conn).unwrap().trash, 2);
    }

    // --- copy + tag operation tests (task 4.2; Req 6.8–6.11) ---------------

    use std::collections::HashMap;

    /// Creates a prompt with the given title, user prompt, and tags.
    fn create_tagged(conn: &Connection, title: &str, user_prompt: &str, tags: &[&str]) -> Prompt {
        create(
            conn,
            PromptCreate {
                title: title.into(),
                user_prompt: user_prompt.into(),
                tags: Some(tags.iter().map(|t| t.to_string()).collect()),
                ..Default::default()
            },
        )
        .unwrap()
    }

    fn values(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn copy_substitutes_matched_and_leaves_unmatched_intact() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let created = create(
            &conn,
            PromptCreate {
                title: "T".into(),
                user_prompt: "Hi {{name}}, from {{city}}".into(),
                system_prompt: Some("You are {{role}} for {{name}}".into()),
                ..Default::default()
            },
        )
        .unwrap();

        // Only `name` is supplied: it is substituted everywhere; `city` and
        // `role` placeholders are left untouched (Req 6.11).
        let result = copy(&conn, &created.id, &values(&[("name", "Ada")])).unwrap();
        assert_eq!(result.user_prompt, "Hi Ada, from {{city}}");
        assert_eq!(
            result.system_prompt.as_deref(),
            Some("You are {{role}} for Ada")
        );
    }

    #[test]
    fn copy_handles_whitespace_and_default_value_placeholder_forms() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let created = create(
            &conn,
            PromptCreate {
                title: "T".into(),
                user_prompt: "{{ name }} / {{name:Anonymous}} / {{name}}".into(),
                ..Default::default()
            },
        )
        .unwrap();

        // All three spellings resolve to the `name` variable and are replaced.
        let result = copy(&conn, &created.id, &values(&[("name", "Ada")])).unwrap();
        assert_eq!(result.user_prompt, "Ada / Ada / Ada");
    }

    #[test]
    fn copy_with_no_values_returns_text_unchanged() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let created = create(
            &conn,
            PromptCreate {
                title: "T".into(),
                user_prompt: "Hello {{name}}".into(),
                ..Default::default()
            },
        )
        .unwrap();

        let result = copy(&conn, &created.id, &HashMap::new()).unwrap();
        assert_eq!(result.user_prompt, "Hello {{name}}");
        assert_eq!(result.system_prompt, None);
    }

    #[test]
    fn copy_leaves_unterminated_placeholder_intact() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let created = create(
            &conn,
            PromptCreate {
                title: "T".into(),
                user_prompt: "Hello {{name".into(),
                ..Default::default()
            },
        )
        .unwrap();

        let result = copy(&conn, &created.id, &values(&[("name", "Ada")])).unwrap();
        assert_eq!(result.user_prompt, "Hello {{name");
    }

    #[test]
    fn copy_missing_id_returns_not_found() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let err = copy(&conn, "missing", &HashMap::new()).unwrap_err();
        assert_eq!(err.code, ErrorCode::NotFound);
    }

    #[test]
    fn increment_usage_counts_and_leaves_updated_at_unchanged() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let created = create(
            &conn,
            PromptCreate {
                title: "T".into(),
                user_prompt: "body".into(),
                usage_count: Some(0),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(created.usage_count, 0);
        let before = get(&conn, &created.id).unwrap();

        let first = increment_usage(&conn, &created.id).unwrap();
        assert_eq!(first.id, created.id);
        assert_eq!(first.usage_count, 1);
        let after_first = get(&conn, &created.id).unwrap();
        assert_eq!(after_first.usage_count, 1);
        assert_eq!(after_first.updated_at, before.updated_at);

        let second = increment_usage(&conn, &created.id).unwrap();
        assert_eq!(second.usage_count, 2);
        let after_second = get(&conn, &created.id).unwrap();
        assert_eq!(after_second.usage_count, 2);
        assert_eq!(after_second.updated_at, before.updated_at);
    }

    #[test]
    fn increment_usage_missing_id_returns_not_found() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let err = increment_usage(&conn, "missing").unwrap_err();
        assert_eq!(err.code, ErrorCode::NotFound);
        assert!(list(&conn).unwrap().is_empty());
    }

    #[test]
    fn increment_usage_writes_a_usage_event_row() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let created = create(
            &conn,
            PromptCreate {
                title: "T".into(),
                user_prompt: "body".into(),
                ..Default::default()
            },
        )
        .unwrap();

        let started = now_millis();
        let first = increment_usage(&conn, &created.id).unwrap();
        assert_eq!(first.usage_count, 1);
        let second = increment_usage(&conn, &created.id).unwrap();
        assert_eq!(second.usage_count, 2);

        let events: Vec<(String, i64)> = {
            let mut stmt = conn
                .prepare("SELECT prompt_id, used_at FROM prompt_usage_events")
                .unwrap();
            stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
                .unwrap()
                .map(Result::unwrap)
                .collect()
        };
        assert_eq!(events.len(), 2, "each increment records exactly one event");
        for (prompt_id, used_at) in &events {
            assert_eq!(prompt_id, &created.id);
            assert!(
                *used_at >= started && *used_at <= now_millis(),
                "event timestamp should share the epoch-millisecond basis"
            );
        }
        // The counter agrees with the recorded event history.
        assert_eq!(get(&conn, &created.id).unwrap().usage_count, 2);
    }

    #[test]
    fn increment_usage_missing_id_writes_no_event() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let err = increment_usage(&conn, "missing").unwrap_err();
        assert_eq!(err.code, ErrorCode::NotFound);
        let events: i64 = conn
            .query_row("SELECT COUNT(*) FROM prompt_usage_events", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(events, 0, "a rejected increment must not record an event");
    }

    #[test]
    fn copy_does_not_increment_usage() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let created = create(
            &conn,
            PromptCreate {
                title: "T".into(),
                user_prompt: "Hello {{name}}".into(),
                usage_count: Some(3),
                ..Default::default()
            },
        )
        .unwrap();
        let before = get(&conn, &created.id).unwrap();
        let _ = copy(&conn, &created.id, &HashMap::new()).unwrap();
        let after = get(&conn, &created.id).unwrap();
        assert_eq!(after.usage_count, 3);
        assert_eq!(after.updated_at, before.updated_at);
    }

    #[test]
    fn copy_without_references_is_byte_for_byte_with_substitution() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let created = create(
            &conn,
            PromptCreate {
                title: "T".into(),
                user_prompt: "Hello {{name}}".into(),
                system_prompt: Some("Be {{role}}".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let result = copy(&conn, &created.id, &values(&[("name", "Ada")])).unwrap();
        assert_eq!(result.user_prompt, "Hello Ada");
        assert_eq!(result.system_prompt.as_deref(), Some("Be {{role}}"));
        assert!(result.messages.is_empty());
        assert!(result.unexpanded.is_empty());
    }

    #[test]
    fn batch_delete_marks_incoming_references_missing() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let target = create_tagged(&conn, "A", "body-a", &[]);
        let source = create_tagged(&conn, "S", "see @@A", &[]);
        let selected = BTreeMap::from([(target.id.clone(), target.current_version)]);
        apply_batch(&conn, &selected, BatchChange::Trash, false).unwrap();
        let trashed = crate::services::reference::list(&conn, &source.id).unwrap();
        assert_eq!(trashed.outgoing[0].resolution, "missing");
        assert!(trashed.outgoing[0].target_prompt_id.is_none());
        let stored: (Option<String>, String) = conn
            .query_row(
                "SELECT target_prompt_id, resolution FROM prompt_references WHERE source_prompt_id = ?1",
                params![source.id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(stored, (Some(target.id), "resolved".to_string()));
        apply_batch(&conn, &selected, BatchChange::PermanentDelete, false).unwrap();
        let listed = crate::services::reference::list(&conn, &source.id).unwrap();
        assert_eq!(listed.outgoing[0].resolution, "missing");
        assert!(listed.outgoing[0].target_prompt_id.is_none());
        let stored_after: (Option<String>, String) = conn
            .query_row(
                "SELECT target_prompt_id, resolution FROM prompt_references WHERE source_prompt_id = ?1",
                params![source.id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(stored_after, (None, "missing".to_string()));
    }

    #[test]
    fn tag_list_returns_empty_when_no_tags() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        // A prompt with no tags still yields an empty distinct set.
        create_tagged(&conn, "T", "body", &[]);
        assert!(tag_list(&conn).unwrap().is_empty());
    }

    #[test]
    fn tag_list_returns_distinct_sorted_tags() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        create_tagged(&conn, "A", "body", &["zebra", "apple"]);
        create_tagged(&conn, "B", "body", &["apple", "mango"]);

        // Deduplicated across prompts and sorted (Req 6.8).
        assert_eq!(
            tag_list(&conn).unwrap(),
            vec![
                "apple".to_string(),
                "mango".to_string(),
                "zebra".to_string()
            ]
        );
    }

    /// Reads a prompt's current tag list directly from the DB.
    fn tags_of(conn: &Connection, id: &str) -> Vec<String> {
        let json: String = conn
            .query_row("SELECT tags FROM prompts WHERE id = ?1", [id], |r| r.get(0))
            .unwrap();
        serde_json::from_str(&json).unwrap()
    }

    #[test]
    fn tag_rename_replaces_across_prompts_without_duplicating() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        // p1 carries only `old`; p2 already carries `new` alongside `old`.
        let p1 = create_tagged(&conn, "P1", "body", &["old", "keep"]);
        let p2 = create_tagged(&conn, "P2", "body", &["new", "old", "other"]);
        let p3 = create_tagged(&conn, "P3", "body", &["unrelated"]);

        tag_rename(&conn, "old", "new").unwrap();

        // p1: old -> new, keep preserved.
        assert_eq!(
            tags_of(&conn, &p1.id),
            vec!["new".to_string(), "keep".to_string()]
        );
        // p2: old removed, new not duplicated (single `new`), order preserved.
        assert_eq!(
            tags_of(&conn, &p2.id),
            vec!["new".to_string(), "other".to_string()]
        );
        // p3: untouched.
        assert_eq!(tags_of(&conn, &p3.id), vec!["unrelated".to_string()]);
    }

    #[test]
    fn tag_rename_is_idempotent() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let p1 = create_tagged(&conn, "P1", "body", &["old", "keep"]);

        tag_rename(&conn, "old", "new").unwrap();
        let after_first = tags_of(&conn, &p1.id);
        // A second rename of the now-absent `old` changes nothing.
        tag_rename(&conn, "old", "new").unwrap();
        let after_second = tags_of(&conn, &p1.id);

        assert_eq!(after_first, vec!["new".to_string(), "keep".to_string()]);
        assert_eq!(after_first, after_second);
    }

    #[test]
    fn tag_rename_only_touches_prompts_carrying_old_tag() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let untouched = create_tagged(&conn, "U", "body", &["other"]);
        // Force a known updatedAt baseline.
        conn.execute(
            "UPDATE prompts SET updated_at = 111 WHERE id = ?1",
            params![untouched.id],
        )
        .unwrap();

        tag_rename(&conn, "old", "new").unwrap();

        let updated_at: i64 = conn
            .query_row(
                "SELECT updated_at FROM prompts WHERE id = ?1",
                [&untouched.id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(
            updated_at, 111,
            "prompt without `old` must not be rewritten"
        );
    }

    #[test]
    fn tag_delete_removes_tag_everywhere() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let p1 = create_tagged(&conn, "P1", "body", &["drop", "keep"]);
        let p2 = create_tagged(&conn, "P2", "body", &["a", "drop", "b"]);
        let p3 = create_tagged(&conn, "P3", "body", &["keep"]);

        tag_delete(&conn, "drop").unwrap();

        assert_eq!(tags_of(&conn, &p1.id), vec!["keep".to_string()]);
        assert_eq!(
            tags_of(&conn, &p2.id),
            vec!["a".to_string(), "b".to_string()]
        );
        assert_eq!(tags_of(&conn, &p3.id), vec!["keep".to_string()]);
        // The tag is gone from the distinct set.
        assert!(!tag_list(&conn).unwrap().contains(&"drop".to_string()));
    }

    // --- search tests (task 4.3; Req 5.3–5.10) -----------------------------

    /// Builds an in-memory pool with both the base schema and the FTS index, so
    /// `prompts_fts MATCH` works in search tests (the FTS table is created by
    /// `init_fts`, separately from `init_schema`).
    fn search_pool() -> DbPool {
        let pool = create_memory_pool().expect("memory pool");
        let conn = pool.get().expect("conn");
        init_schema(&conn).expect("schema");
        crate::storage::fts::init_fts(&conn).expect("fts");
        pool
    }

    /// Creates a fully-specified prompt for ordering/filter tests.
    fn create_full(
        conn: &Connection,
        title: &str,
        tags: &[&str],
        folder_id: Option<&str>,
        is_favorite: bool,
        usage_count: i64,
    ) -> Prompt {
        create(
            conn,
            PromptCreate {
                title: title.into(),
                user_prompt: "body".into(),
                tags: Some(tags.iter().map(|t| t.to_string()).collect()),
                folder_id: folder_id.map(|f| f.to_string()),
                is_favorite: Some(is_favorite),
                usage_count: Some(usage_count),
                ..Default::default()
            },
        )
        .unwrap()
    }

    /// Forces a prompt's timestamps to known values so ordering by created/updated
    /// is deterministic.
    fn set_timestamps(conn: &Connection, id: &str, created: i64, updated: i64) {
        conn.execute(
            "UPDATE prompts SET created_at = ?1, updated_at = ?2 WHERE id = ?3",
            params![created, updated, id],
        )
        .unwrap();
    }

    fn titles(page: &PromptPage) -> Vec<String> {
        page.items.iter().map(|p| p.title.clone()).collect()
    }

    #[test]
    fn search_keyword_matches_case_insensitively_and_empty_when_no_match() {
        let pool = search_pool();
        let conn = pool.get().unwrap();
        create_full(&conn, "Dragon Slayer", &[], None, false, 0);
        create_full(&conn, "Phoenix Rising", &[], None, false, 0);

        // Keyword matches indexed title content regardless of case (Req 5.3).
        let lower = search(
            &conn,
            SearchQuery {
                keyword: Some("dragon".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(titles(&lower), vec!["Dragon Slayer".to_string()]);

        let upper = search(
            &conn,
            SearchQuery {
                keyword: Some("DRAGON".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(titles(&upper), vec!["Dragon Slayer".to_string()]);

        // No prompt matches -> empty result set (Req 5.3).
        let none = search(
            &conn,
            SearchQuery {
                keyword: Some("wombat".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(none.is_empty());
    }

    #[test]
    fn search_empty_keyword_applies_no_fts_constraint() {
        let pool = search_pool();
        let conn = pool.get().unwrap();
        create_full(&conn, "A", &[], None, false, 0);
        create_full(&conn, "B", &[], None, false, 0);

        // A whitespace-only keyword imposes no FTS filter, so all prompts return.
        let results = search(
            &conn,
            SearchQuery {
                keyword: Some("   ".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(results.len(), 2);
    }

    #[test]
    fn search_applies_conjunctive_filters() {
        let pool = search_pool();
        let conn = pool.get().unwrap();
        // folder_id is a FK (foreign_keys=ON), so create the referenced folders.
        conn.execute(
            "INSERT INTO folders (id, name, created_at) VALUES ('f1','F1',0),('f2','F2',0)",
            [],
        )
        .unwrap();
        // Only this prompt satisfies tag=red AND folder=f1 AND favorite.
        let target = create_full(&conn, "Target", &["red", "blue"], Some("f1"), true, 0);
        // Missing one of each condition.
        create_full(&conn, "WrongFolder", &["red"], Some("f2"), true, 0);
        create_full(&conn, "NotFavorite", &["red"], Some("f1"), false, 0);
        create_full(&conn, "WrongTag", &["green"], Some("f1"), true, 0);

        let results = search(
            &conn,
            SearchQuery {
                tags: Some(vec!["red".into(), "blue".into()]),
                folder_id: Some("f1".into()),
                is_favorite: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(titles(&results), vec![target.title]);
    }

    #[test]
    fn search_tag_filter_matches_exact_membership_not_substring() {
        let pool = search_pool();
        let conn = pool.get().unwrap();
        create_full(&conn, "Exact", &["cat"], None, false, 0);
        create_full(&conn, "Superstring", &["category"], None, false, 0);

        // Filtering by `cat` must not match a prompt whose only tag is `category`.
        let results = search(
            &conn,
            SearchQuery {
                tags: Some(vec!["cat".into()]),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(titles(&results), vec!["Exact".to_string()]);
    }

    #[test]
    fn search_keyword_and_filter_combine() {
        let pool = search_pool();
        let conn = pool.get().unwrap();
        create_full(&conn, "Dragon Quest", &["game"], None, true, 0);
        create_full(&conn, "Dragon Diet", &["food"], None, false, 0);

        // Keyword matches both, but the favorite filter narrows to one (Req 5.4).
        let results = search(
            &conn,
            SearchQuery {
                keyword: Some("dragon".into()),
                is_favorite: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(titles(&results), vec!["Dragon Quest".to_string()]);
    }

    #[test]
    fn search_orders_by_each_field_and_direction() {
        let pool = search_pool();
        let conn = pool.get().unwrap();
        let a = create_full(&conn, "Apple", &[], None, false, 5);
        let b = create_full(&conn, "Cherry", &[], None, false, 1);
        let c = create_full(&conn, "Banana", &[], None, false, 9);
        // created: a<b<c ; updated set distinctly below.
        set_timestamps(&conn, &a.id, 100, 300);
        set_timestamps(&conn, &b.id, 200, 100);
        set_timestamps(&conn, &c.id, 300, 200);

        let by = |field: SortField, order: SortOrder| {
            titles(
                &search(
                    &conn,
                    SearchQuery {
                        sort_by: Some(field),
                        sort_order: Some(order),
                        ..Default::default()
                    },
                )
                .unwrap(),
            )
        };

        // Title.
        assert_eq!(
            by(SortField::Title, SortOrder::Asc),
            vec!["Apple", "Banana", "Cherry"]
        );
        assert_eq!(
            by(SortField::Title, SortOrder::Desc),
            vec!["Cherry", "Banana", "Apple"]
        );
        // usageCount: a=5,b=1,c=9.
        assert_eq!(
            by(SortField::UsageCount, SortOrder::Asc),
            vec!["Cherry", "Apple", "Banana"]
        );
        assert_eq!(
            by(SortField::UsageCount, SortOrder::Desc),
            vec!["Banana", "Apple", "Cherry"]
        );
        // createdAt: a=100,b=200,c=300.
        assert_eq!(
            by(SortField::CreatedAt, SortOrder::Asc),
            vec!["Apple", "Cherry", "Banana"]
        );
        // updatedAt: a=300,b=100,c=200.
        assert_eq!(
            by(SortField::UpdatedAt, SortOrder::Asc),
            vec!["Cherry", "Banana", "Apple"]
        );
        assert_eq!(
            by(SortField::UpdatedAt, SortOrder::Desc),
            vec!["Apple", "Banana", "Cherry"]
        );
    }

    #[test]
    fn search_defaults_to_updated_at_desc_when_sort_omitted() {
        let pool = search_pool();
        let conn = pool.get().unwrap();
        let a = create_full(&conn, "A", &[], None, false, 0);
        let b = create_full(&conn, "B", &[], None, false, 0);
        let c = create_full(&conn, "C", &[], None, false, 0);
        set_timestamps(&conn, &a.id, 0, 100);
        set_timestamps(&conn, &b.id, 0, 300);
        set_timestamps(&conn, &c.id, 0, 200);

        // No sort specified -> updatedAt DESC (Req 5.8): b(300), c(200), a(100).
        let results = search(&conn, SearchQuery::default()).unwrap();
        assert_eq!(titles(&results), vec!["B", "C", "A"]);
    }

    #[test]
    fn search_clamps_limit_and_applies_offset() {
        let pool = search_pool();
        let conn = pool.get().unwrap();
        // 5 prompts ordered deterministically by updatedAt DESC: e,d,c,b,a.
        for (i, name) in ["a", "b", "c", "d", "e"].iter().enumerate() {
            let p = create_full(&conn, name, &[], None, false, 0);
            set_timestamps(&conn, &p.id, 0, (i as i64 + 1) * 100);
        }

        // limit 0 clamps up to 1 (Req 5.6).
        let one = search(
            &conn,
            SearchQuery {
                limit: Some(0),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(titles(&one), vec!["e"]);

        // limit 101 clamps down to 100, returning all 5 available rows.
        let all = search(
            &conn,
            SearchQuery {
                limit: Some(101),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(all.len(), 5);

        // offset skips into the ordered window (Req 5.6, 5.9).
        let offset = search(
            &conn,
            SearchQuery {
                limit: Some(2),
                offset: Some(2),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(titles(&offset), vec!["c", "b"]);
    }

    #[test]
    fn search_default_limit_is_50() {
        let pool = search_pool();
        let conn = pool.get().unwrap();
        // 51 prompts; the default limit returns at most 50 (Req 5.9).
        for i in 0..51 {
            create_full(&conn, &format!("P{i:02}"), &[], None, false, 0);
        }
        let results = search(&conn, SearchQuery::default()).unwrap();
        assert_eq!(results.len(), 50);
        assert_eq!(results.total, 51);
        assert!(results.has_more);
    }

    #[test]
    fn search_pages_reach_all_250_prompts_without_duplicates() {
        let pool = search_pool();
        let conn = pool.get().unwrap();
        for i in 0..250 {
            create_full(&conn, &format!("Prompt {i:03}"), &[], None, false, 0);
        }

        let mut ids = std::collections::HashSet::new();
        for offset in [0, 100, 200] {
            let page = search(
                &conn,
                SearchQuery {
                    sort_by: Some(SortField::Title),
                    sort_order: Some(SortOrder::Asc),
                    limit: Some(100),
                    offset: Some(offset),
                    ..Default::default()
                },
            )
            .unwrap();
            assert_eq!(page.total, 250);
            assert_eq!(page.offset, offset);
            assert_eq!(page.has_more, offset < 200);
            for prompt in page.items {
                assert!(ids.insert(prompt.id), "duplicate prompt across pages");
            }
        }
        assert_eq!(ids.len(), 250);
    }

    #[test]
    fn search_list_items_omit_prompt_bodies() {
        let pool = search_pool();
        let conn = pool.get().unwrap();
        create_full(&conn, "Body Prompt", &["tag"], None, false, 0);
        let page = search(&conn, SearchQuery::default()).unwrap();
        assert_eq!(page.items.len(), 1);
        let value = serde_json::to_value(&page.items[0]).unwrap();
        assert!(value.get("userPrompt").is_none());
        assert!(value.get("systemPrompt").is_none());
        assert!(value.get("messages").is_none());
        assert_eq!(value["title"], "Body Prompt");
    }

    #[test]
    fn counts_returns_folder_tag_total_and_favorites() {
        let pool = search_pool();
        let conn = pool.get().unwrap();
        conn.execute(
            "INSERT INTO folders (id, name, created_at) VALUES ('f1','F1',0),('f2','Empty',0)",
            [],
        )
        .unwrap();
        create_full(&conn, "A", &["red", "blue"], Some("f1"), true, 0);
        create_full(&conn, "B", &["red"], Some("f1"), false, 0);
        create_full(&conn, "C", &[], None, true, 0);
        let counts = counts(&conn).unwrap();
        assert_eq!(counts.total, 3);
        assert_eq!(counts.favorites, 2);
        assert_eq!(counts.folders.get("f1"), Some(&2));
        assert_eq!(counts.folders.get("f2"), Some(&0));
        assert_eq!(counts.tags.get("red"), Some(&2));
        assert_eq!(counts.tags.get("blue"), Some(&1));
    }

    #[test]
    fn search_keyword_with_special_chars_does_not_panic() {
        let pool = search_pool();
        let conn = pool.get().unwrap();
        create_full(&conn, "Normal Prompt", &[], None, false, 0);

        // Each of these contains FTS5 operators/special characters. The contract
        // is: return a result set or a structured PARSE error, never panic (5.7).
        for keyword in [
            "dragon OR phoenix",
            "\"unbalanced",
            "(a AND b)",
            "* ^ : NEAR",
            "title:foo",
            "NOT something",
            "a-b c+d",
        ] {
            let result = search(
                &conn,
                SearchQuery {
                    keyword: Some(keyword.into()),
                    ..Default::default()
                },
            );
            match result {
                Ok(_) => {}
                Err(e) => assert_eq!(
                    e.code,
                    ErrorCode::Parse,
                    "special-char keyword `{keyword}` should yield a PARSE error, got {e}"
                ),
            }
        }
    }

    #[test]
    fn search_reflects_read_after_write() {
        let pool = search_pool();
        let conn = pool.get().unwrap();

        // Not findable before creation.
        let before = search(
            &conn,
            SearchQuery {
                keyword: Some("Zephyr".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(before.is_empty());

        // Create, then immediately search: the new prompt is findable (Req 5.2).
        let created = create_full(&conn, "Zephyr Engine", &[], None, false, 0);
        let after = search(
            &conn,
            SearchQuery {
                keyword: Some("Zephyr".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(titles(&after), vec!["Zephyr Engine".to_string()]);

        // Move to Trash, then search: no longer findable.
        move_to_trash(&conn, &created.id, false).unwrap();
        let gone = search(
            &conn,
            SearchQuery {
                keyword: Some("Zephyr".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(gone.is_empty());
    }

    #[test]
    fn private_prompt_is_encrypted_redacted_unsearchable_and_rekeyed() {
        let pool = search_pool();
        let conn = pool.get().unwrap();
        let encryption = Mutex::new(crate::state::EncryptionState::default());
        crate::services::security::set_master_password(&conn, &encryption, "old-password").unwrap();

        let created = create_secure(
            &conn,
            &encryption,
            PromptCreate {
                title: "Private metadata".into(),
                description: Some("classified description".into()),
                system_prompt: Some("classified system".into()),
                user_prompt: "classified body".into(),
                source: Some("classified source".into()),
                notes: Some("classified notes".into()),
                is_private: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(created.user_prompt, "classified body");
        assert!(created.is_private);
        assert!(!created.is_locked);

        let stored = get(&conn, &created.id).unwrap();
        assert!(stored.user_prompt.starts_with("ENC::"));
        assert!(!stored.user_prompt.contains("classified"));
        let stored_revision = crate::services::version::list(&conn, &created.id).unwrap();
        assert!(stored_revision[0].user_prompt.starts_with("ENC::"));

        let found = search_secure(
            &conn,
            &encryption,
            SearchQuery {
                keyword: Some("classified".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(found.total, 0);

        crate::services::security::lock(&encryption).unwrap();
        let locked = get_secure(&conn, &encryption, &created.id).unwrap();
        assert!(locked.is_locked);
        assert!(locked.user_prompt.is_empty());
        assert!(locked.description.is_none());
        assert_eq!(
            copy_secure(&conn, &encryption, &created.id, &Default::default())
                .unwrap_err()
                .code,
            ErrorCode::Unauthorized
        );

        crate::services::security::unlock(&conn, &encryption, "old-password").unwrap();
        crate::services::security::change_master_password(
            &conn,
            &encryption,
            "old-password",
            "new-password",
        )
        .unwrap();
        crate::services::security::lock(&encryption).unwrap();
        crate::services::security::unlock(&conn, &encryption, "new-password").unwrap();
        let rekeyed = get_secure(&conn, &encryption, &created.id).unwrap();
        assert_eq!(rekeyed.user_prompt, "classified body");
        assert_eq!(rekeyed.notes.as_deref(), Some("classified notes"));
    }

    #[test]
    fn create_secure_private_while_locked_is_unauthorized_and_writes_nothing() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let encryption = Mutex::new(EncryptionState::default());
        crate::services::security::set_master_password(&conn, &encryption, "password123").unwrap();
        crate::services::security::lock(&encryption).unwrap();
        let before = list(&conn).unwrap().len();

        let err = create_secure(
            &conn,
            &encryption,
            PromptCreate {
                title: "Locked private".into(),
                user_prompt: "secret body".into(),
                is_private: Some(true),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::Unauthorized);
        assert_eq!(list(&conn).unwrap().len(), before);
        assert!(list(&conn).unwrap().is_empty());
    }

    #[test]
    fn update_secure_public_to_private_while_locked_is_unauthorized_and_unchanged() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let encryption = Mutex::new(EncryptionState::default());
        let created = create(
            &conn,
            PromptCreate {
                title: "Public prompt".into(),
                user_prompt: "public body".into(),
                is_private: Some(false),
                ..Default::default()
            },
        )
        .unwrap();
        crate::services::security::set_master_password(&conn, &encryption, "password123").unwrap();
        crate::services::security::lock(&encryption).unwrap();
        let before = get(&conn, &created.id).unwrap();

        let err = update_secure(
            &conn,
            &encryption,
            &created.id,
            PromptUpdate {
                is_private: Some(true),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::Unauthorized);
        assert_eq!(get(&conn, &created.id).unwrap(), before);
    }

    #[test]
    fn update_secure_private_content_while_locked_is_unauthorized_and_unchanged() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let encryption = Mutex::new(EncryptionState::default());
        crate::services::security::set_master_password(&conn, &encryption, "password123").unwrap();
        let created = create_secure(
            &conn,
            &encryption,
            PromptCreate {
                title: "Private prompt".into(),
                user_prompt: "classified body".into(),
                is_private: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        crate::services::security::lock(&encryption).unwrap();
        let before = get(&conn, &created.id).unwrap();

        let err = update_secure(
            &conn,
            &encryption,
            &created.id,
            PromptUpdate {
                user_prompt: Some("replacement body".into()),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert_eq!(err.code, ErrorCode::Unauthorized);
        assert_eq!(get(&conn, &created.id).unwrap(), before);
    }

    #[test]
    fn ordered_chat_messages_round_trip_in_private_revisions() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let encryption = Mutex::new(EncryptionState::default());
        crate::services::security::set_master_password(&conn, &encryption, "old-password").unwrap();
        let messages = vec![
            PromptMessage {
                role: "system".into(),
                content: "Be concise".into(),
            },
            PromptMessage {
                role: "user".into(),
                content: "Hello {{name}}".into(),
            },
            PromptMessage {
                role: "assistant".into(),
                content: "Hello".into(),
            },
        ];
        let created = create_secure(
            &conn,
            &encryption,
            PromptCreate {
                title: "Private chat".into(),
                user_prompt: String::new(),
                messages: Some(messages.clone()),
                is_private: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(created.messages, messages);

        let stored = get(&conn, &created.id).unwrap();
        assert!(stored
            .messages
            .iter()
            .all(|message| message.content.starts_with("ENC::")));
        let revision = crate::services::version::list(&conn, &created.id).unwrap();
        let key = crate::services::security::unlocked_key(&encryption).unwrap();
        assert_eq!(
            present_version(revision[0].clone(), key.as_deref())
                .unwrap()
                .messages,
            messages
        );

        crate::services::security::change_master_password(
            &conn,
            &encryption,
            "old-password",
            "new-password",
        )
        .unwrap();
        crate::services::security::lock(&encryption).unwrap();
        assert!(get_secure(&conn, &encryption, &created.id)
            .unwrap()
            .messages
            .is_empty());
        crate::services::security::unlock(&conn, &encryption, "new-password").unwrap();
        assert_eq!(
            get_secure(&conn, &encryption, &created.id)
                .unwrap()
                .messages,
            messages
        );
    }

    #[test]
    fn custom_type_derives_base_kind_and_round_trips_revision_duplicate_and_lock() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let definition = crate::services::prompt_type::create(
            &conn,
            crate::services::prompt_type::PromptTypeCreate {
                name: "Storyboard".into(),
                base_kind: "image".into(),
            },
        )
        .unwrap();
        let encryption = Mutex::new(EncryptionState::default());
        crate::services::security::set_master_password(&conn, &encryption, "password").unwrap();
        let created = create_secure(
            &conn,
            &encryption,
            PromptCreate {
                title: "Private storyboard".into(),
                user_prompt: "scene".into(),
                type_definition_id: Some(definition.id.clone()),
                is_private: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(created.prompt_type, PromptType::Image);
        assert_eq!(created.type_definition_id, Some(definition.id.clone()));

        let revision = crate::services::version::list(&conn, &created.id).unwrap();
        assert_eq!(revision[0].type_definition_id, Some(definition.id.clone()));
        assert_eq!(
            revision[0]
                .type_definition
                .as_ref()
                .map(|snapshot| snapshot.name.as_str()),
            Some("Storyboard")
        );
        let rendered = crate::services::evaluation::render_prompt(
            &conn,
            &encryption,
            &revision[0].id,
            &std::collections::BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(rendered.messages.last().unwrap().content, "scene");

        let duplicate = duplicate(&conn, &created.id).unwrap();
        assert_eq!(duplicate.type_definition_id, Some(definition.id.clone()));
        crate::services::security::lock(&encryption).unwrap();
        let locked = get_secure(&conn, &encryption, &created.id).unwrap();
        assert!(locked.is_locked);
        assert_eq!(locked.type_definition_id, Some(definition.id));
    }

    #[test]
    fn custom_type_rejects_missing_and_mismatched_pairs_before_mutation() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let definition = crate::services::prompt_type::create(
            &conn,
            crate::services::prompt_type::PromptTypeCreate {
                name: "Storyboard".into(),
                base_kind: "image".into(),
            },
        )
        .unwrap();
        let mismatch = create(
            &conn,
            PromptCreate {
                title: "Bad".into(),
                user_prompt: "body".into(),
                prompt_type: Some("text".into()),
                type_definition_id: Some(definition.id.clone()),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert_eq!(mismatch.code_str(), "VALIDATION");
        assert!(list(&conn).unwrap().is_empty());

        let created = create(
            &conn,
            PromptCreate {
                title: "Good".into(),
                user_prompt: "body".into(),
                type_definition_id: Some(definition.id),
                ..Default::default()
            },
        )
        .unwrap();
        let error = update(
            &conn,
            &created.id,
            PromptUpdate {
                title: Some("Must not persist".into()),
                prompt_type: Some("text".into()),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert_eq!(error.code_str(), "VALIDATION");
        assert_eq!(get(&conn, &created.id).unwrap().title, "Good");

        let missing = update(
            &conn,
            &created.id,
            PromptUpdate {
                type_definition_id: Some(Some("missing".into())),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert_eq!(missing.code_str(), "NOT_FOUND");
        let cleared = update(
            &conn,
            &created.id,
            PromptUpdate {
                prompt_type: Some("text".into()),
                type_definition_id: Some(None),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(cleared.prompt_type, PromptType::Text);
        assert_eq!(cleared.type_definition_id, None);
    }

    #[test]
    fn trash_lifecycle_is_lossless_and_isolates_active_surfaces() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        crate::storage::fts::init_fts(&conn).unwrap();
        let folder = crate::services::folder::create(
            &conn,
            crate::services::folder::CreateFolderInput {
                name: "Work".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let kept = create(
            &conn,
            PromptCreate {
                title: "Active Alpha".into(),
                user_prompt: "Active body".into(),
                tags: Some(vec!["shared".into(), "active-only".into()]),
                folder_id: Some(folder.id.clone()),
                is_favorite: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        let target = create(
            &conn,
            PromptCreate {
                title: "Trashed Beta".into(),
                description: Some("Findable description".into()),
                user_prompt: "Trashed body".into(),
                tags: Some(vec!["shared".into(), "trash-only".into()]),
                folder_id: Some(folder.id.clone()),
                is_favorite: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        increment_usage(&conn, &target.id).unwrap();
        let rev_before = crate::services::version::list(&conn, &target.id).unwrap();
        conn.execute(
            "INSERT INTO test_sets (id, name, created_at, updated_at) VALUES ('ts1', 'Set', 0, 0)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO prompt_labels (prompt_id, label, prompt_revision_id, updated_at) VALUES (?1, 'candidate', ?2, 0)",
            params![target.id, rev_before[0].id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO prompt_label_history (id, prompt_id, label, from_revision_id, to_revision_id, action, created_at)
             VALUES ('lh-target', ?1, 'candidate', NULL, ?2, 'move', 0),
                    ('lh-kept', ?3, 'candidate', NULL, 'r-kept', 'move', 0)",
            params![target.id, rev_before[0].id, kept.id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO evaluation_runs (id, test_set_id, prompt_revision_ids, profile_revision_ids, evaluator_ids, status, total_cells, started_at, runtime_version)
             VALUES ('er1', 'ts1', '[]', '[]', '[]', 'success', 1, 0, 'evaluation-v1')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO evaluation_cells (id, evaluation_run_id, prompt_revision_id, profile_revision_id, test_case_id, status, cache_key, sort_order)
             VALUES ('ec1', 'er1', ?1, 'prof', 'case', 'success', 'k', 0)",
            [&rev_before[0].id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO prompt_runs (id, prompt_revision_id, profile_revision_id, status, started_at)
             VALUES ('pr1', ?1, 'prof', 'success', 0)",
            [&rev_before[0].id],
        )
        .unwrap();

        move_to_trash(&conn, &target.id, false).unwrap();

        // Active-only direct-by-ID and collection isolation.
        assert_eq!(
            get(&conn, &target.id).unwrap_err().code,
            ErrorCode::NotFound
        );
        assert_eq!(
            get_non_private(&conn, &target.id).unwrap_err().code,
            ErrorCode::NotFound
        );
        assert_eq!(
            copy(&conn, &target.id, &HashMap::new()).unwrap_err().code,
            ErrorCode::NotFound
        );
        assert_eq!(
            duplicate(&conn, &target.id).unwrap_err().code,
            ErrorCode::NotFound
        );
        assert_eq!(
            update(
                &conn,
                &target.id,
                PromptUpdate {
                    title: Some("Nope".into()),
                    ..Default::default()
                }
            )
            .unwrap_err()
            .code,
            ErrorCode::NotFound
        );
        assert_eq!(
            set_favorite(&conn, &target.id, false).unwrap_err().code,
            ErrorCode::NotFound
        );
        assert_eq!(
            increment_usage(&conn, &target.id).unwrap_err().code,
            ErrorCode::NotFound
        );
        assert_eq!(
            crate::services::version::create(&conn, &target.id, None)
                .unwrap_err()
                .code,
            ErrorCode::NotFound
        );
        assert_eq!(
            crate::services::version::rollback(&conn, &target.id, 1)
                .unwrap_err()
                .code,
            ErrorCode::NotFound
        );
        assert_eq!(
            crate::services::agent_tags::add(&conn, &target.id, &["x".into()])
                .unwrap_err()
                .code,
            ErrorCode::NotFound
        );
        assert_eq!(
            crate::services::evaluation::authorize_labels(&conn, &target.id, true)
                .unwrap_err()
                .code,
            ErrorCode::NotFound
        );
        assert_eq!(
            apply_batch(
                &conn,
                &BTreeMap::from([(target.id.clone(), target.current_version)]),
                BatchChange::Move(None),
                true,
            )
            .unwrap_err()
            .code,
            ErrorCode::NotFound
        );
        assert_eq!(
            apply_batch(
                &conn,
                &BTreeMap::from([(target.id.clone(), target.current_version)]),
                BatchChange::AddTags(&["new".into()]),
                true,
            )
            .unwrap_err()
            .code,
            ErrorCode::NotFound
        );
        assert_eq!(
            delete_permanent(&conn, &kept.id, true).unwrap_err().code,
            ErrorCode::Conflict
        );
        assert_eq!(
            move_to_trash(&conn, &target.id, true).unwrap_err().code,
            ErrorCode::Conflict
        );
        assert_eq!(
            restore_from_trash(&conn, &kept.id, true).unwrap_err().code,
            ErrorCode::Conflict
        );

        let counts = counts(&conn).unwrap();
        assert_eq!(counts.total, 1);
        assert_eq!(counts.favorites, 1);
        assert_eq!(counts.trash, 1);
        assert_eq!(counts.folders.get(&folder.id), Some(&1));
        assert_eq!(counts.tags.get("shared"), Some(&1));
        assert!(!counts.tags.contains_key("trash-only"));
        assert_eq!(tag_list(&conn).unwrap(), vec!["active-only", "shared"]);
        assert!(suggestions(&conn, "Beta").unwrap().is_empty());
        assert_eq!(suggestions(&conn, "").unwrap().len(), 1);
        assert_eq!(search(&conn, SearchQuery::default()).unwrap().total, 1);

        // Tag rename/delete ignore trashed rows.
        tag_rename(&conn, "trash-only", "renamed").unwrap();
        tag_rename(&conn, "shared", "common").unwrap();
        let detail = get_trash_detail(&conn, None, &target.id).unwrap();
        assert_eq!(detail.folder_name.as_deref(), Some("Work"));
        assert_eq!(detail.prompt.tags, vec!["shared", "trash-only"]);

        // Restore is lossless.
        restore_from_trash(&conn, &target.id, false).unwrap();
        let restored = get(&conn, &target.id).unwrap();
        assert_eq!(restored.folder_id.as_deref(), Some(folder.id.as_str()));
        assert_eq!(restored.usage_count, 1);
        assert_eq!(restored.updated_at, target.updated_at);
        assert_eq!(
            crate::services::version::list(&conn, &target.id).unwrap(),
            rev_before
        );

        // Trash -> delete folder clears trashed folder_id without error; active gets unassignment revision.
        move_to_trash(&conn, &target.id, false).unwrap();
        crate::services::folder::change(
            &conn,
            None,
            crate::services::folder::FolderChange::Delete(folder.id),
            true,
        )
        .unwrap();
        let kept_after = get(&conn, &kept.id).unwrap();
        assert_eq!(kept_after.folder_id, None);
        // Revision 2 came from tag_rename("shared", "common"); revision 3 from folder deletion.
        assert_eq!(kept_after.current_version, kept.current_version + 2);
        let detail_after_folder = get_trash_detail(&conn, None, &target.id).unwrap();
        assert_eq!(detail_after_folder.folder_name, None);
        assert_eq!(detail_after_folder.prompt.folder_id, None);

        // Permanent delete removes owned rows and target label history while preserving evaluation tables and kept history.
        delete_permanent(&conn, &target.id, false).unwrap();
        let count_of = |table: &str, where_sql: &str| -> i64 {
            conn.query_row(
                &format!("SELECT COUNT(*) FROM {table} WHERE {where_sql}"),
                [],
                |row| row.get(0),
            )
            .unwrap()
        };
        assert_eq!(
            count_of("prompt_versions", &format!("prompt_id = '{}'", target.id)),
            0
        );
        assert_eq!(count_of("prompt_runs", "id = 'pr1'"), 0);
        assert_eq!(
            count_of("prompt_labels", &format!("prompt_id = '{}'", target.id)),
            0
        );
        assert_eq!(
            count_of(
                "prompt_usage_events",
                &format!("prompt_id = '{}'", target.id)
            ),
            0
        );
        assert_eq!(count_of("prompt_label_history", "id = 'lh-target'"), 0);
        assert_eq!(count_of("prompt_label_history", "id = 'lh-kept'"), 1);
        assert_eq!(count_of("evaluation_runs", "id = 'er1'"), 1);
        assert_eq!(count_of("evaluation_cells", "id = 'ec1'"), 1);
    }

    #[test]
    fn trash_batch_version_checks_and_atomic_rollback() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let first = create_tagged(&conn, "First", "body", &[]);
        let second = create_tagged(&conn, "Second", "body", &[]);
        let selected = BTreeMap::from([
            (first.id.clone(), first.current_version),
            (second.id.clone(), second.current_version),
        ]);
        // Permanent delete rejects active rows.
        assert_eq!(
            apply_batch(&conn, &selected, BatchChange::PermanentDelete, true)
                .unwrap_err()
                .code,
            ErrorCode::Conflict
        );
        // Stale version rolls back entire batch.
        let mut stale = selected.clone();
        stale.insert(second.id.clone(), second.current_version + 9);
        assert_eq!(
            apply_batch(&conn, &stale, BatchChange::Trash, true)
                .unwrap_err()
                .code,
            ErrorCode::Conflict
        );
        assert!(get(&conn, &first.id).is_ok());

        apply_batch(&conn, &selected, BatchChange::Trash, true).unwrap();
        assert_eq!(counts(&conn).unwrap().trash, 2);
        apply_batch(&conn, &selected, BatchChange::Restore, true).unwrap();
        assert_eq!(counts(&conn).unwrap().total, 2);
        apply_batch(&conn, &selected, BatchChange::Trash, true).unwrap();
        apply_batch(&conn, &selected, BatchChange::PermanentDelete, true).unwrap();
        assert_eq!(counts(&conn).unwrap().trash, 0);
        assert_eq!(counts(&conn).unwrap().total, 0);
    }

    #[test]
    fn trash_enforces_private_lock_search_redaction_and_rekeying() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let encryption = Mutex::new(EncryptionState::default());
        crate::services::security::set_master_password(&conn, &encryption, "old-passphrase")
            .unwrap();
        let public = create(
            &conn,
            PromptCreate {
                title: "Public Item".into(),
                description: Some("Visible hint".into()),
                user_prompt: "open".into(),
                tags: Some(vec!["alpha".into()]),
                ..Default::default()
            },
        )
        .unwrap();
        let secret = create_secure(
            &conn,
            &encryption,
            PromptCreate {
                title: "Secret Note".into(),
                description: Some("needle-in-ciphertext".into()),
                user_prompt: "classified-body".into(),
                tags: Some(vec!["beta".into()]),
                is_private: Some(true),
                ..Default::default()
            },
        )
        .unwrap();

        move_to_trash(&conn, &public.id, true).unwrap();
        // Locked private operations deny with UNAUTHORIZED.
        crate::services::security::lock(&encryption).unwrap();
        assert_eq!(
            move_to_trash(&conn, &secret.id, false).unwrap_err().code,
            ErrorCode::Unauthorized
        );
        crate::services::security::unlock(&conn, &encryption, "old-passphrase").unwrap();
        move_to_trash(&conn, &secret.id, true).unwrap();
        crate::services::security::lock(&encryption).unwrap();
        assert_eq!(
            restore_from_trash(&conn, &secret.id, false)
                .unwrap_err()
                .code,
            ErrorCode::Unauthorized
        );
        assert_eq!(
            delete_permanent(&conn, &secret.id, false).unwrap_err().code,
            ErrorCode::Unauthorized
        );
        // Mixed public + locked private Empty Trash rejects with zero rows deleted.
        assert_eq!(
            empty_trash(&conn, false).unwrap_err().code,
            ErrorCode::Unauthorized
        );
        assert_eq!(counts(&conn).unwrap().trash, 2);

        // Trash search redacts locked descriptions and never matches locked description text.
        let hidden = search_trash_secure(
            &conn,
            &encryption,
            TrashSearchQuery {
                keyword: Some("NEEDLE-IN-CIPHERTEXT".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(hidden.total, 0);
        let by_title = search_trash_secure(
            &conn,
            &encryption,
            TrashSearchQuery {
                sort_by: Some(TrashSortField::Title),
                sort_order: Some(SortOrder::Asc),
                limit: Some(1),
                offset: Some(0),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(by_title.total, 2);
        assert!(by_title.has_more);
        assert_eq!(by_title.items[0].id, public.id);
        let locked_detail = get_trash_detail(&conn, None, &secret.id).unwrap();
        assert!(locked_detail.prompt.is_locked);
        assert!(locked_detail.prompt.description.is_none());
        assert!(locked_detail.prompt.user_prompt.is_empty());

        // Rotating the master password re-keys trashed private prompts.
        crate::services::security::change_master_password(
            &conn,
            &encryption,
            "old-passphrase",
            "new-passphrase",
        )
        .unwrap();
        let unlocked_match = search_trash_secure(
            &conn,
            &encryption,
            TrashSearchQuery {
                keyword: Some("NEEDLE".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(unlocked_match.total, 1);
        assert_eq!(unlocked_match.items[0].id, secret.id);
        assert_eq!(
            unlocked_match.items[0].description.as_deref(),
            Some("needle-in-ciphertext")
        );
        let key = crate::services::security::unlocked_key(&encryption).unwrap();
        let unlocked_detail = get_trash_detail(&conn, key.as_deref(), &secret.id).unwrap();
        assert!(!unlocked_detail.prompt.is_locked);
        assert_eq!(unlocked_detail.prompt.user_prompt, "classified-body");

        // Unlocked Empty Trash deletes both rows cleanly.
        assert_eq!(empty_trash(&conn, true).unwrap(), 2);
        assert_eq!(counts(&conn).unwrap().trash, 0);
    }

    #[test]
    fn create_and_update_normalize_agents_models_while_keeping_tags_case_sensitive() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        crate::storage::fts::init_fts(&conn).unwrap();

        let created = create(
            &conn,
            PromptCreate {
                title: "Classification Prompt".into(),
                user_prompt: "Run review".into(),
                tags: Some(vec!["Alpha".into(), "alpha".into()]),
                agents: Some(vec![
                    "  codex ".into(),
                    "CODEX".into(),
                    "".into(),
                    "  ".into(),
                    "CustomBot".into(),
                    "custombot".into(),
                ]),
                models: Some(vec![
                    " gpt-5.4 ".into(),
                    "GPT-5.4".into(),
                    "LocalModel".into(),
                    "localmodel".into(),
                ]),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(created.tags, vec!["Alpha", "alpha"]);
        assert_eq!(created.agents, vec!["Codex", "CustomBot"]);
        assert_eq!(created.models, vec!["GPT-5.4", "LocalModel"]);

        let updated = update(
            &conn,
            &created.id,
            PromptUpdate {
                agents: Some(vec!["  claude code".into(), "CLAUDE CODE".into()]),
                models: Some(vec!["deepseek r1".into()]),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(updated.agents, vec!["Claude Code"]);
        assert_eq!(updated.models, vec!["DeepSeek R1"]);
        assert_eq!(updated.tags, vec!["Alpha", "alpha"]);

        // FTS5 reflects updated classification terms and drops removed ones.
        let hit = search(
            &conn,
            SearchQuery {
                keyword: Some("DeepSeek".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(hit.total, 1);
        let gone = search(
            &conn,
            SearchQuery {
                keyword: Some("CustomBot".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(gone.total, 0);
    }

    #[test]
    fn search_evaluates_classification_or_and_unassigned_and_rejects_conflicts() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        crate::storage::fts::init_fts(&conn).unwrap();
        conn.execute(
            "INSERT INTO folders (id, name, created_at) VALUES ('f1', 'Work', 0)",
            [],
        )
        .unwrap();

        let p1 = create(
            &conn,
            PromptCreate {
                title: "Refactor Rust".into(),
                user_prompt: "Refactor crate".into(),
                tags: Some(vec!["rust".into()]),
                agents: Some(vec!["Claude Code".into()]),
                models: Some(vec!["Claude Opus 4.6".into()]),
                folder_id: Some("f1".into()),
                is_favorite: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        let p2 = create(
            &conn,
            PromptCreate {
                title: "Refactor TS".into(),
                user_prompt: "Refactor web".into(),
                tags: Some(vec!["rust".into()]),
                agents: Some(vec!["Codex".into()]),
                models: Some(vec!["GPT-5.4".into()]),
                folder_id: Some("f1".into()),
                is_favorite: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        let p3 = create(
            &conn,
            PromptCreate {
                title: "Model Only".into(),
                user_prompt: "No agent yet".into(),
                models: Some(vec!["GPT-5.4".into()]),
                ..Default::default()
            },
        )
        .unwrap();
        let p4 = create(
            &conn,
            PromptCreate {
                title: "Unclassified".into(),
                user_prompt: "Nothing assigned".into(),
                ..Default::default()
            },
        )
        .unwrap();

        // Within-dimension OR (case-insensitive) over agents.
        let or_agents = search(
            &conn,
            SearchQuery {
                agents: Some(vec!["claude code".into(), "CODEX".into()]),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(or_agents.total, 2);
        let ids: std::collections::HashSet<_> =
            or_agents.items.iter().map(|i| i.id.as_str()).collect();
        assert!(ids.contains(p1.id.as_str()) && ids.contains(p2.id.as_str()));

        // Cross-dimension AND across keyword, favorite, folder, tags, agents, models.
        let intersected = search(
            &conn,
            SearchQuery {
                keyword: Some("Refactor".into()),
                tags: Some(vec!["rust".into()]),
                folder_id: Some("f1".into()),
                is_favorite: Some(true),
                agents: Some(vec!["claude code".into(), "codex".into()]),
                models: Some(vec!["gpt-5.4".into(), "deepseek v3".into()]),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(intersected.total, 1);
        assert_eq!(intersected.items[0].id, p2.id);

        // Unassigned filters + cross-dimension combination.
        let no_agent = search(
            &conn,
            SearchQuery {
                unassigned_agents: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(no_agent.total, 2);
        let no_agent_with_model = search(
            &conn,
            SearchQuery {
                unassigned_agents: Some(true),
                models: Some(vec!["gpt-5.4".into()]),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(no_agent_with_model.total, 1);
        assert_eq!(no_agent_with_model.items[0].id, p3.id);

        let no_model = search(
            &conn,
            SearchQuery {
                unassigned_models: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(no_model.total, 1);
        assert_eq!(no_model.items[0].id, p4.id);

        // Empty vec with unassigned_agents is allowed; non-empty values are rejected with VALIDATION.
        let empty_ok = search(
            &conn,
            SearchQuery {
                agents: Some(vec![]),
                unassigned_agents: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(empty_ok.total, 2);

        let agent_conflict = search(
            &conn,
            SearchQuery {
                agents: Some(vec!["Codex".into()]),
                unassigned_agents: Some(true),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert_eq!(agent_conflict.code, ErrorCode::Validation);

        let model_conflict = search(
            &conn,
            SearchQuery {
                models: Some(vec!["GPT-5.4".into()]),
                unassigned_models: Some(true),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert_eq!(model_conflict.code, ErrorCode::Validation);
    }

    #[test]
    fn counts_aggregates_live_classification_case_insensitively_without_zero_presets() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let encryption = Mutex::new(EncryptionState::default());
        crate::services::security::set_initial_master_password(
            &conn,
            &encryption,
            "fixture-passphrase",
        )
        .unwrap();

        create(
            &conn,
            PromptCreate {
                title: "First".into(),
                user_prompt: "body".into(),
                agents: Some(vec!["MyTool".into(), "codex".into()]),
                models: Some(vec!["gpt-5.4".into()]),
                ..Default::default()
            },
        )
        .unwrap();
        // Raw row simulating differing custom case + lowercase preset casing.
        conn.execute(
            "INSERT INTO prompts (id, title, user_prompt, agents, models, created_at, updated_at) \
             VALUES ('raw-2', 'Second', 'body', '[\"mytool\",\"CODEX\"]', '[\"GPT-5.4\",\"CustomLLM\"]', 9999999999999, 9999999999999)",
            [],
        )
        .unwrap();
        create_secure(
            &conn,
            &encryption,
            PromptCreate {
                title: "Private Active".into(),
                user_prompt: "secret".into(),
                agents: Some(vec!["Cursor".into()]),
                is_private: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        create(
            &conn,
            PromptCreate {
                title: "Unassigned".into(),
                user_prompt: "body".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let trashed = create(
            &conn,
            PromptCreate {
                title: "Trashed".into(),
                user_prompt: "body".into(),
                agents: Some(vec!["Windsurf".into()]),
                models: Some(vec!["DeepSeek V3".into()]),
                ..Default::default()
            },
        )
        .unwrap();
        move_to_trash(&conn, &trashed.id, true).unwrap();

        let summary = counts(&conn).unwrap();
        assert_eq!(summary.total, 4);
        assert_eq!(summary.trash, 1);
        assert_eq!(summary.unassigned_agents, 1);
        assert_eq!(summary.unassigned_models, 2);
        assert_eq!(
            summary.agents,
            BTreeMap::from([
                ("Codex".to_string(), 2),
                ("Cursor".to_string(), 1),
                ("MyTool".to_string(), 2),
            ])
        );
        assert_eq!(
            summary.models,
            BTreeMap::from([("CustomLLM".to_string(), 1), ("GPT-5.4".to_string(), 2)])
        );
        assert!(!summary.agents.contains_key("Windsurf"));
        assert!(!summary.agents.contains_key("OpenCode"));
        assert!(!summary.models.contains_key("DeepSeek V3"));
    }

    #[test]
    fn locked_private_exposes_public_classification_excludes_fts_and_matches_trash_search() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        crate::storage::fts::init_fts(&conn).unwrap();
        let encryption = Mutex::new(EncryptionState::default());
        crate::services::security::set_initial_master_password(
            &conn,
            &encryption,
            "fixture-passphrase",
        )
        .unwrap();

        let secret = create_secure(
            &conn,
            &encryption,
            PromptCreate {
                title: "Private Classified".into(),
                description: Some("hidden-secret-desc".into()),
                user_prompt: "hidden-secret-body".into(),
                agents: Some(vec!["claude code".into()]),
                models: Some(vec!["claude opus 4.6".into()]),
                is_private: Some(true),
                ..Default::default()
            },
        )
        .unwrap();

        crate::services::security::lock(&encryption).unwrap();

        // Locked Prompt exposes public classification while redacting private content.
        let locked_prompt = get_secure(&conn, &encryption, &secret.id).unwrap();
        assert!(locked_prompt.is_locked);
        assert!(locked_prompt.description.is_none());
        assert!(locked_prompt.user_prompt.is_empty());
        assert_eq!(locked_prompt.agents, vec!["Claude Code"]);
        assert_eq!(locked_prompt.models, vec!["Claude Opus 4.6"]);

        // Active filter matches locked private card by classification, while FTS keyword excludes it.
        let by_filter = search_secure(
            &conn,
            &encryption,
            SearchQuery {
                agents: Some(vec!["CLAUDE CODE".into()]),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(by_filter.total, 1);
        assert!(by_filter.items[0].is_locked);
        assert_eq!(by_filter.items[0].agents, vec!["Claude Code"]);
        assert_eq!(by_filter.items[0].models, vec!["Claude Opus 4.6"]);

        let by_fts = search_secure(
            &conn,
            &encryption,
            SearchQuery {
                keyword: Some("Opus".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(by_fts.total, 0);

        // Trash search matches public agents/models on locked private rows without exposing content.
        move_to_trash(&conn, &secret.id, true).unwrap();
        let trash_agent_hit = search_trash_secure(
            &conn,
            &encryption,
            TrashSearchQuery {
                keyword: Some("claude code".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(trash_agent_hit.total, 1);
        assert_eq!(trash_agent_hit.items[0].id, secret.id);
        assert!(trash_agent_hit.items[0].is_locked);
        assert!(trash_agent_hit.items[0].description.is_none());
        assert_eq!(trash_agent_hit.items[0].agents, vec!["Claude Code"]);

        let trash_model_hit = search_trash_secure(
            &conn,
            &encryption,
            TrashSearchQuery {
                keyword: Some("OPUS 4.6".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(trash_model_hit.total, 1);
        assert_eq!(trash_model_hit.items[0].models, vec!["Claude Opus 4.6"]);

        let trash_secret_miss = search_trash_secure(
            &conn,
            &encryption,
            TrashSearchQuery {
                keyword: Some("hidden-secret".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(trash_secret_miss.total, 0);

        let locked_trash_detail = get_trash_detail(&conn, None, &secret.id).unwrap();
        assert!(locked_trash_detail.prompt.is_locked);
        assert!(locked_trash_detail.prompt.description.is_none());
        assert!(locked_trash_detail.prompt.user_prompt.is_empty());
        assert_eq!(locked_trash_detail.prompt.agents, vec!["Claude Code"]);
        assert_eq!(locked_trash_detail.prompt.models, vec!["Claude Opus 4.6"]);
    }

    #[test]
    fn editor_guard_detects_concurrent_classification_conflicts_and_preserves_untouched_fields() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let created = create(
            &conn,
            PromptCreate {
                title: "Concurrent".into(),
                user_prompt: "initial".into(),
                agents: Some(vec!["Codex".into()]),
                models: Some(vec!["GPT-5.4".into()]),
                ..Default::default()
            },
        )
        .unwrap();

        // External writer adds Cursor and Claude Opus 4.6 while editor is open.
        update(
            &conn,
            &created.id,
            PromptUpdate {
                agents: Some(vec!["Codex".into(), "Cursor".into()]),
                models: Some(vec!["GPT-5.4".into(), "Claude Opus 4.6".into()]),
                ..Default::default()
            },
        )
        .unwrap();

        // 1. Editor saves only body (agents/models omitted) -> external classification preserved.
        let preserved = update_guarded(
            &conn,
            None,
            &created.id,
            PromptUpdate {
                user_prompt: Some("updated body".into()),
                ..Default::default()
            },
            EditorGuard::default(),
        )
        .unwrap();
        assert_eq!(preserved.agents, vec!["Codex", "Cursor"]);
        assert_eq!(preserved.models, vec!["GPT-5.4", "Claude Opus 4.6"]);

        // 2. Editor tries to save conflicting agents edit -> CONFLICT with field="agents".
        let agent_err = update_guarded(
            &conn,
            None,
            &created.id,
            PromptUpdate {
                agents: Some(vec!["Codex".into(), "Windsurf".into()]),
                ..Default::default()
            },
            EditorGuard {
                previous_agents: Some(vec!["Codex".into()]),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert_eq!(agent_err.code_str(), "CONFLICT");
        assert_eq!(
            agent_err
                .details
                .as_ref()
                .and_then(|d| d.get("field"))
                .and_then(|v| v.as_str()),
            Some("agents")
        );

        // 3. Editor tries to save conflicting models edit -> CONFLICT with field="models".
        let model_err = update_guarded(
            &conn,
            None,
            &created.id,
            PromptUpdate {
                models: Some(vec!["GPT-5.4".into(), "DeepSeek R1".into()]),
                ..Default::default()
            },
            EditorGuard {
                previous_models: Some(vec!["GPT-5.4".into()]),
                ..Default::default()
            },
        )
        .unwrap_err();
        assert_eq!(model_err.code_str(), "CONFLICT");
        assert_eq!(
            model_err
                .details
                .as_ref()
                .and_then(|d| d.get("field"))
                .and_then(|v| v.as_str()),
            Some("models")
        );

        // 4. Convergent edit (normalized match with DB state) succeeds without spurious conflict or revision.
        let before_version = get(&conn, &created.id).unwrap().current_version;
        let convergent = update_guarded(
            &conn,
            None,
            &created.id,
            PromptUpdate {
                agents: Some(vec!["codex".into(), "CURSOR".into()]),
                ..Default::default()
            },
            EditorGuard {
                previous_agents: Some(vec!["Codex".into()]),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(convergent.current_version, before_version);
        assert_eq!(convergent.agents, vec!["Codex", "Cursor"]);
    }
}
