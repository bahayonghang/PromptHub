//! v1 validates the entire request before touching the application-data root.

use std::io::Read;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::error::AppError;

pub const VERSION: u64 = 1;

#[derive(Deserialize)]
struct Envelope {
    #[serde(rename = "protocolVersion")]
    version: u64,
    #[serde(flatten)]
    operation: Map<String, Value>,
}

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "action",
    content = "input",
    deny_unknown_fields,
    rename_all_fields = "camelCase"
)]
pub enum Action {
    #[serde(rename = "status")]
    Status {},
    #[serde(rename = "create")]
    Create {
        title: String,
        user_prompt: String,
        system_prompt: Option<String>,
        #[serde(default)]
        tags: Vec<String>,
    },
    #[serde(rename = "search")]
    Search {
        keyword: Option<String>,
        tags: Option<Vec<String>>,
        limit: Option<u32>,
        offset: Option<u32>,
    },
    #[serde(rename = "get")]
    Get { id: String },
    #[serde(rename = "tags.add")]
    TagsAdd { id: String, tags: Vec<String> },
    #[serde(rename = "tags.set")]
    TagsSet {
        id: String,
        tags: Vec<String>,
        expected_version: i64,
    },
}

impl Action {
    pub(super) fn is_mutation(&self) -> bool {
        matches!(
            self,
            Self::Create { .. } | Self::TagsAdd { .. } | Self::TagsSet { .. }
        )
    }
}

pub(super) fn version_mismatch() -> AppError {
    AppError::capability_unavailable("Update PromptHub Desktop and its skill to matching versions.")
        .with_details(json!({"reason": "versionMismatch"}))
}

pub fn read(input: impl Read) -> Result<Action, AppError> {
    // Serde errors may quote user-controlled fields, including prompt bodies.
    let envelope: Envelope = serde_json::from_reader(input).map_err(|_| {
        AppError::validation(
            "Expected one UTF-8 JSON helper request with protocolVersion, action and input.",
        )
    })?;
    if envelope.version != VERSION {
        return Err(version_mismatch());
    }
    if !envelope
        .operation
        .get("input")
        .is_some_and(Value::is_object)
    {
        return Err(AppError::validation("The helper input must be an object."));
    }
    let action = serde_json::from_value(Value::Object(envelope.operation)).map_err(|_| {
        AppError::validation("Unknown action or invalid input fields for protocol v1.")
    })?;
    if let Action::Create {
        title, user_prompt, ..
    } = &action
    {
        if title.trim().is_empty() || user_prompt.trim().is_empty() {
            return Err(AppError::validation(
                "A non-empty title and userPrompt are required.",
            ));
        }
    }
    Ok(action)
}
