//! Local prompt execution, deterministic evaluation, caching, and labels.

use std::collections::{BTreeMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;
use std::time::Duration;

use futures_util::StreamExt;
use regex::Regex;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio_util::sync::CancellationToken;

use crate::error::AppError;
use crate::models::*;
use crate::state::EncryptionState;
use crate::storage::mapping::prompt_version_from_row;
use crate::storage::time::{millis_to_iso8601, now_millis};
use crate::storage::DbPool;

// V1 accepted non-finite numeric scores and treated missing regexes as matches.
pub const RUNTIME_VERSION: &str = "evaluation-v2";
const PROVIDER_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_REDIRECTS: usize = 5;

fn db_err(context: &str, error: rusqlite::Error) -> AppError {
    AppError::internal(format!("{context}: {error}"))
}

fn encode<T: serde::Serialize>(value: &T) -> Result<String, AppError> {
    serde_json::to_string(value)
        .map_err(|error| AppError::internal(format!("failed to encode evaluation data: {error}")))
}

fn decode<T: serde::de::DeserializeOwned>(raw: &str) -> rusqlite::Result<T> {
    serde_json::from_str(raw).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(error))
    })
}

fn required_key(encryption: &Mutex<EncryptionState>) -> Result<Vec<u8>, AppError> {
    crate::services::security::unlocked_key(encryption)?.ok_or_else(|| {
        AppError::unauthorized("unlock the library before storing or using provider credentials")
    })
}

fn validate_profile(input: &ExecutionProfileInput) -> Result<(), AppError> {
    if input.name.trim().is_empty() {
        return Err(AppError::validation("profile name is required"));
    }
    if input.model.trim().is_empty() {
        return Err(AppError::validation("profile model is required"));
    }
    if !input.parameters.is_object() {
        return Err(AppError::validation("profile parameters must be an object"));
    }
    match input.provider.as_str() {
        "mock" => Ok(()),
        "openai-compatible" => {
            if input.endpoint.as_deref().unwrap_or("").trim().is_empty() {
                Err(AppError::validation(
                    "openai-compatible profiles require an endpoint",
                ))
            } else {
                Ok(())
            }
        }
        _ => Err(AppError::validation(
            "provider must be mock or openai-compatible",
        )),
    }
}

fn profile_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ExecutionProfileRevision> {
    let parameters: String = row.get("parameters")?;
    let credential: Option<String> = row.get("credential")?;
    Ok(ExecutionProfileRevision {
        id: row.get("id")?,
        profile_id: row.get("profile_id")?,
        revision: row.get("revision")?,
        name: row.get("name")?,
        provider: row.get("provider")?,
        endpoint: row.get("endpoint")?,
        model: row.get("model")?,
        parameters: decode(&parameters)?,
        has_credential: credential.is_some(),
        created_at: millis_to_iso8601(row.get("created_at")?),
    })
}

pub fn create_profile(
    conn: &Connection,
    encryption: &Mutex<EncryptionState>,
    input: ExecutionProfileInput,
) -> Result<ExecutionProfileRevision, AppError> {
    crate::services::security::with_current_key(encryption, |key| {
        append_profile(conn, key, None, input)
    })
}

pub(crate) fn append_profile(
    conn: &Connection,
    key: Option<&[u8]>,
    source: Option<&str>,
    mut input: ExecutionProfileInput,
) -> Result<ExecutionProfileRevision, AppError> {
    validate_profile(&input)?;
    let profile_id = input
        .profile_id
        .take()
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let revision: i64 = conn.query_row(
        "SELECT COALESCE(MAX(revision),0)+1 FROM execution_profile_revisions WHERE profile_id=?1",
        [&profile_id], |row| row.get(0),
    ).map_err(|error| db_err("failed to read profile history", error))?;
    if let Some(id) = source {
        if get_profile(conn, id)?.profile_id != profile_id {
            return Err(AppError::conflict("profile revision changed"));
        }
    }
    // Editing an older revision must not borrow the latest revision's secret.
    // Never transfer a stored credential to a different provider or endpoint.
    let credential: Option<String> = match input.credential.take() {
        Some(secret) if !secret.is_empty() => Some(crate::services::security::encrypt(
            &secret,
            key.ok_or_else(|| AppError::unauthorized("unlock before saving credentials"))?,
        )?),
        Some(_) => None,
        None if revision == 1 => None,
        None => conn
            .query_row(
                "SELECT CASE WHEN provider=?3 AND endpoint IS ?4 THEN credential END
             FROM execution_profile_revisions WHERE profile_id=?1 AND (?2 IS NULL OR id=?2)
             ORDER BY revision DESC LIMIT 1",
                params![profile_id, source, input.provider, input.endpoint],
                |row| row.get(0),
            )
            .map_err(|error| db_err("failed to read profile credential", error))?,
    };
    if credential.is_some() && key.is_none() {
        return Err(AppError::unauthorized("unlock before saving credentials"));
    }
    let id = uuid::Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO execution_profile_revisions (id,profile_id,revision,name,provider,endpoint,model,parameters,credential,created_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
        params![
            id,
            profile_id,
            revision,
            input.name.trim(),
            input.provider,
            input.endpoint.filter(|value| !value.trim().is_empty()),
            input.model.trim(),
            encode(&input.parameters)?,
            credential,
            now_millis(),
        ],
    )
    .map_err(|error| db_err("failed to create execution profile revision", error))?;
    get_profile(conn, &id)
}

/// Removing a never-used profile is all-or-nothing. Never renumber a revision
/// or orphan a history record, even if a run started during confirmation.
pub(crate) fn delete_unused_profile(
    conn: &Connection,
    latest_id: &str,
    unlocked: bool,
) -> Result<(), AppError> {
    let profile = get_profile(conn, latest_id)?;
    let removed = conn.execute(
        "DELETE FROM execution_profile_revisions WHERE profile_id=?1
         AND NOT EXISTS (
            SELECT 1 FROM execution_profile_revisions p WHERE p.profile_id=?1 AND
             (p.revision>?2 OR (NOT ?3 AND p.credential IS NOT NULL)
              OR EXISTS(SELECT 1 FROM prompt_runs r WHERE r.profile_revision_id=p.id)
              OR EXISTS(SELECT 1 FROM evaluation_cells c WHERE c.profile_revision_id=p.id)
              OR EXISTS(SELECT 1 FROM evaluation_runs e, json_each(e.profile_revision_ids) j WHERE j.value=p.id))
         )",
        params![profile.profile_id,profile.revision,unlocked],
    ).map_err(|error| db_err("failed to delete profile", error))?;
    if removed == 0 {
        return Err(AppError::conflict("profile is in use, changed, or locked"));
    }
    Ok(())
}

pub fn list_profiles(conn: &Connection) -> Result<Vec<ExecutionProfileRevision>, AppError> {
    let mut stmt = conn
        .prepare(
            "SELECT * FROM execution_profile_revisions ORDER BY name, profile_id, revision DESC",
        )
        .map_err(|error| db_err("failed to prepare execution profiles", error))?;
    let profiles = stmt
        .query_map([], profile_from_row)
        .map_err(|error| db_err("failed to query execution profiles", error))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|error| db_err("failed to map execution profiles", error))?;
    Ok(profiles)
}

pub fn get_profile(conn: &Connection, id: &str) -> Result<ExecutionProfileRevision, AppError> {
    conn.query_row(
        "SELECT * FROM execution_profile_revisions WHERE id = ?1",
        [id],
        profile_from_row,
    )
    .optional()
    .map_err(|error| db_err("failed to read execution profile", error))?
    .ok_or_else(|| AppError::not_found(format!("execution profile revision `{id}` not found")))
}

#[derive(Clone)]
pub struct ProviderRequest {
    pub provider: String,
    pub endpoint: Option<String>,
    pub model: String,
    pub parameters: Value,
    pub credential: Option<String>,
    pub messages: Vec<PromptMessage>,
}

fn provider_request(
    conn: &Connection,
    encryption: &Mutex<EncryptionState>,
    profile_id: &str,
    messages: Vec<PromptMessage>,
) -> Result<ProviderRequest, AppError> {
    let (provider, endpoint, model, parameters, credential): (
        String,
        Option<String>,
        String,
        String,
        Option<String>,
    ) = conn
        .query_row(
            "SELECT provider,endpoint,model,parameters,credential FROM execution_profile_revisions WHERE id = ?1",
            [profile_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
        )
        .optional()
        .map_err(|error| db_err("failed to read provider profile", error))?
        .ok_or_else(|| AppError::not_found(format!("execution profile revision `{profile_id}` not found")))?;
    let credential = match credential {
        Some(encrypted) => Some(crate::services::security::decrypt(
            &encrypted,
            &required_key(encryption)?,
        )?),
        None => None,
    };
    Ok(ProviderRequest {
        provider,
        endpoint,
        model,
        parameters: serde_json::from_str(&parameters)
            .map_err(|error| AppError::internal(format!("invalid profile parameters: {error}")))?,
        credential,
        messages,
    })
}

fn get_revision(
    conn: &Connection,
    encryption: &Mutex<EncryptionState>,
    id: &str,
) -> Result<PromptVersion, AppError> {
    let revision = conn
        .query_row(
            "SELECT * FROM prompt_versions WHERE id = ?1",
            [id],
            prompt_version_from_row,
        )
        .optional()
        .map_err(|error| db_err("failed to read prompt revision", error))?
        .ok_or_else(|| AppError::not_found(format!("prompt revision `{id}` not found")))?;
    let key = crate::services::security::unlocked_key(encryption)?;
    crate::services::prompt::present_version(revision, key.as_deref())
}

pub fn render_prompt(
    conn: &Connection,
    encryption: &Mutex<EncryptionState>,
    revision_id: &str,
    inputs: &BTreeMap<String, String>,
) -> Result<RenderedPrompt, AppError> {
    let revision = get_revision(conn, encryption, revision_id)?;
    for variable in revision
        .variables
        .iter()
        .filter(|variable| variable.required)
    {
        let value = inputs
            .get(&variable.name)
            .cloned()
            .or_else(|| variable.default_value.clone())
            .unwrap_or_default();
        if value.trim().is_empty() {
            return Err(AppError::validation(format!(
                "required variable `{}` is missing",
                variable.name
            )));
        }
    }
    let values = revision
        .variables
        .iter()
        .filter_map(|variable| {
            inputs
                .get(&variable.name)
                .cloned()
                .or_else(|| variable.default_value.clone())
                .map(|value| (variable.name.clone(), value))
        })
        .collect();
    let source = if revision.messages.is_empty() {
        let mut messages = Vec::new();
        if let Some(system) = revision.system_prompt.filter(|value| !value.is_empty()) {
            messages.push(PromptMessage {
                role: "system".into(),
                content: system,
            });
        }
        messages.push(PromptMessage {
            role: "user".into(),
            content: revision.user_prompt,
        });
        messages
    } else {
        revision.messages
    };
    Ok(RenderedPrompt {
        prompt_revision_id: revision_id.to_string(),
        messages: source
            .into_iter()
            .map(|mut message| {
                message.content =
                    crate::services::prompt::substitute_placeholders(&message.content, &values);
                message
            })
            .collect(),
    })
}

pub fn save_test_set(conn: &Connection, input: TestSetInput) -> Result<TestSet, AppError> {
    if input.name.trim().is_empty() {
        return Err(AppError::validation("test set name is required"));
    }
    if input.cases.len() > 1000 {
        return Err(AppError::validation("test set exceeds 1000 cases"));
    }
    let mut case_ids = HashSet::new();
    for case in &input.cases {
        if let Some(id) = &case.id {
            if id.trim().is_empty() || !case_ids.insert(id) {
                return Err(AppError::validation("invalid or duplicate test case id"));
            }
        }
        if case.name.trim().is_empty() {
            return Err(AppError::validation("test case name is required"));
        }
        if case.inputs.keys().any(|name| name.trim().is_empty()) {
            return Err(AppError::validation(
                "test case input names cannot be blank",
            ));
        }
        if !case.annotations.is_object() {
            return Err(AppError::validation(
                "test case annotations must be an object",
            ));
        }
    }
    let id = input.id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let now = now_millis();
    let tx = conn
        .unchecked_transaction()
        .map_err(|error| db_err("failed to start test set save", error))?;
    let created_at: Option<i64> = tx
        .query_row(
            "SELECT created_at FROM test_sets WHERE id = ?1",
            [&id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| db_err("failed to read test set", error))?;
    tx.execute(
        "INSERT INTO test_sets (id,name,created_at,updated_at) VALUES (?1,?2,?3,?4) ON CONFLICT(id) DO UPDATE SET name=excluded.name,updated_at=excluded.updated_at",
        params![id, input.name.trim(), created_at.unwrap_or(now), now],
    )
    .map_err(|error| db_err("failed to save test set", error))?;
    tx.execute("DELETE FROM test_cases WHERE test_set_id = ?1", [&id])
        .map_err(|error| db_err("failed to replace test cases", error))?;
    for (index, case) in input.cases.into_iter().enumerate() {
        tx.execute(
            "INSERT INTO test_cases (id,test_set_id,name,inputs,expected_output,annotations,sort_order) VALUES (?1,?2,?3,?4,?5,?6,?7)",
            params![
                case.id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
                id,
                case.name.trim(),
                encode(&case.inputs)?,
                case.expected_output,
                encode(&case.annotations)?,
                index as i64,
            ],
        )
        .map_err(|error| db_err("failed to save test case", error))?;
    }
    tx.commit()
        .map_err(|error| db_err("failed to commit test set", error))?;
    get_test_set(conn, &id)
}

fn test_case_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<TestCase> {
    let inputs: String = row.get("inputs")?;
    let annotations: String = row.get("annotations")?;
    Ok(TestCase {
        id: row.get("id")?,
        name: row.get("name")?,
        inputs: decode(&inputs)?,
        expected_output: row.get("expected_output")?,
        annotations: decode(&annotations)?,
        sort_order: row.get("sort_order")?,
    })
}

pub fn get_test_set(conn: &Connection, id: &str) -> Result<TestSet, AppError> {
    let (name, created_at, updated_at): (String, i64, i64) = conn
        .query_row(
            "SELECT name,created_at,updated_at FROM test_sets WHERE id = ?1",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(|error| db_err("failed to read test set", error))?
        .ok_or_else(|| AppError::not_found(format!("test set `{id}` not found")))?;
    let mut stmt = conn
        .prepare("SELECT * FROM test_cases WHERE test_set_id = ?1 ORDER BY sort_order,id")
        .map_err(|error| db_err("failed to prepare test cases", error))?;
    let cases = stmt
        .query_map([id], test_case_from_row)
        .map_err(|error| db_err("failed to query test cases", error))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|error| db_err("failed to map test cases", error))?;
    Ok(TestSet {
        id: id.to_string(),
        name,
        cases,
        created_at: millis_to_iso8601(created_at),
        updated_at: millis_to_iso8601(updated_at),
    })
}

pub fn list_test_sets(conn: &Connection) -> Result<Vec<TestSet>, AppError> {
    let mut stmt = conn
        .prepare("SELECT id FROM test_sets ORDER BY updated_at DESC,id")
        .map_err(|error| db_err("failed to prepare test sets", error))?;
    let ids = stmt
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|error| db_err("failed to query test sets", error))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|error| db_err("failed to map test sets", error))?;
    ids.into_iter().map(|id| get_test_set(conn, &id)).collect()
}

pub fn export_test_set(conn: &Connection, id: &str) -> Result<String, AppError> {
    encode(&get_test_set(conn, id)?)
}

pub fn import_test_set(conn: &Connection, raw: &str) -> Result<TestSet, AppError> {
    let imported: TestSet = serde_json::from_str(raw)
        .map_err(|error| AppError::validation(format!("invalid test set JSON: {error}")))?;
    save_test_set(
        conn,
        TestSetInput {
            id: None,
            name: imported.name,
            cases: imported
                .cases
                .into_iter()
                .map(|case| TestCaseInput {
                    id: None,
                    name: case.name,
                    inputs: case.inputs,
                    expected_output: case.expected_output,
                    annotations: case.annotations,
                })
                .collect(),
        },
    )
}

fn evaluator_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<EvaluatorConfig> {
    let config: String = row.get("config")?;
    Ok(EvaluatorConfig {
        id: row.get("id")?,
        name: row.get("name")?,
        kind: row.get("kind")?,
        config: decode(&config)?,
        created_at: millis_to_iso8601(row.get("created_at")?),
    })
}

fn evaluator_regex(config: &Value) -> Result<Regex, AppError> {
    let pattern = config
        .get("pattern")
        .and_then(Value::as_str)
        .filter(|pattern| !pattern.is_empty())
        .ok_or_else(|| AppError::validation("regex evaluator pattern is required"))?;
    Regex::new(pattern)
        .map_err(|error| AppError::validation(format!("invalid evaluator regex: {error}")))
}

fn numeric_threshold(config: &Value) -> Result<(f64, &str), AppError> {
    let threshold = config
        .get("threshold")
        .and_then(Value::as_f64)
        .ok_or_else(|| AppError::validation("numeric evaluator threshold is required"))?;
    let operator = match config.get("operator").map(Value::as_str) {
        None => "gte",
        Some(Some(op @ ("gt" | "gte" | "lt" | "lte" | "eq"))) => op,
        _ => return Err(AppError::validation("invalid numeric evaluator operator")),
    };
    Ok((threshold, operator))
}

pub fn create_evaluator(
    conn: &Connection,
    input: EvaluatorInput,
) -> Result<EvaluatorConfig, AppError> {
    if input.name.trim().is_empty() {
        return Err(AppError::validation("evaluator name is required"));
    }
    if !input.config.is_object() {
        return Err(AppError::validation("evaluator config must be an object"));
    }
    match input.kind.as_str() {
        "manual" => {}
        "exact" | "contains" => {
            if input.config.get("value").is_some_and(|v| !v.is_string()) {
                return Err(AppError::validation("evaluator value must be a string"));
            }
        }
        "regex" => {
            evaluator_regex(&input.config)?;
        }
        "numeric" => {
            numeric_threshold(&input.config)?;
        }
        _ => return Err(AppError::validation("unsupported evaluator kind")),
    }
    let id = uuid::Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO evaluator_configs (id,name,kind,config,created_at) VALUES (?1,?2,?3,?4,?5)",
        params![
            id,
            input.name.trim(),
            input.kind,
            encode(&input.config)?,
            now_millis()
        ],
    )
    .map_err(|error| db_err("failed to create evaluator", error))?;
    conn.query_row(
        "SELECT * FROM evaluator_configs WHERE id = ?1",
        [&id],
        evaluator_from_row,
    )
    .map_err(|error| db_err("failed to read evaluator", error))
}

pub fn list_evaluators(conn: &Connection) -> Result<Vec<EvaluatorConfig>, AppError> {
    let mut stmt = conn
        .prepare("SELECT * FROM evaluator_configs ORDER BY created_at,id")
        .map_err(|error| db_err("failed to prepare evaluators", error))?;
    let evaluators = stmt
        .query_map([], evaluator_from_row)
        .map_err(|error| db_err("failed to query evaluators", error))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|error| db_err("failed to map evaluators", error))?;
    Ok(evaluators)
}

pub fn evaluate_output(
    evaluator: &EvaluatorConfig,
    output: &str,
    expected: Option<&str>,
) -> Result<EvaluationResult, AppError> {
    let (passed, score, skipped, evidence) = match evaluator.kind.as_str() {
        "manual" => (None, None, true, "Awaiting manual review".to_string()),
        "exact" => {
            let target = evaluator
                .config
                .get("value")
                .and_then(Value::as_str)
                .or(expected);
            match target {
                Some(target) => {
                    let passed = output == target;
                    (
                        Some(passed),
                        Some(if passed { 1.0 } else { 0.0 }),
                        false,
                        format!("Expected exact output `{target}`"),
                    )
                }
                None => (None, None, true, "No expected output configured".into()),
            }
        }
        "contains" => {
            let needle = evaluator
                .config
                .get("value")
                .and_then(Value::as_str)
                .or(expected);
            match needle {
                Some(needle) => {
                    let passed = output.contains(needle);
                    (
                        Some(passed),
                        Some(if passed { 1.0 } else { 0.0 }),
                        false,
                        format!("Expected output to contain `{needle}`"),
                    )
                }
                None => (None, None, true, "No contains value configured".into()),
            }
        }
        "regex" => {
            let pattern = evaluator_regex(&evaluator.config)?;
            let passed = pattern.is_match(output);
            (
                Some(passed),
                Some(if passed { 1.0 } else { 0.0 }),
                false,
                format!("Pattern `{pattern}`"),
            )
        }
        "numeric" => {
            let value = output
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|value| value.is_finite())
                .ok_or_else(|| {
                    AppError::validation("numeric evaluator output must be a finite number")
                })?;
            let (threshold, operator) = numeric_threshold(&evaluator.config)?;
            let passed = match operator {
                "gt" => value > threshold,
                "gte" => value >= threshold,
                "lt" => value < threshold,
                "lte" => value <= threshold,
                "eq" => (value - threshold).abs() < f64::EPSILON,
                _ => return Err(AppError::validation("invalid numeric evaluator operator")),
            };
            (
                Some(passed),
                Some(value),
                false,
                format!("Observed {value}; required {operator} {threshold}"),
            )
        }
        _ => return Err(AppError::validation("unsupported evaluator kind")),
    };
    Ok(EvaluationResult {
        evaluator_id: evaluator.id.clone(),
        kind: evaluator.kind.clone(),
        passed,
        score,
        skipped,
        evidence,
    })
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProviderOutput {
    pub content: String,
    pub usage: Option<Value>,
}

/// A host enqueues events synchronously, in call order. Chunk publication is
/// serialized with revocation: never re-enter the encryption mutex or wait for
/// a consumer here. Terminal and progress events carry no generated content.
pub trait EvaluationEventSink: Send + Sync {
    fn emit_run_chunk(&self, run_id: &str, chunk: &str);
    fn emit_run_terminal(&self, run_id: &str, status: &str);
    fn emit_matrix_progress(
        &self,
        evaluation_run_id: &str,
        completed: i64,
        total: i64,
        cell_id: &str,
    );
}

pub trait ProviderAdapter: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: ProviderRequest,
        cancel: &'a CancellationToken,
        run_id: &'a str,
        sink: &'a dyn EvaluationEventSink,
    ) -> Pin<Box<dyn Future<Output = Result<ProviderOutput, AppError>> + Send + 'a>>;
}

pub struct DefaultProviderAdapter;

impl ProviderAdapter for DefaultProviderAdapter {
    fn execute<'a>(
        &'a self,
        request: ProviderRequest,
        cancel: &'a CancellationToken,
        run_id: &'a str,
        sink: &'a dyn EvaluationEventSink,
    ) -> Pin<Box<dyn Future<Output = Result<ProviderOutput, AppError>> + Send + 'a>> {
        Box::pin(async move {
            match request.provider.as_str() {
                "mock" => execute_mock(request, cancel, run_id, sink).await,
                "openai-compatible" => execute_openai(request, cancel, run_id, sink, false).await,
                _ => Err(AppError::validation("unsupported provider adapter")),
            }
        })
    }
}

/// Cancellation is signaled by the token. Adapters return an empty output
/// instead of `AppError::internal("request cancelled")`; [`execute_run`] maps
/// the token to persisted `cancelled` status.
fn cancelled_provider_output() -> ProviderOutput {
    ProviderOutput {
        content: String::new(),
        usage: None,
    }
}

async fn execute_mock(
    request: ProviderRequest,
    cancel: &CancellationToken,
    run_id: &str,
    sink: &dyn EvaluationEventSink,
) -> Result<ProviderOutput, AppError> {
    if cancel.is_cancelled() {
        return Ok(cancelled_provider_output());
    }
    let content = request
        .parameters
        .get("response")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| {
            request
                .messages
                .iter()
                .rev()
                .find(|message| message.role == "user")
                .map(|message| message.content.clone())
                .unwrap_or_default()
        });
    let midpoint = content.len() / 2;
    let midpoint = content
        .char_indices()
        .map(|(index, _)| index)
        .find(|index| *index >= midpoint)
        .unwrap_or(content.len());
    // Optional pacing for the offline provider, including keyboard cancellation.
    let delay = request
        .parameters
        .get("delayMs")
        .and_then(Value::as_u64)
        .unwrap_or(0)
        .min(5000);
    for chunk in [&content[..midpoint], &content[midpoint..]] {
        if cancel.is_cancelled() {
            return Ok(cancelled_provider_output());
        }
        if !chunk.is_empty() {
            sink.emit_run_chunk(run_id, chunk);
            if delay > 0 {
                tokio::select! {
                    _ = cancel.cancelled() => return Ok(cancelled_provider_output()),
                    _ = tokio::time::sleep(Duration::from_millis(delay)) => {}
                }
            }
        }
    }
    Ok(ProviderOutput {
        content,
        usage: Some(json!({ "source": "mock" })),
    })
}

fn process_openai_stream_line(
    line: &str,
    content: &mut String,
    usage: &mut Option<Value>,
    run_id: &str,
    sink: &dyn EvaluationEventSink,
) -> Result<bool, AppError> {
    let Some(data) = line.trim().strip_prefix("data:") else {
        return Ok(false);
    };
    let data = data.trim();
    if data == "[DONE]" || data.is_empty() {
        return Ok(data == "[DONE]");
    }
    let value: Value = serde_json::from_str(data)
        .map_err(|error| AppError::network(format!("invalid provider stream event: {error}")))?;
    if let Some(chunk) = value
        .pointer("/choices/0/delta/content")
        .and_then(Value::as_str)
    {
        content.push_str(chunk);
        sink.emit_run_chunk(run_id, chunk);
    }
    if value.get("usage").is_some_and(|value| !value.is_null()) {
        *usage = value.get("usage").cloned();
    }
    Ok(false)
}

async fn execute_openai(
    request: ProviderRequest,
    cancel: &CancellationToken,
    run_id: &str,
    sink: &dyn EvaluationEventSink,
    allow_private_network: bool,
) -> Result<ProviderOutput, AppError> {
    let mut body = request.parameters.as_object().cloned().unwrap_or_default();
    body.insert("model".into(), Value::String(request.model));
    body.insert(
        "messages".into(),
        serde_json::to_value(&request.messages)
            .map_err(|error| AppError::internal(format!("failed to encode messages: {error}")))?,
    );
    body.insert("stream".into(), Value::Bool(true));
    let body = serde_json::to_string(&body)
        .map_err(|error| AppError::internal(format!("failed to encode provider body: {error}")))?;
    let mut current = request
        .endpoint
        .ok_or_else(|| AppError::validation("provider endpoint is required"))?;
    let mut forward_authorization = true;

    for _ in 0..=MAX_REDIRECTS {
        let (url, client) = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Ok(cancelled_provider_output()),
            result = crate::services::network_safety::prepare_public_url(
                &current, PROVIDER_TIMEOUT, allow_private_network,
            ) => result?,
        };
        let mut builder = client
            .post(url.clone())
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .header(reqwest::header::ACCEPT, "text/event-stream")
            .body(body.clone());
        if forward_authorization {
            if let Some(credential) = request.credential.as_deref() {
                builder = builder.bearer_auth(credential);
            }
        }
        let response = tokio::select! {
            _ = cancel.cancelled() => return Ok(cancelled_provider_output()),
            result = builder.send() => result.map_err(|error| {
                if error.is_timeout() {
                    AppError::timeout("provider request timed out")
                } else {
                    AppError::network(format!("provider request failed: {error}"))
                }
            })?,
        };
        if response.status().is_redirection() {
            let location = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|value| value.to_str().ok())
                .ok_or_else(|| AppError::network("provider redirect omitted Location"))?;
            let next = url.join(location).map_err(|error| {
                AppError::network(format!("invalid provider redirect: {error}"))
            })?;
            forward_authorization = forward_authorization
                && crate::services::network_safety::same_http_origin(&url, &next);
            current = next.to_string();
            continue;
        }
        if !response.status().is_success() {
            return Err(AppError::network(format!(
                "provider returned HTTP {}",
                response.status().as_u16()
            )));
        }

        let mut bytes = Vec::new();
        let mut parsed = 0;
        let mut content = String::new();
        let mut usage = None;
        let mut stream = response.bytes_stream();
        while let Some(chunk) = tokio::select! {
            _ = cancel.cancelled() => return Ok(cancelled_provider_output()),
            chunk = stream.next() => chunk,
        } {
            let chunk = chunk.map_err(|error| {
                AppError::network(format!("failed to read provider stream: {error}"))
            })?;
            bytes.extend_from_slice(&chunk);
            while let Some(line_end) = bytes[parsed..].iter().position(|byte| *byte == b'\n') {
                let line_end = parsed + line_end;
                let line = std::str::from_utf8(&bytes[parsed..line_end])
                    .map_err(|_| AppError::network("provider returned invalid UTF-8"))?;
                if process_openai_stream_line(line, &mut content, &mut usage, run_id, sink)? {
                    if content.is_empty() {
                        return Err(AppError::network(
                            "provider response omitted message content",
                        ));
                    }
                    return Ok(ProviderOutput { content, usage });
                }
                parsed = line_end + 1;
            }
            // Until the first delta this may still be an ordinary JSON response.
            // Afterwards retain only the incomplete line, including split UTF-8.
            if !content.is_empty() && parsed != 0 {
                bytes.drain(..parsed);
                parsed = 0;
            }
        }
        if parsed < bytes.len() {
            let line = std::str::from_utf8(&bytes[parsed..])
                .map_err(|_| AppError::network("provider returned invalid UTF-8"))?;
            process_openai_stream_line(line, &mut content, &mut usage, run_id, sink)?;
        }
        if content.is_empty() {
            let value: Value = serde_json::from_slice(&bytes).map_err(|error| {
                AppError::network(format!("invalid provider response: {error}"))
            })?;
            content = value
                .pointer("/choices/0/message/content")
                .and_then(Value::as_str)
                .ok_or_else(|| AppError::network("provider response omitted message content"))?
                .to_string();
            usage = value.get("usage").cloned();
            sink.emit_run_chunk(run_id, &content);
        }
        return Ok(ProviderOutput { content, usage });
    }
    Err(AppError::network("too many provider redirects"))
}

struct RawPromptRun {
    id: String,
    prompt_revision_id: String,
    profile_revision_id: String,
    test_case_id: Option<String>,
    inputs: String,
    rendered_messages: String,
    output: Option<String>,
    status: String,
    error: Option<String>,
    started_at: i64,
    completed_at: Option<i64>,
    duration_ms: Option<i64>,
    usage: Option<String>,
    cache_key: Option<String>,
}

fn raw_run_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<RawPromptRun> {
    Ok(RawPromptRun {
        id: row.get("id")?,
        prompt_revision_id: row.get("prompt_revision_id")?,
        profile_revision_id: row.get("profile_revision_id")?,
        test_case_id: row.get("test_case_id")?,
        inputs: row.get("inputs")?,
        rendered_messages: row.get("rendered_messages")?,
        output: row.get("output")?,
        status: row.get("status")?,
        error: row.get("error")?,
        started_at: row.get("started_at")?,
        completed_at: row.get("completed_at")?,
        duration_ms: row.get("duration_ms")?,
        usage: row.get("usage")?,
        cache_key: row.get("cache_key")?,
    })
}

fn reveal_text(raw: &str, key: Option<&[u8]>) -> Result<Option<String>, AppError> {
    if crate::services::security::is_encrypted_value(raw) {
        match key {
            Some(key) => Ok(Some(crate::services::security::decrypt(raw, key)?)),
            None => Ok(None),
        }
    } else {
        Ok(Some(raw.to_string()))
    }
}

fn reveal_json<T>(raw: &str, key: Option<&[u8]>) -> Result<T, AppError>
where
    T: Default + serde::de::DeserializeOwned,
{
    match reveal_text(raw, key)? {
        Some(plain) => serde_json::from_str(&plain)
            .map_err(|error| AppError::internal(format!("failed to decode prompt run: {error}"))),
        None => Ok(T::default()),
    }
}

fn present_run(raw: RawPromptRun, key: Option<&[u8]>) -> Result<PromptRun, AppError> {
    let output = match raw.output.as_deref() {
        Some(value) => reveal_text(value, key)?,
        None => None,
    };
    Ok(PromptRun {
        id: raw.id,
        prompt_revision_id: raw.prompt_revision_id,
        profile_revision_id: raw.profile_revision_id,
        test_case_id: raw.test_case_id,
        inputs: reveal_json(&raw.inputs, key)?,
        rendered_messages: reveal_json(&raw.rendered_messages, key)?,
        output,
        status: raw.status,
        error: raw.error,
        started_at: millis_to_iso8601(raw.started_at),
        completed_at: raw.completed_at.map(millis_to_iso8601),
        duration_ms: raw.duration_ms,
        usage: raw
            .usage
            .map(|raw| decode(&raw))
            .transpose()
            .map_err(|error| db_err("failed to decode prompt run usage", error))?,
        cache_key: raw.cache_key,
    })
}

fn maybe_seal(value: String, key: Option<&[u8]>) -> Result<String, AppError> {
    match key {
        Some(key) => crate::services::security::encrypt(&value, key),
        None => Ok(value),
    }
}

fn pool_conn(
    pool: &DbPool,
) -> Result<r2d2::PooledConnection<r2d2_sqlite::SqliteConnectionManager>, AppError> {
    pool.get()
        .map_err(|error| AppError::io(format!("failed to acquire database connection: {error}")))
}

fn revision_is_private(conn: &Connection, id: &str) -> Result<bool, AppError> {
    conn.query_row(
        "SELECT is_private FROM prompt_versions WHERE id = ?1",
        [id],
        |row| row.get(0),
    )
    .optional()
    .map_err(|error| db_err("failed to read prompt revision privacy", error))?
    .ok_or_else(|| AppError::not_found(format!("prompt revision `{id}` not found")))
}

pub fn get_run(
    conn: &Connection,
    encryption: &Mutex<EncryptionState>,
    id: &str,
) -> Result<PromptRun, AppError> {
    let raw = conn
        .query_row(
            "SELECT * FROM prompt_runs WHERE id = ?1",
            [id],
            raw_run_from_row,
        )
        .optional()
        .map_err(|error| db_err("failed to read prompt run", error))?
        .ok_or_else(|| AppError::not_found(format!("prompt run `{id}` not found")))?;
    let key = crate::services::security::unlocked_key(encryption)?;
    present_run(raw, key.as_deref())
}

pub fn list_runs(
    conn: &Connection,
    encryption: &Mutex<EncryptionState>,
) -> Result<Vec<PromptRun>, AppError> {
    let mut stmt = conn
        .prepare("SELECT * FROM prompt_runs ORDER BY started_at DESC,id DESC LIMIT 500")
        .map_err(|error| db_err("failed to prepare prompt runs", error))?;
    let raw_runs = stmt
        .query_map([], raw_run_from_row)
        .map_err(|error| db_err("failed to query prompt runs", error))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|error| db_err("failed to map prompt runs", error))?;
    let key = crate::services::security::unlocked_key(encryption)?;
    raw_runs
        .into_iter()
        .map(|raw| present_run(raw, key.as_deref()))
        .collect()
}

#[derive(Clone, PartialEq)]
pub struct RunSummary {
    pub id: String,
    pub version: i64,
    pub profile_revision_id: String,
    pub started_at: String,
    pub status: String,
}

/// Listing history should never load the library's inputs, messages or outputs.
pub(crate) fn prompt_history(
    conn: &Connection,
    prompt: &str,
    offset: u32,
    limit: u32,
) -> Result<Vec<RunSummary>, AppError> {
    let mut stmt = conn
        .prepare(
            "SELECT r.id,v.version,r.profile_revision_id,r.started_at,r.status
         FROM prompt_runs r JOIN prompt_versions v ON v.id=r.prompt_revision_id
         WHERE v.prompt_id=?1 ORDER BY r.started_at DESC,r.id DESC LIMIT ?2 OFFSET ?3",
        )
        .map_err(|error| db_err("failed to prepare prompt history", error))?;
    let records = stmt
        .query_map(params![prompt, limit, offset], |row| {
            Ok(RunSummary {
                id: row.get(0)?,
                version: row.get(1)?,
                profile_revision_id: row.get(2)?,
                started_at: millis_to_iso8601(row.get(3)?),
                status: row.get(4)?,
            })
        })
        .map_err(|error| db_err("failed to read prompt history", error))?;
    records
        .collect::<rusqlite::Result<_>>()
        .map_err(|error| db_err("failed to map prompt history", error))
}

pub async fn execute_run(
    pool: &DbPool,
    encryption: &Mutex<EncryptionState>,
    adapter: &dyn ProviderAdapter,
    input: PromptRunInput,
    cache_key: Option<String>,
    cancel: &CancellationToken,
    sink: &dyn EvaluationEventSink,
) -> Result<PromptRun, AppError> {
    let run_id = uuid::Uuid::new_v4().to_string();
    let started = now_millis();
    let (rendered, request, is_private) = {
        let conn = pool_conn(pool)?;
        let is_private = revision_is_private(&conn, &input.prompt_revision_id)?;
        if is_private {
            required_key(encryption)?;
        }
        let rendered = render_prompt(&conn, encryption, &input.prompt_revision_id, &input.inputs)?;
        let request = provider_request(
            &conn,
            encryption,
            &input.profile_revision_id,
            rendered.messages.clone(),
        )?;
        (rendered, request, is_private)
    };
    if request.provider == "openai-compatible" {
        if let Some(endpoint) = request.endpoint.as_deref() {
            crate::services::network_safety::prepare_public_url(endpoint, PROVIDER_TIMEOUT, false)
                .await?;
        }
    }
    {
        let conn = pool_conn(pool)?;
        let write = |key: Option<&[u8]>| -> Result<(), AppError> {
            let inserted = conn.execute(
                "INSERT INTO prompt_runs (id,prompt_revision_id,profile_revision_id,test_case_id,inputs,rendered_messages,status,started_at,cache_key)
                 SELECT ?1,?2,?3,?4,?5,?6,'running',?7,?8 WHERE EXISTS(SELECT 1 FROM execution_profile_revisions WHERE id=?3)",
                params![
                    run_id,
                    input.prompt_revision_id,
                    input.profile_revision_id,
                    input.test_case_id,
                    maybe_seal(encode(&input.inputs)?, key)?,
                    maybe_seal(encode(&rendered.messages)?, key)?,
                    started,
                    cache_key,
                ],
            )
            .map_err(|error| db_err("failed to create prompt run", error))?;
            if inserted == 0 {
                return Err(AppError::conflict("execution profile was removed"));
            }
            Ok(())
        };
        if is_private {
            crate::services::security::with_current_key(encryption, |key| {
                write(Some(key.ok_or_else(|| {
                    AppError::unauthorized(
                        "unlock the library before storing or using provider credentials",
                    )
                })?))
            })?;
        } else {
            write(None)?;
        }
    }
    let result = adapter.execute(request, cancel, &run_id, sink).await;
    let completed = now_millis();
    let (status, output, error, usage) = match result {
        Ok(output) if !cancel.is_cancelled() => (
            "success",
            Some(output.content),
            None,
            output.usage.map(|usage| encode(&usage)).transpose()?,
        ),
        _ if cancel.is_cancelled() => ("cancelled", None, None, None),
        Err(error) => ("error", None, Some(error.message), None),
        Ok(_) => ("cancelled", None, None, None),
    };
    let conn = pool_conn(pool)?;
    if is_private {
        let completed_run = crate::services::security::with_current_key(encryption, |key| {
            let Some(key) = key else {
                conn.execute(
                    "UPDATE prompt_runs SET output=NULL,status='error',error=?1,completed_at=?2,duration_ms=?3,usage=NULL WHERE id=?4",
                    params![
                        "unlock the library before storing evaluation results",
                        completed,
                        completed - started,
                        run_id,
                    ],
                )
                .map_err(|error| db_err("failed to complete prompt run", error))?;
                return Ok(None);
            };
            let stored_output = match output {
                Some(text) => Some(crate::services::security::encrypt(&text, key)?),
                None => None,
            };
            conn.execute(
                "UPDATE prompt_runs SET output=?1,status=?2,error=?3,completed_at=?4,duration_ms=?5,usage=?6 WHERE id=?7",
                params![stored_output, status, error, completed, completed - started, usage, run_id],
            )
            .map_err(|error| db_err("failed to complete prompt run", error))?;
            let raw = conn
                .query_row(
                    "SELECT * FROM prompt_runs WHERE id = ?1",
                    [&run_id],
                    raw_run_from_row,
                )
                .map_err(|error| db_err("failed to read prompt run", error))?;
            Ok(Some(present_run(raw, Some(key))?))
        })?;
        if let Some(run) = completed_run {
            sink.emit_run_terminal(&run_id, status);
            return Ok(run);
        }
        sink.emit_run_terminal(&run_id, "error");
        return Err(AppError::locked(
            "unlock the library before storing evaluation results",
        ));
    }
    conn.execute(
        "UPDATE prompt_runs SET output=?1,status=?2,error=?3,completed_at=?4,duration_ms=?5,usage=?6 WHERE id=?7",
        params![output, status, error, completed, completed - started, usage, run_id],
    )
    .map_err(|error| db_err("failed to complete prompt run", error))?;
    sink.emit_run_terminal(&run_id, status);
    get_run(&conn, encryption, &run_id)
}

fn evaluator_by_id(conn: &Connection, id: &str) -> Result<EvaluatorConfig, AppError> {
    conn.query_row(
        "SELECT * FROM evaluator_configs WHERE id = ?1",
        [id],
        evaluator_from_row,
    )
    .optional()
    .map_err(|error| db_err("failed to read evaluator", error))?
    .ok_or_else(|| AppError::not_found(format!("evaluator `{id}` not found")))
}

/// Marks leftover `running` prompt runs, evaluation cells, and evaluation runs
/// as `error` after an unexpected process exit.
pub fn finalize_interrupted_runs(conn: &Connection) -> Result<(), AppError> {
    let now = now_millis();
    let tx = conn
        .unchecked_transaction()
        .map_err(|error| db_err("failed to start interrupted-run finalization", error))?;
    tx.execute(
        "UPDATE prompt_runs
         SET status = 'error',
             error = 'interrupted by application restart',
             completed_at = ?1,
             duration_ms = COALESCE(duration_ms, ?1 - started_at)
         WHERE status = 'running'",
        [now],
    )
    .map_err(|error| db_err("failed to finalize interrupted prompt runs", error))?;
    tx.execute(
        "UPDATE evaluation_cells
         SET status = 'error',
             error = 'interrupted by application restart'
         WHERE status = 'running'",
        [],
    )
    .map_err(|error| db_err("failed to finalize interrupted evaluation cells", error))?;
    tx.execute(
        "UPDATE evaluation_runs
         SET status = 'error',
             completed_at = COALESCE(completed_at, ?1)
         WHERE status = 'running'",
        [now],
    )
    .map_err(|error| db_err("failed to finalize interrupted evaluation runs", error))?;
    tx.commit()
        .map_err(|error| db_err("failed to commit interrupted-run finalization", error))?;
    Ok(())
}

fn cache_key(
    revision_id: &str,
    profile_id: &str,
    case: &TestCase,
    evaluators: &[EvaluatorConfig],
) -> Result<String, AppError> {
    let canonical = json!({
        "promptRevisionId": revision_id,
        "profileRevisionId": profile_id,
        "inputs": case.inputs,
        "expectedOutput": case.expected_output,
        "evaluators": evaluators,
        "runtimeVersion": RUNTIME_VERSION,
    });
    let digest = Sha256::digest(encode(&canonical)?.as_bytes());
    Ok(format!("{digest:x}"))
}

fn evaluation_run_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<EvaluationRun> {
    let revisions: String = row.get("prompt_revision_ids")?;
    let profiles: String = row.get("profile_revision_ids")?;
    let evaluators: String = row.get("evaluator_ids")?;
    Ok(EvaluationRun {
        id: row.get("id")?,
        test_set_id: row.get("test_set_id")?,
        prompt_revision_ids: decode(&revisions)?,
        profile_revision_ids: decode(&profiles)?,
        evaluator_ids: decode(&evaluators)?,
        status: row.get("status")?,
        total_cells: row.get("total_cells")?,
        completed_cells: row.get("completed_cells")?,
        failed_cells: row.get("failed_cells")?,
        started_at: millis_to_iso8601(row.get("started_at")?),
        completed_at: row
            .get::<_, Option<i64>>("completed_at")?
            .map(millis_to_iso8601),
        runtime_version: row.get("runtime_version")?,
    })
}

fn evaluation_cell_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<EvaluationCell> {
    let results: String = row.get("results")?;
    Ok(EvaluationCell {
        id: row.get("id")?,
        evaluation_run_id: row.get("evaluation_run_id")?,
        prompt_revision_id: row.get("prompt_revision_id")?,
        profile_revision_id: row.get("profile_revision_id")?,
        test_case_id: row.get("test_case_id")?,
        prompt_run_id: row.get("prompt_run_id")?,
        status: row.get("status")?,
        cache_hit: row.get("cache_hit")?,
        results: decode(&results)?,
        error: row.get("error")?,
        cache_key: row.get("cache_key")?,
        sort_order: row.get("sort_order")?,
    })
}

fn evaluation_run_by_id(conn: &Connection, id: &str) -> Result<EvaluationRun, AppError> {
    conn.query_row(
        "SELECT * FROM evaluation_runs WHERE id = ?1",
        [id],
        evaluation_run_from_row,
    )
    .optional()
    .map_err(|error| db_err("failed to read evaluation run", error))?
    .ok_or_else(|| AppError::not_found(format!("evaluation run `{id}` not found")))
}

pub fn get_evaluation_run(conn: &Connection, id: &str) -> Result<EvaluationRunDetail, AppError> {
    let tx = conn
        .unchecked_transaction()
        .map_err(|error| db_err("failed to start matrix read", error))?;
    let run = evaluation_run_by_id(&tx, id)?;
    let mut stmt = tx
        .prepare(
            "SELECT c.* FROM evaluation_cells c
             LEFT JOIN prompt_runs p ON p.id=c.prompt_run_id AND p.status='success'
                 AND p.prompt_revision_id=c.prompt_revision_id AND p.profile_revision_id=c.profile_revision_id
             WHERE c.evaluation_run_id=?1 AND (c.status!='success' OR p.id IS NOT NULL)
             ORDER BY c.sort_order,c.id",
        )
        .map_err(|error| db_err("failed to prepare evaluation cells", error))?;
    let cells = stmt
        .query_map([id], evaluation_cell_from_row)
        .map_err(|error| db_err("failed to query evaluation cells", error))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|error| db_err("failed to map evaluation cells", error))?;
    if cells.len() as i64 != run.total_cells
        || cells
            .iter()
            .any(|cell| !run.prompt_revision_ids.contains(&cell.prompt_revision_id))
    {
        return Err(AppError::not_found("evaluation evidence is unavailable"));
    }
    Ok(EvaluationRunDetail { run, cells })
}

pub fn list_evaluation_runs(conn: &Connection) -> Result<Vec<EvaluationRun>, AppError> {
    let mut stmt = conn
        .prepare("SELECT * FROM evaluation_runs ORDER BY started_at DESC,id DESC LIMIT 100")
        .map_err(|error| db_err("failed to prepare evaluation runs", error))?;
    let runs = stmt
        .query_map([], evaluation_run_from_row)
        .map_err(|error| db_err("failed to query evaluation runs", error))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|error| db_err("failed to map evaluation runs", error))?;
    Ok(runs)
}

fn commit_matrix_step(
    tx: rusqlite::Transaction<'_>,
    id: &str,
    status: &str,
    completed: i64,
    failed: i64,
) -> Result<(), AppError> {
    if status == "cancelled" {
        tx.execute(
            "UPDATE evaluation_cells SET status='cancelled' WHERE evaluation_run_id=?1 AND status IN ('pending','running')",
            [id],
        )
        .map_err(|error| db_err("failed to cancel evaluation cells", error))?;
    }
    tx.execute(
        "UPDATE evaluation_runs SET status=?1,completed_at=?2,completed_cells=?3,failed_cells=?4 WHERE id=?5",
        params![status, (status != "running").then(now_millis), completed, failed, id],
    )
    .map_err(|error| db_err("failed to update evaluation progress", error))?;
    tx.commit()
        .map_err(|error| db_err("failed to commit evaluation progress", error))
}

// Cache hits bypass execute_run. Check revision access before creating a
// matrix or disclosing its evidence, even when no provider will be called.
pub(crate) fn authorize_matrix(
    conn: &Connection,
    revisions: &[String],
    unlocked: bool,
) -> Result<bool, AppError> {
    let mut private = false;
    for id in revisions {
        private |= revision_is_private(conn, id)?;
        if private && !unlocked {
            return Err(AppError::unauthorized(
                "unlock the library to access private evaluations",
            ));
        }
    }
    Ok(private)
}

pub async fn run_matrix(
    pool: &DbPool,
    encryption: &Mutex<EncryptionState>,
    adapter: &dyn ProviderAdapter,
    input: EvaluationMatrixInput,
    cancel: &CancellationToken,
    sink: &dyn EvaluationEventSink,
) -> Result<EvaluationRunDetail, AppError> {
    if input.prompt_revision_ids.is_empty()
        || input.profile_revision_ids.is_empty()
        || input.evaluator_ids.is_empty()
    {
        return Err(AppError::validation(
            "matrix requires prompt revisions, profiles, and evaluators",
        ));
    }
    let (test_set, evaluators) = {
        let conn = pool_conn(pool)?;
        let test_set = get_test_set(&conn, &input.test_set_id)?;
        if test_set.cases.is_empty() {
            return Err(AppError::validation("matrix test set has no cases"));
        }
        let evaluators = input
            .evaluator_ids
            .iter()
            .map(|id| evaluator_by_id(&conn, id))
            .collect::<Result<Vec<_>, _>>()?;
        let unlocked = crate::logging::lock_mutex(encryption, "encryption state")?.is_unlocked();
        authorize_matrix(&conn, &input.prompt_revision_ids, unlocked)?;
        (test_set, evaluators)
    };
    let total = (input.prompt_revision_ids.len()
        * input.profile_revision_ids.len()
        * test_set.cases.len()) as i64;
    let evaluation_run_id = uuid::Uuid::new_v4().to_string();
    let cells = {
        let conn = pool_conn(pool)?;
        let tx = conn
            .unchecked_transaction()
            .map_err(|error| db_err("failed to start evaluation matrix", error))?;
        for profile in &input.profile_revision_ids {
            get_profile(&tx, profile)?;
        }
        tx.execute(
            "INSERT INTO evaluation_runs (id,test_set_id,prompt_revision_ids,profile_revision_ids,evaluator_ids,status,total_cells,started_at,runtime_version) VALUES (?1,?2,?3,?4,?5,'running',?6,?7,?8)",
            params![
                evaluation_run_id,
                input.test_set_id,
                encode(&input.prompt_revision_ids)?,
                encode(&input.profile_revision_ids)?,
                encode(&input.evaluator_ids)?,
                total,
                now_millis(),
                RUNTIME_VERSION,
            ],
        )
        .map_err(|error| db_err("failed to create evaluation run", error))?;
        let mut cells = Vec::with_capacity(total as usize);
        for revision in &input.prompt_revision_ids {
            for profile in &input.profile_revision_ids {
                for case in &test_set.cases {
                    let cell_id = uuid::Uuid::new_v4().to_string();
                    let key = cache_key(revision, profile, case, &evaluators)?;
                    tx.execute(
                        "INSERT INTO evaluation_cells (id,evaluation_run_id,prompt_revision_id,profile_revision_id,test_case_id,status,cache_key,sort_order) VALUES (?1,?2,?3,?4,?5,'pending',?6,?7)",
                        params![
                            cell_id,
                            evaluation_run_id,
                            revision,
                            profile,
                            case.id,
                            key,
                            cells.len() as i64,
                        ],
                    )
                    .map_err(|error| db_err("failed to create evaluation cell", error))?;
                    cells.push((cell_id, revision, profile, case, key));
                }
            }
        }
        tx.commit()
            .map_err(|error| db_err("failed to commit evaluation matrix", error))?;
        cells
    };

    let mut failed = 0_i64;
    for (index, (cell_id, revision, profile, case, key)) in cells.into_iter().enumerate() {
        let cached = {
            let conn = pool_conn(pool)?;
            if cancel.is_cancelled() {
                let tx = conn
                    .unchecked_transaction()
                    .map_err(|error| db_err("failed to start evaluation cancellation", error))?;
                commit_matrix_step(tx, &evaluation_run_id, "cancelled", index as i64, failed)?;
                break;
            }
            conn.execute(
                "UPDATE evaluation_cells SET status='running' WHERE id=?1",
                [&cell_id],
            )
            .map_err(|error| db_err("failed to start evaluation cell", error))?;
            conn.query_row(
                "SELECT c.prompt_run_id,c.results
                 FROM evaluation_cells c
                 JOIN evaluation_runs m ON m.id=c.evaluation_run_id
                 JOIN prompt_runs p ON p.id=c.prompt_run_id
                 WHERE c.cache_key=?1 AND c.status='success' AND m.runtime_version=?2
                   AND p.status='success' AND p.cache_key=c.cache_key
                 ORDER BY c.rowid DESC LIMIT 1",
                params![key, RUNTIME_VERSION],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
            .optional()
            .map_err(|error| db_err("failed to read evaluation cache", error))?
        };
        let cache_hit = cached.is_some();
        let (prompt_run_id, status, results, error, failed_cell) =
            if let Some((prompt_run_id, results)) = cached {
                let mut cached_results: Vec<EvaluationResult> = serde_json::from_str(&results)
                    .map_err(|error| {
                        AppError::internal(format!("invalid cached results: {error}"))
                    })?;
                // A judgment belongs to one cell, not to the reused provider output.
                // Older clients could also append unrelated reviews after the configured slots.
                let mut changed = cached_results.len() > evaluators.len();
                cached_results.truncate(evaluators.len());
                for (result, evaluator) in cached_results.iter_mut().zip(&evaluators) {
                    if evaluator.kind == "manual" && !result.skipped {
                        *result = evaluate_output(evaluator, "", None)?;
                        changed = true;
                    }
                }
                let results = if changed {
                    encode(&cached_results)?
                } else {
                    results
                };
                let failed = cached_results
                    .iter()
                    .any(|result| result.passed == Some(false));
                (
                    Some(prompt_run_id),
                    "success".to_string(),
                    results,
                    None,
                    failed,
                )
            } else {
                let run = execute_run(
                    pool,
                    encryption,
                    adapter,
                    PromptRunInput {
                        prompt_revision_id: revision.clone(),
                        profile_revision_id: profile.clone(),
                        inputs: case.inputs.clone(),
                        test_case_id: Some(case.id.clone()),
                    },
                    Some(key),
                    cancel,
                    sink,
                )
                .await;
                let (prompt_run_id, status, results, error) = match run {
                    Ok(run) if run.status == "success" && !cancel.is_cancelled() => {
                        let output = run.output.as_deref().unwrap_or_default();
                        let results = evaluators
                            .iter()
                            .map(|evaluator| {
                                evaluate_output(evaluator, output, case.expected_output.as_deref())
                                    .unwrap_or_else(|error| EvaluationResult {
                                        evaluator_id: evaluator.id.clone(),
                                        kind: evaluator.kind.clone(),
                                        passed: Some(false),
                                        score: None,
                                        skipped: false,
                                        evidence: error.message,
                                    })
                            })
                            .collect::<Vec<_>>();
                        (Some(run.id), run.status, results, None)
                    }
                    Ok(run) => (Some(run.id), run.status, Vec::new(), run.error),
                    Err(error) => (
                        None,
                        "error".to_string(),
                        Vec::new(),
                        Some(format!("[{}] {}", error.code_str(), error.message)),
                    ),
                };
                let failed = status != "success"
                    || results.iter().any(|result| result.passed == Some(false));
                (prompt_run_id, status, encode(&results)?, error, failed)
            };

        // Commit the processed cell and its counts together. A stop after
        // the child's terminal event still cancels the running cell, even
        // on the last iteration; unstarted cells never enter either count.
        let conn = pool_conn(pool)?;
        let tx = conn
            .unchecked_transaction()
            .map_err(|error| db_err("failed to start evaluation progress", error))?;
        let cancelled = status == "cancelled" || cancel.is_cancelled();
        let completed = index as i64 + 1;
        failed += i64::from(cancelled || failed_cell);
        let parent = if cancelled {
            if !cache_hit {
                tx.execute(
                    "UPDATE evaluation_cells SET prompt_run_id=?1 WHERE id=?2",
                    params![prompt_run_id, cell_id],
                )
                .map_err(|error| db_err("failed to link cancelled evaluation cell", error))?;
            }
            "cancelled"
        } else {
            tx.execute(
                "UPDATE evaluation_cells SET prompt_run_id=?1,status=?2,results=?3,error=?4,cache_hit=?5 WHERE id=?6",
                params![prompt_run_id, status, results, error, cache_hit, cell_id],
            )
            .map_err(|error| db_err("failed to complete evaluation cell", error))?;
            if completed == total {
                "success"
            } else {
                "running"
            }
        };
        commit_matrix_step(tx, &evaluation_run_id, parent, completed, failed)?;
        drop(conn);
        sink.emit_matrix_progress(&evaluation_run_id, completed, total, &cell_id);
        if cancelled {
            break;
        }
    }
    let conn = pool_conn(pool)?;
    get_evaluation_run(&conn, &evaluation_run_id)
}

pub async fn retry_evaluation_run(
    pool: &DbPool,
    encryption: &Mutex<EncryptionState>,
    adapter: &dyn ProviderAdapter,
    id: &str,
    cancel: &CancellationToken,
    sink: &dyn EvaluationEventSink,
) -> Result<EvaluationRunDetail, AppError> {
    let previous = {
        let conn = pool_conn(pool)?;
        evaluation_run_by_id(&conn, id)?
    };
    run_matrix(
        pool,
        encryption,
        adapter,
        EvaluationMatrixInput {
            test_set_id: previous.test_set_id,
            prompt_revision_ids: previous.prompt_revision_ids,
            profile_revision_ids: previous.profile_revision_ids,
            evaluator_ids: previous.evaluator_ids,
        },
        cancel,
        sink,
    )
    .await
}

pub(crate) const MANUAL_REVIEW: &str = "Manual review";

pub(crate) fn set_manual_result(
    conn: &Connection,
    cell_id: &str,
    evaluator_id: &str,
    passed: bool,
    evidence: &str,
    unlocked: bool,
) -> Result<EvaluationCell, AppError> {
    let tx = conn
        .unchecked_transaction()
        .map_err(|error| db_err("failed to start manual review", error))?;
    let mut cell = tx
        .query_row(
            "SELECT * FROM evaluation_cells WHERE id=?1",
            [cell_id],
            evaluation_cell_from_row,
        )
        .optional()
        .map_err(|error| db_err("failed to read evaluation cell", error))?
        .ok_or_else(|| AppError::not_found(format!("evaluation cell `{cell_id}` not found")))?;
    let run = evaluation_run_by_id(&tx, &cell.evaluation_run_id)?;
    let private = authorize_matrix(&tx, &run.prompt_revision_ids, unlocked)?;
    if cell.status != "success"
        || run.status == "running"
        || !(0..run.completed_cells).contains(&cell.sort_order)
        || !run.prompt_revision_ids.contains(&cell.prompt_revision_id)
        || !run.profile_revision_ids.contains(&cell.profile_revision_id)
    {
        return Err(AppError::validation("cell is not available for review"));
    }
    // Review text is not encrypted in schema v8. Keep legacy public notes,
    // but never accept arbitrary plaintext for a private comparison.
    if (private && evidence != MANUAL_REVIEW)
        || evidence.trim().is_empty()
        || evidence.chars().any(char::is_control)
        || evidence.chars().count() > 1000
    {
        return Err(AppError::validation("invalid manual review evidence"));
    }
    let available = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM prompt_runs WHERE id=?1 AND status='success'
                AND prompt_revision_id=?2 AND profile_revision_id=?3)",
            params![
                cell.prompt_run_id,
                cell.prompt_revision_id,
                cell.profile_revision_id
            ],
            |row| row.get::<_, bool>(0),
        )
        .map_err(|error| db_err("failed to check review output", error))?;
    if !available {
        return Err(AppError::not_found("review output is unavailable"));
    }
    let mut slots = run
        .evaluator_ids
        .iter()
        .enumerate()
        .filter(|(_, id)| *id == evaluator_id);
    let result = slots
        .next()
        .and_then(|(index, _)| cell.results.get_mut(index))
        .filter(|item| item.evaluator_id == evaluator_id && item.kind == "manual")
        .ok_or_else(|| AppError::validation("manual evaluator is not part of this cell"))?;
    if slots.next().is_some() || evaluator_by_id(&tx, evaluator_id)?.kind != "manual" {
        return Err(AppError::validation("invalid manual evaluator"));
    }
    result.passed = Some(passed);
    result.score = Some(if passed { 1.0 } else { 0.0 });
    result.skipped = false;
    result.evidence = evidence.trim().to_owned();
    let updated = tx
        .execute(
            "UPDATE evaluation_cells SET results=?1 WHERE id=?2",
            params![encode(&cell.results)?, cell_id],
        )
        .map_err(|error| db_err("failed to save manual result", error))?;
    if updated != 1 {
        return Err(AppError::internal("manual result was not saved"));
    }
    // Recount only the processed prefix: cancellation also marks unstarted
    // cells cancelled, and older reviews did not update the aggregate.
    let counted = tx
        .execute(
            "UPDATE evaluation_runs SET failed_cells=(
             SELECT COUNT(*) FROM evaluation_cells c
             WHERE c.evaluation_run_id=?1 AND c.sort_order<evaluation_runs.completed_cells
               AND (c.status!='success' OR EXISTS(
                   SELECT 1 FROM json_each(c.results) WHERE json_extract(value,'$.passed')=0
               ))
         ) WHERE id=?1",
            [&run.id],
        )
        .map_err(|error| db_err("failed to update manual review counts", error))?;
    if counted != 1 {
        return Err(AppError::internal("review counts were not saved"));
    }
    tx.commit()
        .map_err(|error| db_err("failed to commit manual review", error))?;
    Ok(cell)
}

fn label_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<PromptLabel> {
    Ok(PromptLabel {
        prompt_id: row.get("prompt_id")?,
        label: row.get("label")?,
        prompt_revision_id: row.get("prompt_revision_id")?,
        updated_at: millis_to_iso8601(row.get("updated_at")?),
    })
}

// Neither the pointer nor the audit trail has a foreign key to revisions.
// Validate the whole scope in the same snapshot as each read or mutation.
pub(crate) fn authorize_labels(
    conn: &Connection,
    prompt_id: &str,
    unlocked: bool,
) -> Result<(), AppError> {
    let (private, missing): (bool, bool) = conn
        .query_row(
            "WITH targets(id) AS (
             SELECT prompt_revision_id FROM prompt_labels WHERE prompt_id=?1
             UNION SELECT to_revision_id FROM prompt_label_history WHERE prompt_id=?1
             UNION SELECT from_revision_id FROM prompt_label_history
                   WHERE prompt_id=?1 AND from_revision_id IS NOT NULL
         )
         SELECT p.is_private OR COALESCE(MAX(v.is_private),0), COUNT(t.id)<>COUNT(v.id)
         FROM prompts p LEFT JOIN targets t ON TRUE
         LEFT JOIN prompt_versions v ON v.id=t.id AND v.prompt_id=p.id
         WHERE p.id=?1 GROUP BY p.id",
            [prompt_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|error| db_err("failed to check label access", error))?
        .ok_or_else(|| AppError::not_found("prompt is unavailable"))?;
    if private && !unlocked {
        return Err(AppError::unauthorized(
            "unlock the library to access private labels",
        ));
    }
    if missing {
        return Err(AppError::not_found("label revision is unavailable"));
    }
    Ok(())
}

const LABEL_TARGETS: &str = "SELECT DISTINCT v.id FROM prompt_versions v
     JOIN evaluation_cells c ON c.prompt_revision_id=v.id AND c.status='success'
     JOIN prompt_runs p ON p.id=c.prompt_run_id AND p.status='success'
         AND p.prompt_revision_id=v.id AND p.profile_revision_id=c.profile_revision_id
     WHERE v.prompt_id=?1 AND (v.is_private=0 OR ?2) AND (?3 IS NULL OR v.id=?3)
     ORDER BY v.version";

pub(crate) fn label_targets(
    conn: &Connection,
    prompt_id: &str,
    unlocked: bool,
) -> Result<Vec<String>, AppError> {
    let mut stmt = conn
        .prepare(LABEL_TARGETS)
        .map_err(|error| db_err("failed to prepare label targets", error))?;
    let targets = stmt
        .query_map(params![prompt_id, unlocked, Option::<&str>::None], |row| {
            row.get(0)
        })
        .map_err(|error| db_err("failed to query label targets", error))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|error| db_err("failed to map label targets", error))?;
    Ok(targets)
}

pub(crate) fn move_label(
    conn: &Connection,
    prompt_id: &str,
    label: &str,
    revision_id: &str,
    action: &str,
    unlocked: bool,
) -> Result<PromptLabel, AppError> {
    if !matches!(label, "baseline" | "candidate") {
        return Err(AppError::validation("label must be baseline or candidate"));
    }
    if !matches!(action, "move" | "rollback") {
        return Err(AppError::validation("invalid label action"));
    }
    let tx = conn
        .unchecked_transaction()
        .map_err(|error| db_err("failed to start label move", error))?;
    authorize_labels(&tx, prompt_id, unlocked)?;
    let private: bool = tx
        .query_row(
            "SELECT is_private FROM prompt_versions WHERE id=?1 AND prompt_id=?2",
            params![revision_id, prompt_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| db_err("failed to validate label revision", error))?
        .ok_or_else(|| AppError::not_found("prompt revision does not belong to prompt"))?;
    if private && !unlocked {
        return Err(AppError::unauthorized(
            "unlock the library to label private revisions",
        ));
    }
    let evaluated = tx
        .query_row(
            LABEL_TARGETS,
            params![prompt_id, unlocked, revision_id],
            |_| Ok(()),
        )
        .optional()
        .map_err(|error| db_err("failed to validate evaluated revision", error))?;
    if evaluated.is_none() {
        return Err(AppError::validation(
            "only a successfully evaluated revision can receive a label",
        ));
    }
    let previous: Option<String> = tx
        .query_row(
            "SELECT prompt_revision_id FROM prompt_labels WHERE prompt_id=?1 AND label=?2",
            params![prompt_id, label],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| db_err("failed to read current prompt label", error))?;
    if action == "rollback" {
        let prior: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM prompt_label_history
                WHERE prompt_id=?1 AND label=?2 AND to_revision_id=?3)",
                params![prompt_id, label, revision_id],
                |row| row.get(0),
            )
            .map_err(|error| db_err("failed to validate rollback target", error))?;
        if previous.as_deref().is_none_or(|id| id == revision_id) || !prior {
            return Err(AppError::validation(
                "rollback requires a prior target of this label",
            ));
        }
    }
    let now = now_millis();
    let updated = tx.query_row(
        "INSERT INTO prompt_labels (prompt_id,label,prompt_revision_id,updated_at) VALUES (?1,?2,?3,?4)
         ON CONFLICT(prompt_id,label) DO UPDATE SET prompt_revision_id=excluded.prompt_revision_id,
             updated_at=excluded.updated_at RETURNING *",
        params![prompt_id, label, revision_id, now],
        label_from_row,
    )
    .map_err(|error| db_err("failed to move prompt label", error))?;
    let appended = tx.execute(
        "INSERT INTO prompt_label_history (id,prompt_id,label,from_revision_id,to_revision_id,action,created_at) VALUES (?1,?2,?3,?4,?5,?6,?7)",
        params![uuid::Uuid::new_v4().to_string(), prompt_id, label, previous, revision_id, action, now],
    )
    .map_err(|error| db_err("failed to record prompt label history", error))?;
    if appended != 1 {
        return Err(AppError::internal("prompt label history was not recorded"));
    }
    tx.commit()
        .map_err(|error| db_err("failed to commit prompt label move", error))?;
    Ok(updated)
}

pub fn list_labels(conn: &Connection, prompt_id: &str) -> Result<Vec<PromptLabel>, AppError> {
    let mut stmt = conn
        .prepare("SELECT * FROM prompt_labels WHERE prompt_id=?1 ORDER BY label")
        .map_err(|error| db_err("failed to prepare prompt labels", error))?;
    let labels = stmt
        .query_map([prompt_id], label_from_row)
        .map_err(|error| db_err("failed to query prompt labels", error))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|error| db_err("failed to map prompt labels", error))?;
    Ok(labels)
}

pub fn label_history(
    conn: &Connection,
    prompt_id: &str,
) -> Result<Vec<PromptLabelHistory>, AppError> {
    let mut stmt = conn
        .prepare("SELECT * FROM prompt_label_history WHERE prompt_id=?1 ORDER BY created_at DESC,rowid DESC")
        .map_err(|error| db_err("failed to prepare prompt label history", error))?;
    let history = stmt
        .query_map([prompt_id], |row| {
            Ok(PromptLabelHistory {
                id: row.get("id")?,
                prompt_id: row.get("prompt_id")?,
                label: row.get("label")?,
                from_revision_id: row.get("from_revision_id")?,
                to_revision_id: row.get("to_revision_id")?,
                action: row.get("action")?,
                created_at: millis_to_iso8601(row.get("created_at")?),
            })
        })
        .map_err(|error| db_err("failed to query prompt label history", error))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|error| db_err("failed to map prompt label history", error))?;
    Ok(history)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::prompt::{self, PromptCreate, PromptUpdate};
    use crate::storage::{create_memory_pool, create_pool, init_schema};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Arc;

    struct Sink;
    impl EvaluationEventSink for Sink {
        fn emit_run_chunk(&self, _run_id: &str, _chunk: &str) {}
        fn emit_run_terminal(&self, _run_id: &str, _status: &str) {}
        fn emit_matrix_progress(&self, _id: &str, _completed: i64, _total: i64, _cell: &str) {}
    }

    #[derive(Default)]
    struct ChunkRecordingSink(Mutex<String>);
    impl EvaluationEventSink for ChunkRecordingSink {
        fn emit_run_chunk(&self, _run_id: &str, chunk: &str) {
            self.0.lock().unwrap().push_str(chunk);
        }
        fn emit_run_terminal(&self, _run_id: &str, _status: &str) {}
        fn emit_matrix_progress(&self, _id: &str, _completed: i64, _total: i64, _cell: &str) {}
    }

    struct CancelOnFirstProgress {
        token: CancellationToken,
    }
    impl EvaluationEventSink for CancelOnFirstProgress {
        fn emit_run_chunk(&self, _run_id: &str, _chunk: &str) {}
        fn emit_run_terminal(&self, _run_id: &str, _status: &str) {}
        fn emit_matrix_progress(&self, _id: &str, _completed: i64, _total: i64, _cell: &str) {
            self.token.cancel();
        }
    }

    struct NthPauseAdapter {
        entered: Arc<tokio::sync::Barrier>,
        release: Arc<tokio::sync::Barrier>,
        pause_on: usize,
        calls: AtomicUsize,
        output: String,
    }

    impl ProviderAdapter for NthPauseAdapter {
        fn execute<'a>(
            &'a self,
            _request: ProviderRequest,
            cancel: &'a CancellationToken,
            run_id: &'a str,
            sink: &'a dyn EvaluationEventSink,
        ) -> Pin<Box<dyn Future<Output = Result<ProviderOutput, AppError>> + Send + 'a>> {
            Box::pin(async move {
                let call = self.calls.fetch_add(1, Ordering::SeqCst);
                if call == self.pause_on {
                    self.entered.wait().await;
                    self.release.wait().await;
                }
                if cancel.is_cancelled() {
                    return Ok(cancelled_provider_output());
                }
                sink.emit_run_chunk(run_id, &self.output);
                Ok(ProviderOutput {
                    content: self.output.clone(),
                    usage: None,
                })
            })
        }
    }

    type Progress = (i64, i64, String, String);

    #[derive(Default)]
    struct MatrixProgressSink(Mutex<Vec<Progress>>);
    impl EvaluationEventSink for MatrixProgressSink {
        fn emit_run_chunk(&self, _run_id: &str, _chunk: &str) {}
        fn emit_run_terminal(&self, _run_id: &str, _status: &str) {}
        fn emit_matrix_progress(&self, id: &str, completed: i64, total: i64, cell: &str) {
            self.0
                .lock()
                .unwrap()
                .push((completed, total, cell.to_string(), id.to_string()));
        }
    }

    fn distinct_case_set(conn: &Connection, name: &str, case_count: usize) -> TestSet {
        save_test_set(
            conn,
            TestSetInput {
                id: None,
                name: name.into(),
                cases: (0..case_count)
                    .map(|index| TestCaseInput {
                        id: None,
                        name: format!("Case {index}"),
                        inputs: BTreeMap::from([("name".into(), format!("Ada-{index}"))]),
                        expected_output: Some("yes".into()),
                        annotations: json!({}),
                    })
                    .collect(),
            },
        )
        .unwrap()
    }

    async fn run_matrix_pausing_nth(
        pool: Arc<DbPool>,
        encryption: Arc<Mutex<EncryptionState>>,
        input: EvaluationMatrixInput,
        pause_on: usize,
        cancel_while_paused: bool,
    ) -> (EvaluationRunDetail, Vec<Progress>) {
        let entered = Arc::new(tokio::sync::Barrier::new(2));
        let release = Arc::new(tokio::sync::Barrier::new(2));
        let adapter = NthPauseAdapter {
            entered: Arc::clone(&entered),
            release: Arc::clone(&release),
            pause_on,
            calls: AtomicUsize::new(0),
            output: "yes".into(),
        };
        let token = CancellationToken::new();
        let sink = Arc::new(MatrixProgressSink::default());
        let task = {
            let token = token.clone();
            let sink = Arc::clone(&sink);
            tokio::spawn(async move {
                run_matrix(&pool, &encryption, &adapter, input, &token, sink.as_ref()).await
            })
        };
        entered.wait().await;
        if cancel_while_paused {
            token.cancel();
        }
        release.wait().await;
        let detail = task.await.unwrap().unwrap();
        let events = sink.0.lock().unwrap().clone();
        (detail, events)
    }

    struct FlakyAdapter(AtomicBool);
    impl ProviderAdapter for FlakyAdapter {
        fn execute<'a>(
            &'a self,
            _request: ProviderRequest,
            _cancel: &'a CancellationToken,
            run_id: &'a str,
            sink: &'a dyn EvaluationEventSink,
        ) -> Pin<Box<dyn Future<Output = Result<ProviderOutput, AppError>> + Send + 'a>> {
            Box::pin(async move {
                if self.0.swap(false, Ordering::SeqCst) {
                    Err(AppError::network("transient mock failure"))
                } else {
                    sink.emit_run_chunk(run_id, "yes");
                    Ok(ProviderOutput {
                        content: "yes".into(),
                        usage: None,
                    })
                }
            })
        }
    }

    fn setup() -> (DbPool, Mutex<EncryptionState>, PromptVersion) {
        let pool = create_memory_pool().unwrap();
        let conn = pool.get().unwrap();
        init_schema(&conn).unwrap();
        let encryption = Mutex::new(EncryptionState::default());
        let prompt = prompt::create(
            &conn,
            PromptCreate {
                title: "Chat".into(),
                user_prompt: String::new(),
                messages: Some(vec![
                    PromptMessage {
                        role: "user".into(),
                        content: "Hello {{name}}".into(),
                    },
                    PromptMessage {
                        role: "assistant".into(),
                        content: "Hi".into(),
                    },
                ]),
                variables: Some(vec![Variable {
                    name: "name".into(),
                    r#type: "text".into(),
                    label: None,
                    default_value: None,
                    options: None,
                    required: true,
                }]),
                ..Default::default()
            },
        )
        .unwrap();
        let revision = crate::services::version::list(&conn, &prompt.id)
            .unwrap()
            .pop()
            .unwrap();
        drop(conn);
        (pool, encryption, revision)
    }

    fn table_count(conn: &Connection, table: &str) -> i64 {
        conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
            row.get(0)
        })
        .unwrap()
    }

    fn mock_profile(
        conn: &Connection,
        encryption: &Mutex<EncryptionState>,
    ) -> ExecutionProfileRevision {
        create_profile(
            conn,
            encryption,
            ExecutionProfileInput {
                profile_id: None,
                name: "Mock".into(),
                provider: "mock".into(),
                endpoint: None,
                model: "deterministic".into(),
                parameters: json!({ "response": "yes" }),
                credential: None,
            },
        )
        .unwrap()
    }

    fn named_case_set(conn: &Connection, name: &str, case_count: usize) -> TestSet {
        save_test_set(
            conn,
            TestSetInput {
                id: None,
                name: name.into(),
                cases: (0..case_count)
                    .map(|index| TestCaseInput {
                        id: None,
                        name: format!("Case {index}"),
                        inputs: BTreeMap::from([("name".into(), "Ada".into())]),
                        expected_output: Some("yes".into()),
                        annotations: json!({}),
                    })
                    .collect(),
            },
        )
        .unwrap()
    }

    fn evaluator(conn: &Connection, name: &str, kind: &str, config: Value) -> EvaluatorConfig {
        create_evaluator(
            conn,
            EvaluatorInput {
                name: name.into(),
                kind: kind.into(),
                config,
            },
        )
        .unwrap()
    }

    #[test]
    fn finalize_interrupted_runs_clears_leftover_running_rows() {
        let (pool, _encryption, revision) = setup();
        let conn = pool.get().unwrap();
        let test_set = named_case_set(&conn, "Stuck", 1);
        conn.execute(
            "INSERT INTO prompt_runs (id, prompt_revision_id, profile_revision_id, status, started_at)
             VALUES ('run-stuck', ?1, 'profile', 'running', 0)",
            [&revision.id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO evaluation_runs (id, test_set_id, prompt_revision_ids, profile_revision_ids, evaluator_ids, status, total_cells, started_at, runtime_version)
             VALUES ('er-stuck', ?1, '[]', '[]', '[]', 'running', 1, 0, 'evaluation-v1')",
            [&test_set.id],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO evaluation_cells (id, evaluation_run_id, prompt_revision_id, profile_revision_id, test_case_id, status, cache_key, sort_order)
             VALUES ('cell-stuck', 'er-stuck', ?1, 'profile', 'case', 'running', 'k', 0)",
            [&revision.id],
        )
        .unwrap();

        finalize_interrupted_runs(&conn).unwrap();

        let run_status: String = conn
            .query_row(
                "SELECT status FROM prompt_runs WHERE id = 'run-stuck'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let cell_status: String = conn
            .query_row(
                "SELECT status FROM evaluation_cells WHERE id = 'cell-stuck'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let eval_status: String = conn
            .query_row(
                "SELECT status FROM evaluation_runs WHERE id = 'er-stuck'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_ne!(run_status, "running");
        assert_ne!(cell_status, "running");
        assert_ne!(eval_status, "running");
        assert_eq!(run_status, "error");
        assert_eq!(cell_status, "error");
        assert_eq!(eval_status, "error");
    }

    #[test]
    fn renderer_preserves_message_order_and_requires_variables() {
        let (pool, encryption, revision) = setup();
        let conn = pool.get().unwrap();
        let error = render_prompt(&conn, &encryption, &revision.id, &BTreeMap::new()).unwrap_err();
        assert_eq!(error.code_str(), "VALIDATION");
        let rendered = render_prompt(
            &conn,
            &encryption,
            &revision.id,
            &BTreeMap::from([("name".into(), "Ada".into())]),
        )
        .unwrap();
        assert_eq!(rendered.messages[0].content, "Hello Ada");
        assert_eq!(rendered.messages[1].role, "assistant");
    }

    #[test]
    fn deterministic_evaluators_keep_evidence_and_skips() {
        let exact = EvaluatorConfig {
            id: "e1".into(),
            name: "Exact".into(),
            kind: "exact".into(),
            config: json!({}),
            created_at: String::new(),
        };
        let result = evaluate_output(&exact, "yes", Some("yes")).unwrap();
        assert_eq!(result.passed, Some(true));
        assert!(!result.evidence.is_empty());
        let manual = EvaluatorConfig {
            kind: "manual".into(),
            ..exact
        };
        assert!(evaluate_output(&manual, "anything", None).unwrap().skipped);
        let (pool, _, _) = setup();
        let conn = pool.get().unwrap();
        let contains = evaluator(&conn, "Substring", "contains", json!({"value":"42"}));
        let regex = evaluator(&conn, "Pattern", "regex", json!({"pattern":"^4[0-9]$"}));
        let numeric = evaluator(&conn, "Minimum", "numeric", json!({"threshold":42}));
        for rule in [&contains, &regex, &numeric] {
            let pass = evaluate_output(rule, "42", None).unwrap();
            assert_eq!(pass.passed, Some(true));
            assert!(!pass.evidence.is_empty());
            let fail = evaluate_output(rule, "3", None).unwrap();
            assert_eq!(fail.passed, Some(false));
            assert!(!fail.evidence.is_empty());
        }
        for invalid in ["inf", "NaN", "1e999"] {
            assert_eq!(
                evaluate_output(&numeric, invalid, None)
                    .unwrap_err()
                    .code_str(),
                "VALIDATION"
            );
        }
    }

    #[test]
    fn openai_stream_lines_emit_chunks_and_usage_incrementally() {
        let sink = ChunkRecordingSink::default();
        let mut content = String::new();
        let mut usage = None;

        process_openai_stream_line(
            r#"data: {"choices":[{"delta":{"content":"hel"}}]}"#,
            &mut content,
            &mut usage,
            "run-1",
            &sink,
        )
        .unwrap();
        process_openai_stream_line(
            r#"data: {"choices":[{"delta":{"content":"lo"}}],"usage":{"total_tokens":2}}"#,
            &mut content,
            &mut usage,
            "run-1",
            &sink,
        )
        .unwrap();

        assert_eq!(content, "hello");
        assert_eq!(sink.0.lock().unwrap().as_str(), "hello");
        assert_eq!(usage, Some(json!({ "total_tokens": 2 })));
    }

    #[test]
    fn profile_credentials_are_encrypted_redacted_and_rekeyed() {
        let pool = create_memory_pool().unwrap();
        let conn = pool.get().unwrap();
        init_schema(&conn).unwrap();
        let encryption = Mutex::new(EncryptionState::default());
        crate::services::security::set_master_password(&conn, &encryption, "old-password").unwrap();
        let profile = create_profile(
            &conn,
            &encryption,
            ExecutionProfileInput {
                profile_id: None,
                name: "Remote".into(),
                provider: "openai-compatible".into(),
                endpoint: Some("https://example.com/v1/chat/completions".into()),
                model: "model".into(),
                parameters: json!({}),
                credential: Some("secret-token".into()),
            },
        )
        .unwrap();
        assert!(profile.has_credential);
        assert!(!serde_json::to_string(&profile)
            .unwrap()
            .contains("secret-token"));
        let stored: String = conn
            .query_row(
                "SELECT credential FROM execution_profile_revisions WHERE id=?1",
                [&profile.id],
                |row| row.get(0),
            )
            .unwrap();
        assert!(stored.starts_with("ENC::"));
        assert!(!stored.contains("secret-token"));

        crate::services::security::change_master_password(
            &conn,
            &encryption,
            "old-password",
            "new-password",
        )
        .unwrap();
        let request = provider_request(&conn, &encryption, &profile.id, vec![]).unwrap();
        assert_eq!(request.credential.as_deref(), Some("secret-token"));
    }

    #[tokio::test]
    async fn matrix_rerun_uses_completed_cell_cache() {
        let (pool, encryption, revision) = setup();
        let conn = pool.get().unwrap();
        let profile = mock_profile(&conn, &encryption);
        let mut set = TestSetInput {
            id: None,
            name: "Cases".into(),
            cases: vec![TestCaseInput {
                id: None,
                name: "One".into(),
                inputs: BTreeMap::from([("name".into(), "Ada".into())]),
                expected_output: Some("no".into()),
                annotations: json!({}),
            }],
        };
        let saved = save_test_set(&conn, set.clone()).unwrap();
        set.id = Some(saved.id.clone());
        set.cases[0].id = Some(saved.cases[0].id.clone());
        let input = EvaluationMatrixInput {
            test_set_id: saved.id,
            prompt_revision_ids: vec![revision.id],
            profile_revision_ids: vec![profile.id],
            evaluator_ids: vec![evaluator(&conn, "Exact", "exact", json!({})).id],
        };
        drop(conn);
        let run = async |input| {
            run_matrix(
                &pool,
                &encryption,
                &DefaultProviderAdapter,
                input,
                &CancellationToken::new(),
                &Sink,
            )
            .await
            .unwrap()
        };
        let first = run(input.clone()).await;
        assert!(!first.cells[0].cache_hit);
        assert_eq!(first.run.failed_cells, 1);
        let second = run(input.clone()).await;
        assert!(second.cells[0].cache_hit);
        assert_eq!(second.cells[0].prompt_run_id, first.cells[0].prompt_run_id);
        assert_eq!(second.cells[0].results[0].passed, Some(false));
        assert_eq!(second.run.failed_cells, 1);

        let conn = pool.get().unwrap();
        let other_revision =
            crate::services::version::create(&conn, &revision.prompt_id, None).unwrap();
        let other_profile = create_profile(
            &conn,
            &encryption,
            ExecutionProfileInput {
                profile_id: Some(profile.profile_id),
                name: profile.name,
                provider: profile.provider,
                endpoint: profile.endpoint,
                model: profile.model,
                parameters: profile.parameters,
                credential: None,
            },
        )
        .unwrap();
        let other_rule = evaluator(&conn, "Exact", "exact", json!({"value":"yes"}));
        drop(conn);
        for changed in [
            EvaluationMatrixInput {
                prompt_revision_ids: vec![other_revision.id],
                ..input.clone()
            },
            EvaluationMatrixInput {
                profile_revision_ids: vec![other_profile.id],
                ..input.clone()
            },
            EvaluationMatrixInput {
                evaluator_ids: vec![other_rule.id],
                ..input.clone()
            },
        ] {
            let result = run(changed).await;
            assert!(!result.cells[0].cache_hit);
            assert_ne!(result.cells[0].prompt_run_id, first.cells[0].prompt_run_id);
        }
        for (name, expected, hits) in [
            ("Lin", "no", false),
            ("Ada", "yes", false),
            ("Ada", "no", true),
        ] {
            set.cases[0].inputs.insert("name".into(), name.into());
            set.cases[0].expected_output = Some(expected.into());
            save_test_set(&pool.get().unwrap(), set.clone()).unwrap();
            let result = run(input.clone()).await;
            assert_eq!(result.cells[0].cache_hit, hits);
            assert_eq!(result.cells[0].results[0].passed, Some(expected == "yes"));
        }

        // A historical source with a different runtime cannot vouch for this
        // result even when its stored key happens to match.
        pool.get()
            .unwrap()
            .execute(
                "UPDATE evaluation_runs SET runtime_version='older-runtime'",
                [],
            )
            .unwrap();
        let fresh = run(input).await;
        assert!(!fresh.cells[0].cache_hit);
        assert_ne!(fresh.cells[0].prompt_run_id, first.cells[0].prompt_run_id);
    }

    #[tokio::test]
    async fn matrix_records_render_validation_as_a_terminal_cell_error() {
        let (pool, encryption, revision) = setup();
        let (profile, test_set, evaluator) = {
            let conn = pool.get().unwrap();
            let profile = create_profile(
                &conn,
                &encryption,
                ExecutionProfileInput {
                    profile_id: None,
                    name: "Mock".into(),
                    provider: "mock".into(),
                    endpoint: None,
                    model: "deterministic".into(),
                    parameters: json!({ "response": "yes" }),
                    credential: None,
                },
            )
            .unwrap();
            let test_set = save_test_set(
                &conn,
                TestSetInput {
                    id: None,
                    name: "Missing input".into(),
                    cases: [
                        BTreeMap::new(),
                        BTreeMap::from([("name".into(), "Ada".into())]),
                    ]
                    .into_iter()
                    .enumerate()
                    .map(|(index, inputs)| TestCaseInput {
                        id: None,
                        name: format!("Case {index}"),
                        inputs,
                        expected_output: Some("yes".into()),
                        annotations: json!({}),
                    })
                    .collect(),
                },
            )
            .unwrap();
            let evaluator = create_evaluator(
                &conn,
                EvaluatorInput {
                    name: "Exact".into(),
                    kind: "exact".into(),
                    config: json!({}),
                },
            )
            .unwrap();
            (profile, test_set, evaluator)
        };

        let detail = run_matrix(
            &pool,
            &encryption,
            &DefaultProviderAdapter,
            EvaluationMatrixInput {
                test_set_id: test_set.id,
                prompt_revision_ids: vec![revision.id],
                profile_revision_ids: vec![profile.id],
                evaluator_ids: vec![evaluator.id],
            },
            &CancellationToken::new(),
            &Sink,
        )
        .await
        .unwrap();

        assert_eq!(detail.run.status, "success");
        assert_eq!(detail.run.completed_cells, 2);
        assert_eq!(detail.run.failed_cells, 1);
        assert_eq!(detail.cells[1].status, "success");
        assert_eq!(detail.cells[1].results[0].passed, Some(true));
        let runs = list_runs(&pool.get().unwrap(), &encryption).unwrap();
        assert_eq!(runs.len(), 1);
        assert_eq!(detail.cells[1].prompt_run_id.as_ref(), Some(&runs[0].id));
        assert_eq!(detail.cells[0].status, "error");
        assert!(detail.cells[0].prompt_run_id.is_none());
        assert!(detail.cells[0]
            .error
            .as_deref()
            .is_some_and(|error| error.contains("[VALIDATION]")));
    }

    #[tokio::test]
    async fn matrix_orders_two_revisions_two_profiles_across_twenty_cases() {
        let (pool, encryption, first_revision) = setup();
        let (second_revision, profiles, test_set, evaluator) = {
            let conn = pool.get().unwrap();
            let second_revision = crate::services::version::create(
                &conn,
                &first_revision.prompt_id,
                Some("matrix candidate".into()),
            )
            .unwrap();
            let profiles = ["A", "B"]
                .into_iter()
                .map(|name| {
                    create_profile(
                        &conn,
                        &encryption,
                        ExecutionProfileInput {
                            profile_id: None,
                            name: format!("Mock {name}"),
                            provider: "mock".into(),
                            endpoint: None,
                            model: format!("model-{name}"),
                            parameters: json!({ "response": "yes" }),
                            credential: None,
                        },
                    )
                    .unwrap()
                })
                .collect::<Vec<_>>();
            let cases = (0..20)
                .map(|index| TestCaseInput {
                    id: None,
                    name: format!("Case {index:02}"),
                    inputs: BTreeMap::from([("name".into(), format!("User {index}"))]),
                    expected_output: Some("yes".into()),
                    annotations: json!({ "index": index }),
                })
                .collect();
            let test_set = save_test_set(
                &conn,
                TestSetInput {
                    id: None,
                    name: "Twenty cases".into(),
                    cases,
                },
            )
            .unwrap();
            let evaluator = create_evaluator(
                &conn,
                EvaluatorInput {
                    name: "Exact".into(),
                    kind: "exact".into(),
                    config: json!({}),
                },
            )
            .unwrap();
            (second_revision, profiles, test_set, evaluator)
        };
        let sink = MatrixProgressSink::default();
        let detail = run_matrix(
            &pool,
            &encryption,
            &DefaultProviderAdapter,
            EvaluationMatrixInput {
                test_set_id: test_set.id,
                prompt_revision_ids: vec![first_revision.id, second_revision.id],
                profile_revision_ids: profiles.into_iter().map(|profile| profile.id).collect(),
                evaluator_ids: vec![evaluator.id],
            },
            &CancellationToken::new(),
            &sink,
        )
        .await
        .unwrap();
        assert_eq!(detail.run.total_cells, 80);
        assert_eq!(detail.run.completed_cells, 80);
        assert_eq!(detail.run.failed_cells, 0);
        assert_eq!(detail.cells.len(), 80);
        for (index, cell) in detail.cells.iter().enumerate() {
            assert_eq!(cell.sort_order, index as i64);
            assert_eq!(
                cell.prompt_revision_id,
                detail.run.prompt_revision_ids[index / 40]
            );
            assert_eq!(
                cell.profile_revision_id,
                detail.run.profile_revision_ids[(index / 20) % 2]
            );
            assert_eq!(cell.test_case_id, test_set.cases[index % 20].id);
            assert!(!cell.cache_hit);
        }
        assert_progress_matches_terminal(&detail, &sink.0.lock().unwrap());
    }

    #[tokio::test]
    async fn retry_reruns_provider_error_cells() {
        let (pool, encryption, revision) = setup();
        let (profile, test_set, evaluator) = {
            let conn = pool.get().unwrap();
            let profile = create_profile(
                &conn,
                &encryption,
                ExecutionProfileInput {
                    profile_id: None,
                    name: "Flaky".into(),
                    provider: "mock".into(),
                    endpoint: None,
                    model: "flaky".into(),
                    parameters: json!({}),
                    credential: None,
                },
            )
            .unwrap();
            let test_set = save_test_set(
                &conn,
                TestSetInput {
                    id: None,
                    name: "Retry".into(),
                    cases: vec![TestCaseInput {
                        id: None,
                        name: "One".into(),
                        inputs: BTreeMap::from([("name".into(), "Ada".into())]),
                        expected_output: Some("yes".into()),
                        annotations: json!({}),
                    }],
                },
            )
            .unwrap();
            let evaluator = create_evaluator(
                &conn,
                EvaluatorInput {
                    name: "Exact".into(),
                    kind: "exact".into(),
                    config: json!({}),
                },
            )
            .unwrap();
            (profile, test_set, evaluator)
        };
        let adapter = FlakyAdapter(AtomicBool::new(true));
        let first = run_matrix(
            &pool,
            &encryption,
            &adapter,
            EvaluationMatrixInput {
                test_set_id: test_set.id,
                prompt_revision_ids: vec![revision.id],
                profile_revision_ids: vec![profile.id],
                evaluator_ids: vec![evaluator.id],
            },
            &CancellationToken::new(),
            &Sink,
        )
        .await
        .unwrap();
        assert_eq!(first.cells[0].status, "error");
        let retried = retry_evaluation_run(
            &pool,
            &encryption,
            &adapter,
            &first.run.id,
            &CancellationToken::new(),
            &Sink,
        )
        .await
        .unwrap();
        assert_eq!(retried.cells[0].status, "success");
        assert!(!retried.cells[0].cache_hit);
        assert_ne!(retried.run.id, first.run.id);
        assert_ne!(retried.cells[0].prompt_run_id, first.cells[0].prompt_run_id);
        assert_eq!(
            get_evaluation_run(&pool.get().unwrap(), &first.run.id).unwrap(),
            first
        );
    }

    #[tokio::test]
    async fn native_mock_workflow_persists_across_file_database_restart() {
        let temp = tempfile::tempdir().unwrap();
        let database = temp.path().join("prompthub.db");
        let pool = create_pool(&database).unwrap();
        let encryption = Mutex::new(EncryptionState::default());
        let (prompt, revisions, profile, test_set, evaluator) = {
            let conn = pool.get().unwrap();
            init_schema(&conn).unwrap();
            let prompt = prompt::create(
                &conn,
                PromptCreate {
                    title: "Native evaluation smoke".into(),
                    user_prompt: String::new(),
                    messages: Some(vec![
                        PromptMessage {
                            role: "user".into(),
                            content: "Hello {{name}}".into(),
                        },
                        PromptMessage {
                            role: "assistant".into(),
                            content: "Example reply".into(),
                        },
                    ]),
                    variables: Some(vec![Variable {
                        name: "name".into(),
                        r#type: "text".into(),
                        label: None,
                        default_value: None,
                        options: None,
                        required: true,
                    }]),
                    ..Default::default()
                },
            )
            .unwrap();
            prompt::update(
                &conn,
                &prompt.id,
                PromptUpdate {
                    messages: Some(vec![
                        PromptMessage {
                            role: "system".into(),
                            content: "Answer briefly.".into(),
                        },
                        PromptMessage {
                            role: "user".into(),
                            content: "Hello {{name}}".into(),
                        },
                        PromptMessage {
                            role: "assistant".into(),
                            content: "Example reply".into(),
                        },
                    ]),
                    ..Default::default()
                },
            )
            .unwrap();
            let mut revisions = crate::services::version::list(&conn, &prompt.id).unwrap();
            revisions.sort_by_key(|revision| revision.version);
            let profile = create_profile(
                &conn,
                &encryption,
                ExecutionProfileInput {
                    profile_id: None,
                    name: "Native mock".into(),
                    provider: "mock".into(),
                    endpoint: None,
                    model: "deterministic".into(),
                    parameters: json!({ "response": "mock-output" }),
                    credential: None,
                },
            )
            .unwrap();
            let test_set = save_test_set(
                &conn,
                TestSetInput {
                    id: None,
                    name: "Native cases".into(),
                    cases: vec![TestCaseInput {
                        id: None,
                        name: "Ada".into(),
                        inputs: BTreeMap::from([("name".into(), "Ada".into())]),
                        expected_output: Some("mock-output".into()),
                        annotations: json!({ "source": "native-smoke" }),
                    }],
                },
            )
            .unwrap();
            let evaluator = create_evaluator(
                &conn,
                EvaluatorInput {
                    name: "Exact".into(),
                    kind: "exact".into(),
                    config: json!({}),
                },
            )
            .unwrap();
            (prompt, revisions, profile, test_set, evaluator)
        };

        assert_eq!(revisions.len(), 2);
        assert_eq!(revisions[1].messages[0].role, "system");
        let rendered = {
            let conn = pool.get().unwrap();
            render_prompt(
                &conn,
                &encryption,
                &revisions[1].id,
                &BTreeMap::from([("name".into(), "Ada".into())]),
            )
            .unwrap()
        };
        assert_eq!(rendered.messages[1].content, "Hello Ada");

        let playground = execute_run(
            &pool,
            &encryption,
            &DefaultProviderAdapter,
            PromptRunInput {
                prompt_revision_id: revisions[1].id.clone(),
                profile_revision_id: profile.id.clone(),
                inputs: BTreeMap::from([("name".into(), "Ada".into())]),
                test_case_id: None,
            },
            None,
            &CancellationToken::new(),
            &Sink,
        )
        .await
        .unwrap();
        assert_eq!(playground.output.as_deref(), Some("mock-output"));

        let matrix = run_matrix(
            &pool,
            &encryption,
            &DefaultProviderAdapter,
            EvaluationMatrixInput {
                test_set_id: test_set.id,
                prompt_revision_ids: revisions
                    .iter()
                    .map(|revision| revision.id.clone())
                    .collect(),
                profile_revision_ids: vec![profile.id],
                evaluator_ids: vec![evaluator.id],
            },
            &CancellationToken::new(),
            &Sink,
        )
        .await
        .unwrap();
        assert_eq!(matrix.run.completed_cells, 2);
        assert!(matrix.cells.iter().all(|cell| cell.status == "success"));

        drop(pool);
        let restarted = create_pool(&database).unwrap();
        let conn = restarted.get().unwrap();
        init_schema(&conn).unwrap();
        assert_eq!(
            crate::services::version::list(&conn, &prompt.id)
                .unwrap()
                .len(),
            2
        );
        assert_eq!(list_runs(&conn, &encryption).unwrap().len(), 3);
        assert_eq!(list_evaluation_runs(&conn).unwrap().len(), 1);
        assert_eq!(
            get_run(&conn, &encryption, &playground.id).unwrap().status,
            "success"
        );
    }

    #[test]
    fn label_rejects_invalid_label_action_foreign_and_unevaluated_revisions() {
        let (pool, _encryption, revision) = setup();
        let conn = pool.get().unwrap();
        let other = prompt::create(
            &conn,
            PromptCreate {
                title: "Other".into(),
                user_prompt: "body".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let other_revision = crate::services::version::list(&conn, &other.id)
            .unwrap()
            .pop()
            .unwrap();
        let labels_before = table_count(&conn, "prompt_labels");
        let history_before = table_count(&conn, "prompt_label_history");

        let invalid_label = move_label(
            &conn,
            &revision.prompt_id,
            "prod",
            &revision.id,
            "move",
            false,
        )
        .unwrap_err();
        assert_eq!(invalid_label.code_str(), "VALIDATION");

        let invalid_action = move_label(
            &conn,
            &revision.prompt_id,
            "candidate",
            &revision.id,
            "assign",
            false,
        )
        .unwrap_err();
        assert_eq!(invalid_action.code_str(), "VALIDATION");

        let foreign = move_label(
            &conn,
            &revision.prompt_id,
            "candidate",
            &other_revision.id,
            "move",
            false,
        )
        .unwrap_err();
        assert_eq!(foreign.code_str(), "NOT_FOUND");

        let unevaluated = move_label(
            &conn,
            &revision.prompt_id,
            "candidate",
            &revision.id,
            "move",
            false,
        )
        .unwrap_err();
        assert_eq!(unevaluated.code_str(), "VALIDATION");

        assert_eq!(table_count(&conn, "prompt_labels"), labels_before);
        assert_eq!(table_count(&conn, "prompt_label_history"), history_before);
    }

    #[test]
    fn label_history_keeps_the_latest_move_first_on_a_timestamp_tie() {
        let (pool, _, first) = setup();
        let conn = pool.get().unwrap();
        let second = crate::services::version::create(&conn, &first.prompt_id, None).unwrap();
        conn.execute(
            "INSERT INTO prompt_label_history
               (id,prompt_id,label,from_revision_id,to_revision_id,action,created_at)
             VALUES ('z',?1,'candidate',NULL,?2,'move',100),
                    ('a',?1,'candidate',?2,?3,'move',100)",
            params![first.prompt_id, first.id, second.id],
        )
        .unwrap();
        let history = label_history(&conn, &first.prompt_id).unwrap();
        assert_eq!(history[0].to_revision_id, second.id);
        assert_eq!(history[1].to_revision_id, first.id);
    }

    #[tokio::test]
    async fn label_move_and_rollback_append_history_without_rewriting_prompt_rows() {
        let (pool, encryption, first_revision) = setup();
        let (second_revision, profile, test_set, evaluator) = {
            let conn = pool.get().unwrap();
            let second_revision = crate::services::version::create(
                &conn,
                &first_revision.prompt_id,
                Some("candidate".into()),
            )
            .unwrap();
            let profile = mock_profile(&conn, &encryption);
            let test_set = named_case_set(&conn, "Labels", 1);
            let evaluator = evaluator(&conn, "Exact", "exact", json!({}));
            (second_revision, profile, test_set, evaluator)
        };
        run_matrix(
            &pool,
            &encryption,
            &DefaultProviderAdapter,
            EvaluationMatrixInput {
                test_set_id: test_set.id,
                prompt_revision_ids: vec![first_revision.id.clone(), second_revision.id.clone()],
                profile_revision_ids: vec![profile.id],
                evaluator_ids: vec![evaluator.id],
            },
            &CancellationToken::new(),
            &Sink,
        )
        .await
        .unwrap();

        let conn = pool.get().unwrap();
        let prompt_before = prompt::get(&conn, &first_revision.prompt_id).unwrap();
        let versions_before =
            crate::services::version::list(&conn, &first_revision.prompt_id).unwrap();
        let history_before = table_count(&conn, "prompt_label_history");

        move_label(
            &conn,
            &first_revision.prompt_id,
            "candidate",
            &first_revision.id,
            "move",
            false,
        )
        .unwrap();
        move_label(
            &conn,
            &first_revision.prompt_id,
            "candidate",
            &second_revision.id,
            "move",
            false,
        )
        .unwrap();
        let rolled = move_label(
            &conn,
            &first_revision.prompt_id,
            "candidate",
            &first_revision.id,
            "rollback",
            false,
        )
        .unwrap();
        assert_eq!(rolled.prompt_revision_id, first_revision.id);

        let history = label_history(&conn, &first_revision.prompt_id).unwrap();
        assert_eq!(history.len(), history_before as usize + 3);
        assert!(history.iter().any(|entry| entry.action == "rollback"));
        assert_eq!(
            prompt::get(&conn, &first_revision.prompt_id).unwrap(),
            prompt_before
        );
        assert_eq!(
            crate::services::version::list(&conn, &first_revision.prompt_id).unwrap(),
            versions_before
        );
    }

    #[tokio::test]
    async fn manual_result_stays_skipped_until_reviewed_and_rejects_bad_cells() {
        let (pool, encryption, revision) = setup();
        let missing = set_manual_result(
            &pool.get().unwrap(),
            "missing-cell",
            "missing-evaluator",
            true,
            "ok",
            false,
        )
        .unwrap_err();
        assert_eq!(missing.code_str(), "NOT_FOUND");

        let (profile, test_set, exact, manual) = {
            let conn = pool.get().unwrap();
            (
                mock_profile(&conn, &encryption),
                named_case_set(&conn, "Manual", 1),
                evaluator(&conn, "Exact", "exact", json!({})),
                evaluator(&conn, "Human", "manual", json!({})),
            )
        };
        let detail = run_matrix(
            &pool,
            &encryption,
            &DefaultProviderAdapter,
            EvaluationMatrixInput {
                test_set_id: test_set.id,
                prompt_revision_ids: vec![revision.id],
                profile_revision_ids: vec![profile.id],
                evaluator_ids: vec![exact.id.clone(), manual.id.clone()],
            },
            &CancellationToken::new(),
            &Sink,
        )
        .await
        .unwrap();
        let cell = &detail.cells[0];
        let manual_result = cell
            .results
            .iter()
            .find(|result| result.evaluator_id == manual.id)
            .unwrap();
        assert!(manual_result.skipped);
        assert_eq!(manual_result.passed, None);
        let results_before = cell.results.clone();

        let conn = pool.get().unwrap();
        let non_manual =
            set_manual_result(&conn, &cell.id, &exact.id, true, "ok", false).unwrap_err();
        assert_eq!(non_manual.code_str(), "VALIDATION");
        let unchanged = get_evaluation_run(&conn, &detail.run.id)
            .unwrap()
            .cells
            .into_iter()
            .find(|item| item.id == cell.id)
            .unwrap();
        assert_eq!(unchanged.results, results_before);

        let reviewed =
            set_manual_result(&conn, &cell.id, &manual.id, false, "Manual review", false).unwrap();
        let stored = reviewed
            .results
            .iter()
            .find(|result| result.evaluator_id == manual.id)
            .unwrap();
        assert!(!stored.skipped);
        assert_eq!(stored.passed, Some(false));
        drop(conn);

        let retry = retry_evaluation_run(
            &pool,
            &encryption,
            &DefaultProviderAdapter,
            &detail.run.id,
            &CancellationToken::new(),
            &Sink,
        )
        .await
        .unwrap();
        assert!(retry.cells[0].cache_hit);
        assert_eq!(retry.cells[0].prompt_run_id, cell.prompt_run_id);
        assert_eq!(retry.cells[0].results, results_before);
        assert_eq!(retry.run.failed_cells, 0);
        let saved = get_evaluation_run(&pool.get().unwrap(), &detail.run.id).unwrap();
        assert_eq!(saved.cells, [reviewed]);
    }

    #[tokio::test]
    async fn cancelled_run_and_matrix_cells_persist_cancelled() {
        let (pool, encryption, revision) = setup();
        let (profile, test_set, evaluator) = {
            let conn = pool.get().unwrap();
            (
                mock_profile(&conn, &encryption),
                named_case_set(&conn, "Cancel", 2),
                evaluator(&conn, "Exact", "exact", json!({})),
            )
        };
        let cancelled = CancellationToken::new();
        cancelled.cancel();
        let run = execute_run(
            &pool,
            &encryption,
            &DefaultProviderAdapter,
            PromptRunInput {
                prompt_revision_id: revision.id.clone(),
                profile_revision_id: profile.id.clone(),
                inputs: BTreeMap::from([("name".into(), "Ada".into())]),
                test_case_id: None,
            },
            None,
            &cancelled,
            &Sink,
        )
        .await
        .unwrap();
        assert_eq!(run.status, "cancelled");
        assert!(run.error.is_none());
        {
            let conn = pool.get().unwrap();
            let stored = get_run(&conn, &encryption, &run.id).unwrap();
            assert_eq!(stored.status, "cancelled");
            assert!(stored.error.is_none());
        }

        let token = CancellationToken::new();
        let detail = run_matrix(
            &pool,
            &encryption,
            &DefaultProviderAdapter,
            EvaluationMatrixInput {
                test_set_id: test_set.id,
                prompt_revision_ids: vec![revision.id],
                profile_revision_ids: vec![profile.id],
                evaluator_ids: vec![evaluator.id],
            },
            &token,
            &CancelOnFirstProgress {
                token: token.clone(),
            },
        )
        .await
        .unwrap();
        let persisted = {
            let conn = pool.get().unwrap();
            get_evaluation_run(&conn, &detail.run.id).unwrap()
        };
        assert_eq!(persisted.run.status, "cancelled");
        assert_eq!(
            persisted
                .cells
                .iter()
                .filter(|cell| cell.status == "success")
                .count(),
            1
        );
        assert_eq!(
            persisted
                .cells
                .iter()
                .filter(|cell| cell.status == "cancelled")
                .count(),
            1
        );
        assert!(persisted
            .cells
            .iter()
            .all(|cell| cell.status != "error" && cell.status != "running"));
    }

    fn assert_progress_matches_terminal(persisted: &EvaluationRunDetail, events: &[Progress]) {
        assert_eq!(events.len() as i64, persisted.run.completed_cells);
        for (index, (completed, total, cell_id, run_id)) in events.iter().enumerate() {
            assert_eq!(*run_id, persisted.run.id);
            assert_eq!(*total, persisted.run.total_cells);
            assert_eq!(*completed, index as i64 + 1);
            let cell = &persisted.cells[index];
            assert_eq!(cell.id, *cell_id);
            assert_ne!(cell.status, "running");
            assert_ne!(cell.status, "pending");
        }
    }

    #[tokio::test]
    async fn manual_review_does_not_count_or_accept_cancelled_unstarted_cells() {
        struct StopAfterFirst(CancellationToken);
        impl EvaluationEventSink for StopAfterFirst {
            fn emit_run_chunk(&self, _: &str, _: &str) {}
            fn emit_run_terminal(&self, _: &str, _: &str) {}
            fn emit_matrix_progress(&self, _: &str, _: i64, _: i64, _: &str) {
                self.0.cancel();
            }
        }
        let (pool, encryption, revision) = setup();
        let conn = pool.get().unwrap();
        let manual = evaluator(&conn, "Human", "manual", json!({}));
        let input = EvaluationMatrixInput {
            test_set_id: named_case_set(&conn, "Cancelled review", 3).id,
            prompt_revision_ids: vec![revision.id],
            profile_revision_ids: vec![mock_profile(&conn, &encryption).id],
            evaluator_ids: vec![
                evaluator(&conn, "Exact", "exact", json!({"value":"no"})).id,
                manual.id.clone(),
            ],
        };
        drop(conn);
        let stop = StopAfterFirst(CancellationToken::new());
        let detail = run_matrix(
            &pool,
            &encryption,
            &DefaultProviderAdapter,
            input,
            &stop.0,
            &stop,
        )
        .await
        .unwrap();
        let conn = pool.get().unwrap();
        let review = |index: usize, pass| {
            set_manual_result(
                &conn,
                &detail.cells[index].id,
                &manual.id,
                pass,
                MANUAL_REVIEW,
                false,
            )
        };
        assert_eq!(review(1, true).unwrap_err().code_str(), "VALIDATION");
        assert_eq!(get_evaluation_run(&conn, &detail.run.id).unwrap(), detail);
        for pass in [false, true] {
            review(0, pass).unwrap();
            let saved = get_evaluation_run(&conn, &detail.run.id).unwrap();
            assert_eq!((saved.run.completed_cells, saved.run.failed_cells), (1, 1));
            assert_eq!(saved.cells[0].results[1].passed, Some(pass));
            assert_eq!(saved.cells[1..], detail.cells[1..]);
        }
    }

    #[tokio::test]
    async fn matrix_cancel_between_child_terminal_and_cell_commit_is_durable() {
        struct Stop(CancellationToken);
        impl EvaluationEventSink for Stop {
            fn emit_run_chunk(&self, _: &str, _: &str) {}
            fn emit_run_terminal(&self, _: &str, status: &str) {
                assert_eq!(status, "success");
                self.0.cancel();
            }
            fn emit_matrix_progress(&self, _: &str, completed: i64, total: i64, _: &str) {
                assert_eq!((completed, total), (1, 1));
            }
        }
        let (pool, encryption, revision) = setup();
        let conn = pool.get().unwrap();
        let input = EvaluationMatrixInput {
            test_set_id: distinct_case_set(&conn, "Boundary", 1).id,
            prompt_revision_ids: vec![revision.id],
            profile_revision_ids: vec![mock_profile(&conn, &encryption).id],
            evaluator_ids: vec![evaluator(&conn, "Exact", "exact", json!({})).id],
        };
        drop(conn);
        let stop = Stop(CancellationToken::new());
        let result = run_matrix(
            &pool,
            &encryption,
            &DefaultProviderAdapter,
            input,
            &stop.0,
            &stop,
        )
        .await
        .unwrap();
        let conn = pool.get().unwrap();
        let saved = get_evaluation_run(&conn, &result.run.id).unwrap();
        assert_eq!(saved.run.status, "cancelled");
        assert_eq!((saved.run.completed_cells, saved.run.failed_cells), (1, 1));
        assert_eq!(saved.cells[0].status, "cancelled");
        assert!(saved.cells[0].results.is_empty());
        let child_id = saved.cells[0].prompt_run_id.as_ref().unwrap();
        assert_eq!(
            get_run(&conn, &encryption, child_id).unwrap().status,
            "success"
        );
    }

    #[tokio::test]
    async fn cancelled_only_cell_matrix_keeps_parent_cancelled() {
        let (pool, encryption, revision) = setup();
        let (profile, test_set, evaluator) = {
            let conn = pool.get().unwrap();
            (
                mock_profile(&conn, &encryption),
                distinct_case_set(&conn, "Only cell cancel", 1),
                evaluator(&conn, "Exact", "exact", json!({})),
            )
        };
        let pool = Arc::new(pool);
        let encryption = Arc::new(encryption);
        let (detail, events) = run_matrix_pausing_nth(
            Arc::clone(&pool),
            Arc::clone(&encryption),
            EvaluationMatrixInput {
                test_set_id: test_set.id,
                prompt_revision_ids: vec![revision.id],
                profile_revision_ids: vec![profile.id],
                evaluator_ids: vec![evaluator.id],
            },
            0,
            true,
        )
        .await;
        let persisted = {
            let conn = pool.get().unwrap();
            get_evaluation_run(&conn, &detail.run.id).unwrap()
        };
        assert_eq!(persisted.run.status, "cancelled");
        assert_eq!(persisted.cells.len(), 1);
        assert_eq!(persisted.cells[0].status, "cancelled");
        assert_eq!(persisted.run.completed_cells, 1);
        assert_eq!(persisted.run.failed_cells, 1);
        assert_eq!(persisted.run.total_cells, 1);
        let prompt_run_id = persisted.cells[0].prompt_run_id.as_ref().unwrap();
        let stored_run = {
            let conn = pool.get().unwrap();
            get_run(&conn, &encryption, prompt_run_id).unwrap()
        };
        assert_eq!(stored_run.status, "cancelled");
        assert_progress_matches_terminal(&persisted, &events);
        assert_eq!(events.last().unwrap().2, persisted.cells[0].id);
    }

    #[tokio::test]
    async fn cancelled_final_cell_matrix_keeps_parent_cancelled() {
        let (pool, encryption, revision) = setup();
        let (profile, test_set, evaluator) = {
            let conn = pool.get().unwrap();
            (
                mock_profile(&conn, &encryption),
                distinct_case_set(&conn, "Final cell cancel", 2),
                evaluator(&conn, "Exact", "exact", json!({})),
            )
        };
        let pool = Arc::new(pool);
        let encryption = Arc::new(encryption);
        let (detail, events) = run_matrix_pausing_nth(
            Arc::clone(&pool),
            Arc::clone(&encryption),
            EvaluationMatrixInput {
                test_set_id: test_set.id,
                prompt_revision_ids: vec![revision.id],
                profile_revision_ids: vec![profile.id],
                evaluator_ids: vec![evaluator.id],
            },
            1,
            true,
        )
        .await;
        let persisted = {
            let conn = pool.get().unwrap();
            get_evaluation_run(&conn, &detail.run.id).unwrap()
        };
        assert_eq!(persisted.run.status, "cancelled");
        assert_eq!(persisted.cells.len(), 2);
        assert_eq!(persisted.cells[0].status, "success");
        assert_eq!(persisted.cells[1].status, "cancelled");
        assert_eq!(persisted.run.completed_cells, 2);
        assert_eq!(persisted.run.failed_cells, 1);
        let first_run = persisted.cells[0].prompt_run_id.as_ref().unwrap();
        let last_run = persisted.cells[1].prompt_run_id.as_ref().unwrap();
        {
            let conn = pool.get().unwrap();
            assert_eq!(
                get_run(&conn, &encryption, first_run).unwrap().status,
                "success"
            );
            assert_eq!(
                get_run(&conn, &encryption, last_run).unwrap().status,
                "cancelled"
            );
        }
        assert_progress_matches_terminal(&persisted, &events);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].2, persisted.cells[0].id);
        assert_eq!(events[1].2, persisted.cells[1].id);
    }

    #[tokio::test]
    async fn uncancelled_paused_matrix_completes_success() {
        let (pool, encryption, revision) = setup();
        let (profile, test_set, evaluator) = {
            let conn = pool.get().unwrap();
            (
                mock_profile(&conn, &encryption),
                distinct_case_set(&conn, "Paused success", 2),
                evaluator(&conn, "Exact", "exact", json!({})),
            )
        };
        let pool = Arc::new(pool);
        let encryption = Arc::new(encryption);
        let (detail, events) = run_matrix_pausing_nth(
            Arc::clone(&pool),
            Arc::clone(&encryption),
            EvaluationMatrixInput {
                test_set_id: test_set.id,
                prompt_revision_ids: vec![revision.id],
                profile_revision_ids: vec![profile.id],
                evaluator_ids: vec![evaluator.id],
            },
            1,
            false,
        )
        .await;
        let persisted = {
            let conn = pool.get().unwrap();
            get_evaluation_run(&conn, &detail.run.id).unwrap()
        };
        assert_eq!(persisted.run.status, "success");
        assert_eq!(persisted.cells.len(), 2);
        assert!(persisted.cells.iter().all(|cell| cell.status == "success"));
        assert_eq!(persisted.run.completed_cells, 2);
        assert_eq!(persisted.run.failed_cells, 0);
        assert_progress_matches_terminal(&persisted, &events);
    }

    #[test]
    fn create_profile_with_credential_while_locked_is_unauthorized() {
        let pool = create_memory_pool().unwrap();
        let conn = pool.get().unwrap();
        init_schema(&conn).unwrap();
        let encryption = Mutex::new(EncryptionState::default());
        crate::services::security::set_master_password(&conn, &encryption, "password123").unwrap();
        crate::services::security::lock(&encryption).unwrap();
        let before = table_count(&conn, "execution_profile_revisions");

        let err = create_profile(
            &conn,
            &encryption,
            ExecutionProfileInput {
                profile_id: None,
                name: "Remote".into(),
                provider: "openai-compatible".into(),
                endpoint: Some("https://example.com/v1/chat/completions".into()),
                model: "model".into(),
                parameters: json!({}),
                credential: Some("secret-token".into()),
            },
        )
        .unwrap_err();
        assert_eq!(err.code_str(), "UNAUTHORIZED");
        assert_eq!(table_count(&conn, "execution_profile_revisions"), before);
    }

    #[tokio::test]
    async fn execute_run_with_credential_while_locked_is_unauthorized_and_writes_nothing() {
        let (pool, encryption, revision) = setup();
        let profile = {
            let conn = pool.get().unwrap();
            crate::services::security::set_master_password(&conn, &encryption, "password123")
                .unwrap();
            create_profile(
                &conn,
                &encryption,
                ExecutionProfileInput {
                    profile_id: None,
                    name: "Remote".into(),
                    provider: "openai-compatible".into(),
                    endpoint: Some("https://example.com/v1/chat/completions".into()),
                    model: "model".into(),
                    parameters: json!({}),
                    credential: Some("secret-token".into()),
                },
            )
            .unwrap()
        };
        crate::services::security::lock(&encryption).unwrap();
        let before = {
            let conn = pool.get().unwrap();
            table_count(&conn, "prompt_runs")
        };
        let err = execute_run(
            &pool,
            &encryption,
            &DefaultProviderAdapter,
            PromptRunInput {
                prompt_revision_id: revision.id,
                profile_revision_id: profile.id,
                inputs: BTreeMap::from([("name".into(), "Ada".into())]),
                test_case_id: None,
            },
            None,
            &CancellationToken::new(),
            &Sink,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code_str(), "UNAUTHORIZED");
        let after = {
            let conn = pool.get().unwrap();
            table_count(&conn, "prompt_runs")
        };
        assert_eq!(after, before);
    }

    #[tokio::test]
    async fn execute_run_blocks_loopback_openai_endpoint_without_network() {
        let (pool, encryption, revision) = setup();
        for endpoint in ["http://127.0.0.1/", "http://localhost/"] {
            let profile = {
                let conn = pool.get().unwrap();
                create_profile(
                    &conn,
                    &encryption,
                    ExecutionProfileInput {
                        profile_id: None,
                        name: format!("Blocked {endpoint}"),
                        provider: "openai-compatible".into(),
                        endpoint: Some(endpoint.into()),
                        model: "model".into(),
                        parameters: json!({}),
                        credential: None,
                    },
                )
                .unwrap()
            };
            let before = {
                let conn = pool.get().unwrap();
                table_count(&conn, "prompt_runs")
            };
            let err = execute_run(
                &pool,
                &encryption,
                &DefaultProviderAdapter,
                PromptRunInput {
                    prompt_revision_id: revision.id.clone(),
                    profile_revision_id: profile.id,
                    inputs: BTreeMap::from([("name".into(), "Ada".into())]),
                    test_case_id: None,
                },
                None,
                &CancellationToken::new(),
                &Sink,
            )
            .await
            .unwrap_err();
            assert_eq!(err.code_str(), "SSRF_BLOCKED");
            let after = {
                let conn = pool.get().unwrap();
                table_count(&conn, "prompt_runs")
            };
            assert_eq!(after, before);
        }
    }

    const DUMMY_EVAL_TOKEN: &str = "secret-token";
    const OPENAI_SSE_OK: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\ndata: {\"choices\":[{\"delta\":{\"content\":\"ok\"}}]}\n\ndata: [DONE]\n\n";

    fn http_redirect(location: &str) -> Vec<u8> {
        format!("HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\n\r\n")
            .into_bytes()
    }

    fn credentialed_openai(endpoint: String) -> ProviderRequest {
        ProviderRequest {
            provider: "openai-compatible".into(),
            endpoint: Some(endpoint),
            model: "model".into(),
            parameters: json!({}),
            credential: Some(DUMMY_EVAL_TOKEN.into()),
            messages: vec![PromptMessage {
                role: "user".into(),
                content: "Hi".into(),
            }],
        }
    }

    async fn execute_openai_redirect(endpoint: String) -> ProviderOutput {
        execute_openai(
            credentialed_openai(endpoint),
            &CancellationToken::new(),
            "redirect-auth",
            &Sink,
            true,
        )
        .await
        .unwrap()
    }

    async fn read_http_headers(socket: &mut tokio::net::TcpStream) -> Vec<u8> {
        let mut buf = Vec::new();
        let mut tmp = [0u8; 1024];
        loop {
            match tokio::io::AsyncReadExt::read(socket, &mut tmp).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    buf.extend_from_slice(&tmp[..n]);
                    if buf.windows(4).any(|window| window == b"\r\n\r\n") {
                        break;
                    }
                }
            }
        }
        buf
    }

    fn spawn_recorded_http_hops(
        listener: tokio::net::TcpListener,
        responses: Vec<Vec<u8>>,
    ) -> (
        tokio::sync::mpsc::UnboundedReceiver<Vec<u8>>,
        tokio::task::JoinHandle<()>,
    ) {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let handle = tokio::spawn(async move {
            for response in responses {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                let headers = read_http_headers(&mut socket).await;
                let _ = tokio::io::AsyncWriteExt::write_all(&mut socket, &response).await;
                let _ = tx.send(headers);
            }
        });
        (rx, handle)
    }

    async fn serve_recorded_http_hops(
        responses: Vec<Vec<u8>>,
    ) -> (
        std::net::SocketAddr,
        tokio::sync::mpsc::UnboundedReceiver<Vec<u8>>,
        tokio::task::JoinHandle<()>,
    ) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (rx, handle) = spawn_recorded_http_hops(listener, responses);
        (addr, rx, handle)
    }

    async fn serve_recorded_http(
        response: Vec<u8>,
    ) -> (
        std::net::SocketAddr,
        tokio::sync::mpsc::UnboundedReceiver<Vec<u8>>,
        tokio::task::JoinHandle<()>,
    ) {
        serve_recorded_http_hops(vec![response]).await
    }

    #[tokio::test]
    async fn playground_split_sse_emits_before_completion_and_finishes_on_done() {
        use tokio::io::AsyncWriteExt;
        struct Chunks(tokio::sync::mpsc::UnboundedSender<(String, String)>);
        impl EvaluationEventSink for Chunks {
            fn emit_run_chunk(&self, id: &str, chunk: &str) {
                self.0.send((id.into(), chunk.into())).unwrap();
            }
            fn emit_run_terminal(&self, _: &str, _: &str) {}
            fn emit_matrix_progress(&self, _: &str, _: i64, _: i64, _: &str) {}
        }

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}/chat", listener.local_addr().unwrap());
        let (send, mut events) = tokio::sync::mpsc::unbounded_channel();
        let mut request = tokio::spawn(async move {
            execute_openai(
                credentialed_openai(endpoint),
                &CancellationToken::new(),
                "split",
                &Chunks(send),
                true,
            )
            .await
        });
        tokio::time::timeout(Duration::from_secs(3), async {
            let (mut socket, _) = listener.accept().await.unwrap();
            read_http_headers(&mut socket).await;
            socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\ndata: {\"choices\":[{\"delta\":{\"content\":\"one\"}}]}\r\ndata: {\"choices\":[{\"delta\":{\"content\":\"\xe7").await.unwrap();
            assert_eq!(events.recv().await.unwrap(),("split".into(), "one".into()));
            assert!(events.try_recv().is_err());
            socket.write_all(b"\x95\x8c\"}}]}\n").await.unwrap();
            assert_eq!(events.recv().await.unwrap(),("split".into(), "界".into()));
            socket.write_all(b"data: {\"usage\":{\"total_tokens\":3}}\n\ndata: [DONE]\n\n").await.unwrap();
            let output = (&mut request).await.unwrap().unwrap();
            assert_eq!(output.content,"one界");
            assert_eq!(output.usage,Some(json!({"total_tokens":3})));
            drop(socket);
        }).await.expect("the event stream must not wait for connection teardown");
    }

    fn header_has_authorization(headers: &[u8]) -> bool {
        let text = String::from_utf8_lossy(headers).to_ascii_lowercase();
        text.contains("authorization:")
    }

    fn header_has_dummy_token(headers: &[u8]) -> bool {
        String::from_utf8_lossy(headers).contains(DUMMY_EVAL_TOKEN)
    }

    #[tokio::test]
    async fn execute_openai_omits_authorization_on_cross_host_redirect() {
        let (second_addr, mut second_rx, second_handle) =
            serve_recorded_http(OPENAI_SSE_OK.to_vec()).await;
        let location = format!(
            "http://localhost:{}/v1/chat/completions",
            second_addr.port()
        );
        let (first_addr, mut first_rx, first_handle) =
            serve_recorded_http(http_redirect(&location)).await;

        let output = execute_openai_redirect(format!(
            "http://127.0.0.1:{}/v1/chat/completions",
            first_addr.port()
        ))
        .await;
        assert_eq!(output.content, "ok");

        let first_headers = first_rx.recv().await.unwrap();
        let second_headers = second_rx.recv().await.unwrap();
        assert!(
            header_has_authorization(&first_headers) && header_has_dummy_token(&first_headers),
            "first hop must send Authorization, got {}",
            String::from_utf8_lossy(&first_headers)
        );
        assert!(
            !header_has_authorization(&second_headers) && !header_has_dummy_token(&second_headers),
            "cross-host hop must omit Authorization, got {}",
            String::from_utf8_lossy(&second_headers)
        );
        first_handle.abort();
        second_handle.abort();
    }

    #[tokio::test]
    async fn execute_openai_keeps_authorization_on_same_origin_redirect() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let location = format!("http://127.0.0.1:{}/v1/chat/completions", addr.port());
        let (mut rx, handle) = spawn_recorded_http_hops(
            listener,
            vec![http_redirect(&location), OPENAI_SSE_OK.to_vec()],
        );
        let output = execute_openai_redirect(format!(
            "http://127.0.0.1:{}/v1/chat/completions",
            addr.port()
        ))
        .await;
        assert_eq!(output.content, "ok");
        let first = rx.recv().await.unwrap();
        let second = rx.recv().await.unwrap();
        assert!(
            header_has_authorization(&first) && header_has_dummy_token(&first),
            "same-origin first hop must send Authorization, got {}",
            String::from_utf8_lossy(&first)
        );
        assert!(
            header_has_authorization(&second) && header_has_dummy_token(&second),
            "same-origin explicit-port hop must keep Authorization, got {}",
            String::from_utf8_lossy(&second)
        );
        handle.abort();
    }

    #[tokio::test]
    async fn execute_openai_omits_authorization_on_cross_port_redirect() {
        let (second_addr, mut second_rx, second_handle) =
            serve_recorded_http(OPENAI_SSE_OK.to_vec()).await;
        let location = format!(
            "http://127.0.0.1:{}/v1/chat/completions",
            second_addr.port()
        );
        let (first_addr, mut first_rx, first_handle) =
            serve_recorded_http(http_redirect(&location)).await;
        let output = execute_openai_redirect(format!(
            "http://127.0.0.1:{}/v1/chat/completions",
            first_addr.port()
        ))
        .await;
        assert_eq!(output.content, "ok");
        let first = first_rx.recv().await.unwrap();
        let second = second_rx.recv().await.unwrap();
        assert!(
            header_has_authorization(&first) && header_has_dummy_token(&first),
            "first hop must send Authorization, got {}",
            String::from_utf8_lossy(&first)
        );
        assert!(
            !header_has_authorization(&second) && !header_has_dummy_token(&second),
            "cross-port hop must omit Authorization, got {}",
            String::from_utf8_lossy(&second)
        );
        first_handle.abort();
        second_handle.abort();
    }

    #[tokio::test]
    async fn execute_openai_does_not_restore_authorization_on_a_b_b_redirect() {
        let listener_a = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let listener_b = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr_a = listener_a.local_addr().unwrap();
        let addr_b = listener_b.local_addr().unwrap();
        let to_b = format!("http://127.0.0.1:{}/first", addr_b.port());
        let to_b_path = format!("http://127.0.0.1:{}/second", addr_b.port());
        let (mut rx_a, handle_a) = spawn_recorded_http_hops(listener_a, vec![http_redirect(&to_b)]);
        let (mut rx_b, handle_b) = spawn_recorded_http_hops(
            listener_b,
            vec![http_redirect(&to_b_path), OPENAI_SSE_OK.to_vec()],
        );
        let output =
            execute_openai_redirect(format!("http://127.0.0.1:{}/start", addr_a.port())).await;
        assert_eq!(output.content, "ok");
        let hop_a = rx_a.recv().await.unwrap();
        let hop_b1 = rx_b.recv().await.unwrap();
        let hop_b2 = rx_b.recv().await.unwrap();
        assert!(
            header_has_authorization(&hop_a) && header_has_dummy_token(&hop_a),
            "first hop must send Authorization, got {}",
            String::from_utf8_lossy(&hop_a)
        );
        assert!(
            !header_has_authorization(&hop_b1) && !header_has_dummy_token(&hop_b1),
            "cross-port hop must omit Authorization, got {}",
            String::from_utf8_lossy(&hop_b1)
        );
        assert!(
            !header_has_authorization(&hop_b2) && !header_has_dummy_token(&hop_b2),
            "A-to-B-to-B must not restore Authorization, got {}",
            String::from_utf8_lossy(&hop_b2)
        );
        handle_a.abort();
        handle_b.abort();
    }

    #[tokio::test]
    async fn execute_openai_does_not_restore_authorization_on_a_b_a_redirect() {
        let listener_a = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let listener_b = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr_a = listener_a.local_addr().unwrap();
        let addr_b = listener_b.local_addr().unwrap();
        let to_b = format!("http://127.0.0.1:{}/b", addr_b.port());
        let to_a = format!("http://127.0.0.1:{}/final", addr_a.port());
        let (mut rx_a, handle_a) = spawn_recorded_http_hops(
            listener_a,
            vec![http_redirect(&to_b), OPENAI_SSE_OK.to_vec()],
        );
        let (mut rx_b, handle_b) = spawn_recorded_http_hops(listener_b, vec![http_redirect(&to_a)]);
        let output =
            execute_openai_redirect(format!("http://127.0.0.1:{}/start", addr_a.port())).await;
        assert_eq!(output.content, "ok");
        let hop_a1 = rx_a.recv().await.unwrap();
        let hop_b = rx_b.recv().await.unwrap();
        let hop_a2 = rx_a.recv().await.unwrap();
        assert!(
            header_has_authorization(&hop_a1) && header_has_dummy_token(&hop_a1),
            "first hop must send Authorization, got {}",
            String::from_utf8_lossy(&hop_a1)
        );
        assert!(
            !header_has_authorization(&hop_b) && !header_has_dummy_token(&hop_b),
            "cross-port hop must omit Authorization, got {}",
            String::from_utf8_lossy(&hop_b)
        );
        assert!(
            !header_has_authorization(&hop_a2) && !header_has_dummy_token(&hop_a2),
            "A-to-B-to-A must not restore Authorization, got {}",
            String::from_utf8_lossy(&hop_a2)
        );
        handle_a.abort();
        handle_b.abort();
    }

    #[test]
    fn matrix_case_edits_reject_invalid_rows_and_round_trip_in_display_order() {
        let (pool, _, _) = setup();
        let conn = pool.get().unwrap();
        let original = distinct_case_set(&conn, "Cases", 2);
        let mut edit: TestSetInput =
            serde_json::from_str(&export_test_set(&conn, &original.id).unwrap()).unwrap();
        edit.name = "Reordered".into();
        edit.cases.reverse();
        edit.cases[0].annotations = json!({"notes": ["first", "第二"]});
        edit.cases[0].expected_output = Some("  one\n".into());
        edit.cases[1].expected_output = None;
        let mut invalid = edit.clone();
        invalid.cases[1].inputs.insert("  ".into(), "bad".into());
        assert_eq!(
            save_test_set(&conn, invalid).unwrap_err().code_str(),
            "VALIDATION"
        );
        for bad_id in [Some("".into()), edit.cases[0].id.clone()] {
            let mut invalid = edit.clone();
            invalid.cases[1].id = bad_id;
            assert_eq!(
                save_test_set(&conn, invalid).unwrap_err().code_str(),
                "VALIDATION"
            );
        }
        let mut invalid = serde_json::to_value(&original).unwrap();
        invalid["cases"][1]["inputs"] = json!({"name":false});
        assert_eq!(
            import_test_set(&conn, &invalid.to_string())
                .unwrap_err()
                .code_str(),
            "VALIDATION"
        );
        assert_eq!(
            list_test_sets(&conn).unwrap().as_slice(),
            std::slice::from_ref(&original)
        );

        let edited = save_test_set(&conn, edit).unwrap();
        assert_eq!(edited.cases[0].id, original.cases[1].id);
        let imported =
            import_test_set(&conn, &export_test_set(&conn, &edited.id).unwrap()).unwrap();
        assert_ne!(imported.id, edited.id);
        assert_eq!(imported.cases.len(), 2);
        assert_eq!(imported.cases[0].inputs["name"], "Ada-1");
        assert_eq!(
            imported.cases[0].annotations,
            json!({"notes": ["first", "第二"]})
        );
        assert_eq!(
            imported.cases[0].expected_output.as_deref(),
            Some("  one\n")
        );
        assert_eq!(imported.cases[1].inputs["name"], "Ada-0");
        assert_eq!(imported.cases[1].expected_output, None);
        assert_ne!(imported.cases[0].id, edited.cases[0].id);
    }

    #[tokio::test]
    async fn evaluation_input_validation_writes_nothing() {
        let (pool, encryption, revision) = setup();
        let conn = pool.get().unwrap();
        let sets_before = table_count(&conn, "test_sets");
        let cases_before = table_count(&conn, "test_cases");
        let evaluators_before = table_count(&conn, "evaluator_configs");
        let profiles_before = table_count(&conn, "execution_profile_revisions");
        let runs_before = table_count(&conn, "evaluation_runs");
        let cells_before = table_count(&conn, "evaluation_cells");

        let empty_name = save_test_set(
            &conn,
            TestSetInput {
                id: None,
                name: "  ".into(),
                cases: vec![],
            },
        )
        .unwrap_err();
        assert_eq!(empty_name.code_str(), "VALIDATION");

        let too_many = save_test_set(
            &conn,
            TestSetInput {
                id: None,
                name: "Huge".into(),
                cases: (0..1001)
                    .map(|index| TestCaseInput {
                        id: None,
                        name: format!("c{index}"),
                        inputs: BTreeMap::new(),
                        expected_output: None,
                        annotations: json!({}),
                    })
                    .collect(),
            },
        )
        .unwrap_err();
        assert_eq!(too_many.code_str(), "VALIDATION");

        let empty_case = save_test_set(
            &conn,
            TestSetInput {
                id: None,
                name: "Cases".into(),
                cases: vec![TestCaseInput {
                    id: None,
                    name: " ".into(),
                    inputs: BTreeMap::new(),
                    expected_output: None,
                    annotations: json!({}),
                }],
            },
        )
        .unwrap_err();
        assert_eq!(empty_case.code_str(), "VALIDATION");

        let bad_annotations = save_test_set(
            &conn,
            TestSetInput {
                id: None,
                name: "Cases".into(),
                cases: vec![TestCaseInput {
                    id: None,
                    name: "One".into(),
                    inputs: BTreeMap::new(),
                    expected_output: None,
                    annotations: json!([]),
                }],
            },
        )
        .unwrap_err();
        assert_eq!(bad_annotations.code_str(), "VALIDATION");

        let empty_import = import_test_set(
            &conn,
            r#"{"id":"x","name":"","cases":[],"createdAt":"2026-01-01T00:00:00.000Z","updatedAt":"2026-01-01T00:00:00.000Z"}"#,
        )
        .unwrap_err();
        assert_eq!(empty_import.code_str(), "VALIDATION");

        let bad_kind = create_evaluator(
            &conn,
            EvaluatorInput {
                name: "Odd".into(),
                kind: "llm-judge".into(),
                config: json!({}),
            },
        )
        .unwrap_err();
        assert_eq!(bad_kind.code_str(), "VALIDATION");

        let bad_regex = create_evaluator(
            &conn,
            EvaluatorInput {
                name: "Regex".into(),
                kind: "regex".into(),
                config: json!({ "pattern": "(" }),
            },
        )
        .unwrap_err();
        assert_eq!(bad_regex.code_str(), "VALIDATION");
        for (kind, config) in [
            ("regex", json!({})),
            ("regex", json!({"pattern":""})),
            ("regex", json!({"pattern":42})),
            ("numeric", json!({})),
            ("numeric", json!({"threshold":"2"})),
            ("numeric", json!({"threshold":2,"operator":"bad"})),
            ("numeric", json!({"threshold":2,"operator":false})),
            ("exact", json!({"value":42})),
            ("contains", json!({"value":[] })),
        ] {
            let error = create_evaluator(
                &conn,
                EvaluatorInput {
                    name: "Invalid".into(),
                    kind: kind.into(),
                    config,
                },
            )
            .unwrap_err();
            assert_eq!(error.code_str(), "VALIDATION");
        }

        let empty_profile = create_profile(
            &conn,
            &encryption,
            ExecutionProfileInput {
                profile_id: None,
                name: " ".into(),
                provider: "mock".into(),
                endpoint: None,
                model: "deterministic".into(),
                parameters: json!({}),
                credential: None,
            },
        )
        .unwrap_err();
        assert_eq!(empty_profile.code_str(), "VALIDATION");

        assert_eq!(table_count(&conn, "test_sets"), sets_before);
        assert_eq!(table_count(&conn, "test_cases"), cases_before);
        assert_eq!(table_count(&conn, "evaluator_configs"), evaluators_before);
        assert_eq!(
            table_count(&conn, "execution_profile_revisions"),
            profiles_before
        );

        drop(conn);
        let empty_ids = run_matrix(
            &pool,
            &encryption,
            &DefaultProviderAdapter,
            EvaluationMatrixInput {
                test_set_id: "missing".into(),
                prompt_revision_ids: vec![],
                profile_revision_ids: vec![],
                evaluator_ids: vec![],
            },
            &CancellationToken::new(),
            &Sink,
        )
        .await
        .unwrap_err();
        assert_eq!(empty_ids.code_str(), "VALIDATION");

        let empty_set_id = {
            let conn = pool.get().unwrap();
            save_test_set(
                &conn,
                TestSetInput {
                    id: None,
                    name: "Empty".into(),
                    cases: vec![],
                },
            )
            .unwrap()
            .id
        };
        let empty_set = run_matrix(
            &pool,
            &encryption,
            &DefaultProviderAdapter,
            EvaluationMatrixInput {
                test_set_id: empty_set_id,
                prompt_revision_ids: vec![revision.id],
                profile_revision_ids: vec!["profile".into()],
                evaluator_ids: vec!["evaluator".into()],
            },
            &CancellationToken::new(),
            &Sink,
        )
        .await
        .unwrap_err();
        assert_eq!(empty_set.code_str(), "VALIDATION");

        let conn = pool.get().unwrap();
        assert_eq!(table_count(&conn, "evaluation_runs"), runs_before);
        assert_eq!(table_count(&conn, "evaluation_cells"), cells_before);
    }

    #[tokio::test]
    #[ignore = "requires explicit PROMPTHUB_LIVE_OPENAI_* environment variables"]
    async fn live_openai_compatible_smoke() {
        let endpoint = std::env::var("PROMPTHUB_LIVE_OPENAI_ENDPOINT")
            .expect("PROMPTHUB_LIVE_OPENAI_ENDPOINT is required");
        let model = std::env::var("PROMPTHUB_LIVE_OPENAI_MODEL")
            .expect("PROMPTHUB_LIVE_OPENAI_MODEL is required");
        let credential = std::env::var("PROMPTHUB_LIVE_OPENAI_API_KEY").ok();
        let output = execute_openai(
            ProviderRequest {
                provider: "openai-compatible".into(),
                endpoint: Some(endpoint),
                model,
                parameters: json!({}),
                credential,
                messages: vec![PromptMessage {
                    role: "user".into(),
                    content: "Reply with OK.".into(),
                }],
            },
            &CancellationToken::new(),
            "live-smoke",
            &Sink,
            false,
        )
        .await
        .unwrap();
        assert!(!output.content.trim().is_empty());
    }

    #[tokio::test]
    async fn private_run_payloads_are_encrypted_redacted_while_locked_and_rekeyed() {
        let pool = create_memory_pool().unwrap();
        let encryption = Mutex::new(EncryptionState::default());
        let (revision, profile) = {
            let conn = pool.get().unwrap();
            init_schema(&conn).unwrap();
            crate::services::security::set_master_password(&conn, &encryption, "old-password")
                .unwrap();
            let prompt = prompt::create_secure(
                &conn,
                &encryption,
                PromptCreate {
                    title: "Private chat".into(),
                    user_prompt: "classified body {{name}}".into(),
                    variables: Some(vec![Variable {
                        name: "name".into(),
                        r#type: "text".into(),
                        label: None,
                        default_value: None,
                        options: None,
                        required: true,
                    }]),
                    is_private: Some(true),
                    ..Default::default()
                },
            )
            .unwrap();
            let revision = crate::services::version::list(&conn, &prompt.id)
                .unwrap()
                .pop()
                .unwrap();
            let profile = create_profile(
                &conn,
                &encryption,
                ExecutionProfileInput {
                    profile_id: None,
                    name: "Mock".into(),
                    provider: "mock".into(),
                    endpoint: None,
                    model: "deterministic".into(),
                    parameters: json!({ "response": "classified-output" }),
                    credential: None,
                },
            )
            .unwrap();
            (revision, profile)
        };

        let run = execute_run(
            &pool,
            &encryption,
            &DefaultProviderAdapter,
            PromptRunInput {
                prompt_revision_id: revision.id.clone(),
                profile_revision_id: profile.id.clone(),
                inputs: BTreeMap::from([("name".into(), "Ada".into())]),
                test_case_id: None,
            },
            None,
            &CancellationToken::new(),
            &Sink,
        )
        .await
        .unwrap();
        assert_eq!(run.output.as_deref(), Some("classified-output"));
        assert_eq!(run.inputs.get("name").map(String::as_str), Some("Ada"));

        let conn = pool.get().unwrap();
        let (inputs, rendered, output): (String, String, Option<String>) = conn
            .query_row(
                "SELECT inputs, rendered_messages, output FROM prompt_runs WHERE id = ?1",
                [&run.id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert!(inputs.starts_with("ENC::"));
        assert!(rendered.starts_with("ENC::"));
        assert!(output.as_deref().unwrap().starts_with("ENC::"));
        assert!(!inputs.contains("Ada"));
        assert!(!rendered.contains("classified body"));
        assert!(!output.as_deref().unwrap().contains("classified-output"));

        crate::services::security::lock(&encryption).unwrap();
        let listed = list_runs(&conn, &encryption).unwrap();
        let locked_run = listed.iter().find(|item| item.id == run.id).unwrap();
        assert!(locked_run.inputs.is_empty());
        assert!(locked_run.rendered_messages.is_empty());
        assert!(locked_run.output.is_none());
        assert!(!serde_json::to_string(locked_run)
            .unwrap()
            .contains("classified-output"));
        let got = get_run(&conn, &encryption, &run.id).unwrap();
        assert!(got.inputs.is_empty());
        assert!(got.output.is_none());

        crate::services::security::unlock(&conn, &encryption, "old-password").unwrap();
        let old_key = crate::services::security::unlocked_key(&encryption)
            .unwrap()
            .unwrap();
        crate::services::security::change_master_password(
            &conn,
            &encryption,
            "old-password",
            "new-password",
        )
        .unwrap();
        let new_key = crate::services::security::unlocked_key(&encryption)
            .unwrap()
            .unwrap();
        let output: String = conn
            .query_row(
                "SELECT output FROM prompt_runs WHERE id = ?1",
                [&run.id],
                |row| row.get(0),
            )
            .unwrap();
        assert!(crate::services::security::decrypt(&output, &old_key).is_err());
        assert_eq!(
            crate::services::security::decrypt(&output, &new_key).unwrap(),
            "classified-output"
        );
        let opened = get_run(&conn, &encryption, &run.id).unwrap();
        assert_eq!(opened.output.as_deref(), Some("classified-output"));
        assert_eq!(opened.inputs.get("name").map(String::as_str), Some("Ada"));
    }

    struct PauseAdapter {
        entered: Arc<tokio::sync::Barrier>,
        release: Arc<tokio::sync::Barrier>,
        output: String,
        guard_free: Arc<AtomicBool>,
        encryption: Arc<Mutex<EncryptionState>>,
    }

    impl ProviderAdapter for PauseAdapter {
        fn execute<'a>(
            &'a self,
            _request: ProviderRequest,
            _cancel: &'a CancellationToken,
            run_id: &'a str,
            sink: &'a dyn EvaluationEventSink,
        ) -> Pin<Box<dyn Future<Output = Result<ProviderOutput, AppError>> + Send + 'a>> {
            Box::pin(async move {
                let free = match self.encryption.try_lock() {
                    Ok(guard) => {
                        drop(guard);
                        true
                    }
                    Err(_) => false,
                };
                self.guard_free.store(free, Ordering::SeqCst);
                self.entered.wait().await;
                self.release.wait().await;
                sink.emit_run_chunk(run_id, &self.output);
                Ok(ProviderOutput {
                    content: self.output.clone(),
                    usage: None,
                })
            })
        }
    }

    #[derive(Default)]
    struct TerminalSink(Mutex<Vec<(String, String)>>);

    impl EvaluationEventSink for TerminalSink {
        fn emit_run_chunk(&self, _run_id: &str, _chunk: &str) {}
        fn emit_run_terminal(&self, run_id: &str, status: &str) {
            self.0
                .lock()
                .unwrap()
                .push((run_id.to_string(), status.to_string()));
        }
        fn emit_matrix_progress(&self, _id: &str, _completed: i64, _total: i64, _cell: &str) {}
    }

    fn setup_private_chat(
        password: &str,
    ) -> (
        DbPool,
        Mutex<EncryptionState>,
        PromptVersion,
        ExecutionProfileRevision,
    ) {
        let pool = create_memory_pool().unwrap();
        let encryption = Mutex::new(EncryptionState::default());
        let conn = pool.get().unwrap();
        init_schema(&conn).unwrap();
        crate::services::security::set_master_password(&conn, &encryption, password).unwrap();
        let prompt = prompt::create_secure(
            &conn,
            &encryption,
            PromptCreate {
                title: "Private chat".into(),
                user_prompt: "classified body {{name}}".into(),
                variables: Some(vec![Variable {
                    name: "name".into(),
                    r#type: "text".into(),
                    label: None,
                    default_value: None,
                    options: None,
                    required: true,
                }]),
                is_private: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        let revision = crate::services::version::list(&conn, &prompt.id)
            .unwrap()
            .pop()
            .unwrap();
        let profile = create_profile(
            &conn,
            &encryption,
            ExecutionProfileInput {
                profile_id: None,
                name: "Mock".into(),
                provider: "mock".into(),
                endpoint: None,
                model: "deterministic".into(),
                parameters: json!({ "response": "classified-output" }),
                credential: None,
            },
        )
        .unwrap();
        drop(conn);
        (pool, encryption, revision, profile)
    }

    fn raw_private_run_fields(
        conn: &Connection,
        id: &str,
    ) -> (String, String, Option<String>, String, Option<String>) {
        conn.query_row(
            "SELECT inputs, rendered_messages, output, status, error FROM prompt_runs WHERE id = ?1",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)),
        )
        .unwrap()
    }

    #[tokio::test]
    async fn private_run_survives_password_rotation_during_provider_await() {
        let (pool, encryption, revision, profile) = setup_private_chat("old-password");
        let pool = Arc::new(pool);
        let encryption = Arc::new(encryption);
        let entered = Arc::new(tokio::sync::Barrier::new(2));
        let release = Arc::new(tokio::sync::Barrier::new(2));
        let guard_free = Arc::new(AtomicBool::new(false));
        let adapter = PauseAdapter {
            entered: Arc::clone(&entered),
            release: Arc::clone(&release),
            output: "classified-output".into(),
            guard_free: Arc::clone(&guard_free),
            encryption: Arc::clone(&encryption),
        };
        let task = {
            let pool = Arc::clone(&pool);
            let encryption = Arc::clone(&encryption);
            tokio::spawn(async move {
                execute_run(
                    &pool,
                    &encryption,
                    &adapter,
                    PromptRunInput {
                        prompt_revision_id: revision.id,
                        profile_revision_id: profile.id,
                        inputs: BTreeMap::from([("name".into(), "Ada".into())]),
                        test_case_id: None,
                    },
                    None,
                    &CancellationToken::new(),
                    &Sink,
                )
                .await
            })
        };
        entered.wait().await;
        {
            let pool = Arc::clone(&pool);
            let encryption = Arc::clone(&encryption);
            tokio::task::spawn_blocking(move || {
                let conn = pool.get().unwrap();
                crate::services::security::change_master_password(
                    &conn,
                    &encryption,
                    "old-password",
                    "new-password",
                )
            })
            .await
            .unwrap()
            .unwrap();
        }
        assert!(
            guard_free.load(Ordering::SeqCst),
            "encryption guard must not span provider await"
        );
        release.wait().await;
        let run = task.await.unwrap().unwrap();
        assert_eq!(run.output.as_deref(), Some("classified-output"));
        assert_eq!(run.inputs.get("name").map(String::as_str), Some("Ada"));
        assert!(run
            .rendered_messages
            .iter()
            .any(|message| message.content.contains("classified body")));

        let conn = pool.get().unwrap();
        let (inputs, rendered, output, status, _error) = raw_private_run_fields(&conn, &run.id);
        assert_eq!(status, "success");
        let new_key = crate::services::security::unlocked_key(&encryption)
            .unwrap()
            .unwrap();
        assert!(inputs.starts_with("ENC::"));
        assert!(rendered.starts_with("ENC::"));
        assert!(output.as_deref().unwrap().starts_with("ENC::"));
        assert!(crate::services::security::decrypt(&inputs, &new_key)
            .unwrap()
            .contains("Ada"));
        assert!(crate::services::security::decrypt(&rendered, &new_key)
            .unwrap()
            .contains("classified body"));
        assert_eq!(
            crate::services::security::decrypt(output.as_deref().unwrap(), &new_key).unwrap(),
            "classified-output"
        );

        crate::services::security::lock(&encryption).unwrap();
        crate::services::security::unlock(&conn, &encryption, "new-password").unwrap();
        let opened = get_run(&conn, &encryption, &run.id).unwrap();
        assert_eq!(opened.output.as_deref(), Some("classified-output"));
        assert_eq!(opened.inputs.get("name").map(String::as_str), Some("Ada"));
        assert!(opened
            .rendered_messages
            .iter()
            .any(|message| message.content.contains("classified body")));
    }

    #[tokio::test]
    async fn private_run_insert_and_commit_do_not_hold_encryption_guard_across_provider_await() {
        let (pool, encryption, revision, profile) = setup_private_chat("old-password");
        let pool = Arc::new(pool);
        let encryption = Arc::new(encryption);
        let entered = Arc::new(tokio::sync::Barrier::new(2));
        let release = Arc::new(tokio::sync::Barrier::new(2));
        let guard_free = Arc::new(AtomicBool::new(false));
        let adapter = PauseAdapter {
            entered: Arc::clone(&entered),
            release: Arc::clone(&release),
            output: "classified-output".into(),
            guard_free: Arc::clone(&guard_free),
            encryption: Arc::clone(&encryption),
        };
        let task = {
            let pool = Arc::clone(&pool);
            let encryption = Arc::clone(&encryption);
            tokio::spawn(async move {
                execute_run(
                    &pool,
                    &encryption,
                    &adapter,
                    PromptRunInput {
                        prompt_revision_id: revision.id,
                        profile_revision_id: profile.id,
                        inputs: BTreeMap::from([("name".into(), "Ada".into())]),
                        test_case_id: None,
                    },
                    None,
                    &CancellationToken::new(),
                    &Sink,
                )
                .await
            })
        };
        entered.wait().await;
        assert!(
            guard_free.load(Ordering::SeqCst),
            "private insert must release the encryption guard before provider await"
        );
        let rotated = {
            let pool = Arc::clone(&pool);
            let encryption = Arc::clone(&encryption);
            tokio::task::spawn_blocking(move || {
                let conn = pool.get().unwrap();
                crate::services::security::change_master_password(
                    &conn,
                    &encryption,
                    "old-password",
                    "new-password",
                )
            })
        };
        rotated.await.unwrap().unwrap();
        release.wait().await;
        let run = task.await.unwrap().unwrap();
        let conn = pool.get().unwrap();
        let key = crate::services::security::unlocked_key(&encryption)
            .unwrap()
            .unwrap();
        let (inputs, rendered, output, _, _) = raw_private_run_fields(&conn, &run.id);
        assert!(crate::services::security::decrypt(&inputs, &key)
            .unwrap()
            .contains("Ada"));
        assert!(crate::services::security::decrypt(&rendered, &key)
            .unwrap()
            .contains("classified body"));
        assert_eq!(
            crate::services::security::decrypt(output.as_deref().unwrap(), &key).unwrap(),
            "classified-output"
        );
    }

    #[tokio::test]
    async fn private_run_locked_completion_discards_result_and_rotation_rollback_preserves_access()
    {
        let (pool, encryption, revision, profile) = setup_private_chat("old-password");
        let pool = Arc::new(pool);
        let encryption = Arc::new(encryption);
        let entered = Arc::new(tokio::sync::Barrier::new(2));
        let release = Arc::new(tokio::sync::Barrier::new(2));
        let guard_free = Arc::new(AtomicBool::new(false));
        let terminals = Arc::new(TerminalSink::default());
        let adapter = PauseAdapter {
            entered: Arc::clone(&entered),
            release: Arc::clone(&release),
            output: "classified-output".into(),
            guard_free: Arc::clone(&guard_free),
            encryption: Arc::clone(&encryption),
        };
        let task = {
            let pool = Arc::clone(&pool);
            let encryption = Arc::clone(&encryption);
            let terminals = Arc::clone(&terminals);
            tokio::spawn(async move {
                execute_run(
                    &pool,
                    &encryption,
                    &adapter,
                    PromptRunInput {
                        prompt_revision_id: revision.id,
                        profile_revision_id: profile.id,
                        inputs: BTreeMap::from([("name".into(), "Ada".into())]),
                        test_case_id: None,
                    },
                    None,
                    &CancellationToken::new(),
                    terminals.as_ref(),
                )
                .await
            })
        };
        entered.wait().await;
        crate::services::security::lock(&encryption).unwrap();
        release.wait().await;
        let err = task.await.unwrap().unwrap_err();
        assert_eq!(err.code_str(), "LOCKED");

        let conn = pool.get().unwrap();
        let run_id: String = conn
            .query_row("SELECT id FROM prompt_runs", [], |row| row.get(0))
            .unwrap();
        let (inputs, rendered, output, status, error) = raw_private_run_fields(&conn, &run_id);
        assert_eq!(status, "error");
        assert!(output.is_none());
        assert_eq!(
            error.as_deref(),
            Some("unlock the library before storing evaluation results")
        );
        assert!(!inputs.contains("Ada"));
        assert!(!rendered.contains("classified body"));
        assert!(!inputs.contains("classified-output"));
        let recorded = terminals.0.lock().unwrap().clone();
        assert_eq!(recorded, vec![(run_id.clone(), "error".to_string())]);

        crate::services::security::unlock(&conn, &encryption, "old-password").unwrap();
        let before = crate::services::security::unlocked_key(&encryption)
            .unwrap()
            .unwrap();
        let rollback = crate::services::security::change_master_password(
            &conn,
            &encryption,
            "wrong-password",
            "new-password",
        )
        .unwrap_err();
        assert_eq!(rollback.code_str(), "UNAUTHORIZED");
        let after = crate::services::security::unlocked_key(&encryption)
            .unwrap()
            .unwrap();
        assert_eq!(before, after);
        let opened = get_run(&conn, &encryption, &run_id).unwrap();
        assert_eq!(opened.status, "error");
        assert!(opened.output.is_none());
        assert_eq!(opened.inputs.get("name").map(String::as_str), Some("Ada"));
        assert!(opened
            .rendered_messages
            .iter()
            .any(|message| message.content.contains("classified body")));
        assert!(!crate::services::security::decrypt(&inputs, &after)
            .unwrap()
            .contains("classified-output"));
    }
}
