//! Versioned, one-request console entry point for the local agent skill.

mod offline;
pub mod protocol;

use std::io::{Read, Write};
use std::process::ExitCode;

use rusqlite::Connection;
use serde_json::{json, Value};

use crate::error::{AppError, CommandResult};
use crate::ownership;
use crate::services::{agent_tags, prompt};
use protocol::Action;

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
    Ok(json!(agent_tags::WriteReceipt::from(prompt)))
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
        Action::Search { .. } | Action::Get { .. } => return Err(unavailable()),
        _ => {}
    }
    let base = ownership::helper_base()?;
    let _owner = ownership::try_acquire(&base)?.ok_or_else(|| {
        AppError::capability_unavailable(
            "PromptHub is busy. Try again after the desktop app and helper have exited.",
        )
        .with_details(json!({"reason": "desktopUnavailable"}))
    })?;
    let db = offline::inspect(&base)?;
    match action {
        Action::Status {} => Ok(json!({
            "protocolVersion": protocol::VERSION, "helperVersion": env!("CARGO_PKG_VERSION"), "mode": "offline"
        })),
        Action::Create {
            title,
            user_prompt,
            system_prompt,
            tags,
        } => create(
            &offline::open_writer(&db)?,
            prompt::PromptCreate {
                title,
                user_prompt,
                system_prompt,
                tags: Some(agent_tags::normalize_tags(&tags)),
                ..Default::default()
            },
        ),
        Action::TagsAdd { id, tags } => Ok(json!(agent_tags::add(
            &offline::open_writer(&db)?,
            &id,
            &tags
        )?)),
        Action::TagsSet {
            id,
            tags,
            expected_version,
        } => Ok(json!(agent_tags::set(
            &offline::open_writer(&db)?,
            &id,
            &tags,
            expected_version
        )?)),
        Action::Search { .. } | Action::Get { .. } => Err(unavailable()),
    }
}

/// Process exactly one request. A lost success receipt for a committed write
/// tells the caller to verify the library before attempting another write.
pub fn run(input: impl Read, mut output: impl Write) -> ExitCode {
    let mut writing = false;
    let result = protocol::read(input).and_then(|action| {
        writing = matches!(
            action,
            Action::Create { .. } | Action::TagsAdd { .. } | Action::TagsSet { .. }
        );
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
