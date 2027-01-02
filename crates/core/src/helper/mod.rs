//! Versioned, one-request console entry point for the local agent skill.

pub mod ipc;
pub(crate) mod offline;
pub mod protocol;
pub(crate) mod reads;

use std::io::{Read, Write};
use std::process::ExitCode;

use rusqlite::Connection;
use serde_json::{json, Value};

use crate::error::{AppError, CommandResult};
use crate::models::SearchQuery;
use crate::ownership;
use crate::services::{agent_tags, classification, prompt};
use protocol::Action;

/// The receipt contains only data read inside the committed mutation.
fn create(conn: &Connection, input: prompt::PromptCreate) -> Result<Value, AppError> {
    let prompt = prompt::create(conn, input).map_err(|error| {
        AppError::new(
            error.code,
            "PromptHub could not save the prompt. Check the library in PromptHub Desktop.",
        )
    })?;
    Ok(json!(agent_tags::WriteReceipt::from(prompt)))
}

fn status(mode: &str) -> Value {
    json!({"protocolVersion": protocol::VERSION, "helperVersion": crate::identity::VERSION, "mode": mode})
}

fn execute_on_connection(conn: &Connection, action: Action, mode: &str) -> Result<Value, AppError> {
    match action {
        Action::Status {} => Ok(status(mode)),
        Action::Create {
            title,
            user_prompt,
            system_prompt,
            tags,
            agents,
            models,
        } => create(
            conn,
            prompt::PromptCreate {
                title,
                user_prompt,
                system_prompt,
                tags: Some(agent_tags::normalize_tags(&tags)),
                agents: Some(classification::normalize_agents(&agents)),
                models: Some(classification::normalize_models(&models)),
                ..Default::default()
            },
        ),
        Action::TagsAdd { id, tags } => Ok(json!(agent_tags::add(conn, &id, &tags)?)),
        Action::TagsSet {
            id,
            tags,
            expected_version,
        } => Ok(json!(agent_tags::set(conn, &id, &tags, expected_version)?)),
        Action::ClassificationAdd { id, agents, models } => Ok(json!(
            agent_tags::add_classification(conn, &id, agents.as_deref(), models.as_deref())?
        )),
        Action::ClassificationSet {
            id,
            agents,
            models,
            expected_version,
        } => Ok(json!(agent_tags::set_classification(
            conn,
            &id,
            agents.as_deref(),
            models.as_deref(),
            expected_version,
        )?)),
        Action::Search {
            keyword,
            tags,
            agents,
            models,
            unassigned_agents,
            unassigned_models,
            limit,
            offset,
        } => reads::search(
            conn,
            SearchQuery {
                keyword,
                tags,
                agents,
                models,
                unassigned_agents,
                unassigned_models,
                limit,
                offset,
                ..Default::default()
            },
        ),
        Action::Get { id } => reads::get(conn, &id),
    }
}

fn execute_on_desktop(state: &crate::state::AppState, action: Action) -> Result<Value, AppError> {
    let conn = if action.is_mutation() {
        crate::commands::conn(state)?
    } else {
        crate::commands::read_conn(state)?
    };
    execute_on_connection(&conn, action, "online")
}

fn dispatch(action: Action) -> Result<Value, AppError> {
    let base = ownership::app_base(ownership::isolated_base()?)?;
    let root = ownership::RootIdentity::resolve(&base)?;
    let admission = root.admit_helper()?;
    let Some(_owner) = root.try_acquire()? else {
        drop(admission);
        return ipc::forward(&root, action);
    };
    let write = action.is_mutation();
    let (db, reader) = offline::inspect(&base, write)?;
    let conn = if write {
        drop(reader);
        offline::open_writer(&db)?
    } else {
        reader
    };
    execute_on_connection(&conn, action, "offline")
}

/// Process exactly one request. A lost success receipt for a committed write
/// tells the caller to verify the library before attempting another write.
pub fn run(input: impl Read, mut output: impl Write) -> ExitCode {
    let mut writing = false;
    let result = protocol::read(input).and_then(|action| {
        writing = action.is_mutation();
        dispatch(action)
    });
    let success = result.is_ok();
    let unknown = result
        .as_ref()
        .err()
        .and_then(|e| e.details.as_ref())
        .is_some_and(|details| details["reason"] == "outcomeUnknown");
    let envelope = CommandResult::from(result);
    if serde_json::to_writer(&mut output, &envelope).is_err() || output.flush().is_err() {
        return if (success && writing) || unknown {
            ExitCode::from(2)
        } else {
            ExitCode::FAILURE
        };
    }
    if success {
        ExitCode::SUCCESS
    } else if unknown {
        ExitCode::from(2)
    } else {
        ExitCode::FAILURE
    }
}
