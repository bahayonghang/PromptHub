//! Versioned, one-request console entry point for the local agent skill.

mod offline;
pub mod protocol;
pub(crate) mod reads;

use std::collections::HashSet;
use std::io::{Read, Write};
use std::process::ExitCode;

use rusqlite::Connection;
use serde_json::{json, Value};

use crate::error::{AppError, CommandResult};
use crate::models::SearchQuery;
use crate::ownership;
use crate::services::prompt;
use protocol::Action;

fn normalize_tags(tags: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    tags.iter()
        .map(|tag| tag.trim())
        .filter(|tag| !tag.is_empty() && seen.insert(*tag))
        .map(str::to_owned)
        .collect()
}

fn unavailable() -> AppError {
    AppError::capability_unavailable("This action requires a later version of PromptHub Desktop.")
}

/// Both the local owner and a future admitted desktop handler use these domain
/// operations; a receipt contains only data read inside the committed mutation.
fn create(conn: &Connection, input: prompt::PromptCreate) -> Result<Value, AppError> {
    let prompt = prompt::create(conn, input).map_err(|error| {
        AppError::new(
            error.code,
            "PromptHub could not save the prompt. Check the library in PromptHub Desktop.",
        )
    })?;
    Ok(json!({"id": prompt.id, "currentVersion": prompt.current_version, "tags": prompt.tags}))
}

fn dispatch(action: Action) -> Result<Value, AppError> {
    match &action {
        Action::Create {
            title, user_prompt, ..
        } if title.trim().is_empty() || user_prompt.trim().is_empty() => {
            return Err(AppError::validation(
                "A non-empty title and userPrompt are required.",
            ));
        }
        Action::TagsAdd { .. } | Action::TagsSet { .. } => return Err(unavailable()),
        _ => {}
    }
    let base = ownership::helper_base()?;
    let _owner = ownership::try_acquire(&base)?.ok_or_else(|| {
        AppError::capability_unavailable(
            "PromptHub is busy. Try again after the desktop app and helper have exited.",
        )
        .with_details(json!({"reason": "desktopUnavailable"}))
    })?;
    let (db, reader) = offline::inspect(&base)?;
    match action {
        Action::Status {} => Ok(json!({
            "protocolVersion": protocol::VERSION, "helperVersion": env!("CARGO_PKG_VERSION"), "mode": "offline"
        })),
        Action::Create {
            title,
            user_prompt,
            system_prompt,
            tags,
        } => {
            drop(reader);
            create(
                &offline::open_writer(&db)?,
                prompt::PromptCreate {
                    title,
                    user_prompt,
                    system_prompt,
                    tags: Some(normalize_tags(tags)),
                    ..Default::default()
                },
            )
        }
        Action::Search {
            keyword,
            tags,
            limit,
            offset,
        } => reads::search(
            &reader,
            SearchQuery {
                keyword,
                tags,
                limit,
                offset,
                ..Default::default()
            },
        ),
        Action::Get { id } => reads::get(&reader, &id),
        _ => Err(unavailable()),
    }
}

/// Process exactly one request. A lost success receipt for a committed write
/// tells the caller to verify the library before attempting another create.
pub fn run(input: impl Read, mut output: impl Write) -> ExitCode {
    let mut writing = false;
    let result = protocol::read(input).and_then(|action| {
        writing = matches!(action, Action::Create { .. });
        dispatch(action)
    });
    let success = result.is_ok();
    let envelope = CommandResult::from(result);
    if serde_json::to_writer(&mut output, &envelope).is_err() || output.flush().is_err() {
        return if success && writing {
            ExitCode::from(2)
        } else {
            ExitCode::FAILURE
        };
    }
    if success {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
