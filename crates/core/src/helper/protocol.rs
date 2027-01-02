//! v1 validates the entire request before touching the application-data root.

use std::io::Read;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::error::AppError;
use crate::services::classification;

pub const VERSION: u64 = 1;

fn deserialize_non_null_string_vec<'de, D>(deserializer: D) -> Result<Option<Vec<String>>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Vec::<String>::deserialize(deserializer).map(Some)
}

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
        #[serde(default)]
        agents: Vec<String>,
        #[serde(default)]
        models: Vec<String>,
    },
    #[serde(rename = "search")]
    Search {
        keyword: Option<String>,
        tags: Option<Vec<String>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agents: Option<Vec<String>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        models: Option<Vec<String>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        unassigned_agents: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        unassigned_models: Option<bool>,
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
    #[serde(rename = "classification.add")]
    ClassificationAdd {
        id: String,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "deserialize_non_null_string_vec"
        )]
        agents: Option<Vec<String>>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "deserialize_non_null_string_vec"
        )]
        models: Option<Vec<String>>,
    },
    #[serde(rename = "classification.set")]
    ClassificationSet {
        id: String,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "deserialize_non_null_string_vec"
        )]
        agents: Option<Vec<String>>,
        #[serde(
            default,
            skip_serializing_if = "Option::is_none",
            deserialize_with = "deserialize_non_null_string_vec"
        )]
        models: Option<Vec<String>>,
        expected_version: i64,
    },
}

impl Action {
    pub(super) fn is_mutation(&self) -> bool {
        matches!(
            self,
            Self::Create { .. }
                | Self::TagsAdd { .. }
                | Self::TagsSet { .. }
                | Self::ClassificationAdd { .. }
                | Self::ClassificationSet { .. }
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
    match &action {
        Action::Create {
            title, user_prompt, ..
        } => {
            if title.trim().is_empty() || user_prompt.trim().is_empty() {
                return Err(AppError::validation(
                    "A non-empty title and userPrompt are required.",
                ));
            }
        }
        Action::Search {
            agents,
            models,
            unassigned_agents,
            unassigned_models,
            ..
        } => {
            if *unassigned_agents == Some(true)
                && agents
                    .as_deref()
                    .is_some_and(|values| !classification::normalize_agents(values).is_empty())
            {
                return Err(AppError::validation(
                    "unassignedAgents cannot be combined with specific agents.",
                ));
            }
            if *unassigned_models == Some(true)
                && models
                    .as_deref()
                    .is_some_and(|values| !classification::normalize_models(values).is_empty())
            {
                return Err(AppError::validation(
                    "unassignedModels cannot be combined with specific models.",
                ));
            }
        }
        Action::ClassificationAdd {
            agents: None,
            models: None,
            ..
        }
        | Action::ClassificationSet {
            agents: None,
            models: None,
            ..
        } => {
            return Err(AppError::validation(
                "At least one of agents or models is required.",
            ));
        }
        _ => {}
    }
    Ok(action)
}
