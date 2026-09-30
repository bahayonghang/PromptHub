use crate::error::{AppError, CommandResult};
use crate::models::*;
use crate::services::evaluation::{self, DefaultProviderAdapter};
use crate::state::{AppState, OperationLease};

use super::{conn, ensure_ready, events::TauriEvaluationEventSink, into_command, read_conn};
use tauri::Manager;

#[tauri::command(rename = "evaluation.profileList")]
pub fn profile_list(
    state: tauri::State<'_, AppState>,
) -> CommandResult<Vec<ExecutionProfileRevision>> {
    into_command(read_conn(&state).and_then(|conn| evaluation::list_profiles(&conn)))
}

#[tauri::command(rename = "evaluation.profileSave")]
pub fn profile_save(
    input: ExecutionProfileInput,
    state: tauri::State<'_, AppState>,
) -> CommandResult<ExecutionProfileRevision> {
    into_command(
        conn(&state).and_then(|conn| evaluation::create_profile(&conn, &state.encryption, input)),
    )
}

#[tauri::command(rename = "evaluation.render")]
pub fn render(
    prompt_revision_id: String,
    inputs: std::collections::BTreeMap<String, String>,
    state: tauri::State<'_, AppState>,
) -> CommandResult<RenderedPrompt> {
    into_command(read_conn(&state).and_then(|conn| {
        evaluation::render_prompt(&conn, &state.encryption, &prompt_revision_id, &inputs)
    }))
}

#[tauri::command(rename = "evaluation.run")]
pub async fn run<R: tauri::Runtime>(
    request_id: String,
    input: PromptRunInput,
    app: tauri::AppHandle<R>,
) -> CommandResult<PromptRun> {
    let state = app.state::<AppState>();
    if let Err(error) = ensure_ready(&state) {
        return CommandResult::Err(error);
    }
    if request_id.trim().is_empty() {
        return CommandResult::Err(AppError::validation("requestId is required"));
    }
    let context = match async_context(&state) {
        Ok(pool) => pool,
        Err(error) => return CommandResult::Err(error),
    };
    let request = match state.register_owned_request(&request_id) {
        Ok(token) => token,
        Err(error) => return CommandResult::Err(error),
    };
    let sink = TauriEvaluationEventSink::new(app.clone(), request_id.clone());
    let result = evaluation::execute_run(
        &context.pool,
        &state.encryption,
        &DefaultProviderAdapter,
        input,
        None,
        &request.handle,
        &sink,
    )
    .await;
    drop(request);
    result.into()
}

#[tauri::command(rename = "evaluation.runList")]
pub fn run_list(state: tauri::State<'_, AppState>) -> CommandResult<Vec<PromptRun>> {
    into_command(read_conn(&state).and_then(|conn| evaluation::list_runs(&conn, &state.encryption)))
}

#[tauri::command(rename = "evaluation.runGet")]
pub fn run_get(id: String, state: tauri::State<'_, AppState>) -> CommandResult<PromptRun> {
    into_command(
        read_conn(&state).and_then(|conn| evaluation::get_run(&conn, &state.encryption, &id)),
    )
}

#[tauri::command(rename = "evaluation.cancel")]
pub fn cancel(request_id: String, state: tauri::State<'_, AppState>) -> CommandResult<()> {
    match ensure_ready(&state) {
        Ok(()) => match state.cancel_request(&request_id) {
            Ok(true) => CommandResult::Ok(()),
            Ok(false) => CommandResult::Err(AppError::not_found(format!(
                "evaluation request `{request_id}` is not active"
            ))),
            Err(error) => CommandResult::Err(error),
        },
        Err(error) => CommandResult::Err(error),
    }
}

#[tauri::command(rename = "evaluation.testSetList")]
pub fn test_set_list(state: tauri::State<'_, AppState>) -> CommandResult<Vec<TestSet>> {
    into_command(read_conn(&state).and_then(|conn| evaluation::list_test_sets(&conn)))
}

#[tauri::command(rename = "evaluation.testSetSave")]
pub fn test_set_save(
    input: TestSetInput,
    state: tauri::State<'_, AppState>,
) -> CommandResult<TestSet> {
    into_command(conn(&state).and_then(|conn| evaluation::save_test_set(&conn, input)))
}

#[tauri::command(rename = "evaluation.testSetExport")]
pub fn test_set_export(id: String, state: tauri::State<'_, AppState>) -> CommandResult<String> {
    into_command(read_conn(&state).and_then(|conn| evaluation::export_test_set(&conn, &id)))
}

#[tauri::command(rename = "evaluation.testSetImport")]
pub fn test_set_import(json: String, state: tauri::State<'_, AppState>) -> CommandResult<TestSet> {
    into_command(conn(&state).and_then(|conn| evaluation::import_test_set(&conn, &json)))
}

#[tauri::command(rename = "evaluation.evaluatorList")]
pub fn evaluator_list(state: tauri::State<'_, AppState>) -> CommandResult<Vec<EvaluatorConfig>> {
    into_command(read_conn(&state).and_then(|conn| evaluation::list_evaluators(&conn)))
}

#[tauri::command(rename = "evaluation.evaluatorCreate")]
pub fn evaluator_create(
    input: EvaluatorInput,
    state: tauri::State<'_, AppState>,
) -> CommandResult<EvaluatorConfig> {
    into_command(conn(&state).and_then(|conn| evaluation::create_evaluator(&conn, input)))
}

// The pool closes before the lease. The lease spans provider awaits and final SQL.
struct AsyncContext {
    pool: crate::storage::DbPool,
    _lease: OperationLease,
}

fn async_context(state: &AppState) -> Result<AsyncContext, AppError> {
    let lease = super::write_operation(state)?;
    let pool = crate::logging::lock_mutex(&state.pool, "database pool")?
        .clone()
        .ok_or_else(|| AppError::internal("database pool is not initialized"))?;
    Ok(AsyncContext {
        pool,
        _lease: lease,
    })
}

#[tauri::command(rename = "evaluation.matrixRun")]
pub async fn matrix_run<R: tauri::Runtime>(
    request_id: String,
    input: EvaluationMatrixInput,
    app: tauri::AppHandle<R>,
) -> CommandResult<EvaluationRunDetail> {
    let state = app.state::<AppState>();
    let context = match async_context(&state) {
        Ok(pool) => pool,
        Err(error) => return CommandResult::Err(error),
    };
    if request_id.trim().is_empty() {
        return CommandResult::Err(AppError::validation("requestId is required"));
    }
    let request = match state.register_owned_request(&request_id) {
        Ok(token) => token,
        Err(error) => return CommandResult::Err(error),
    };
    let sink = TauriEvaluationEventSink::new(app.clone(), request_id.clone());
    let result = evaluation::run_matrix(
        &context.pool,
        &state.encryption,
        &DefaultProviderAdapter,
        input,
        &request.handle,
        &sink,
    )
    .await;
    drop(request);
    result.into()
}

#[tauri::command(rename = "evaluation.matrixRetry")]
pub async fn matrix_retry<R: tauri::Runtime>(
    request_id: String,
    id: String,
    app: tauri::AppHandle<R>,
) -> CommandResult<EvaluationRunDetail> {
    let state = app.state::<AppState>();
    let context = match async_context(&state) {
        Ok(pool) => pool,
        Err(error) => return CommandResult::Err(error),
    };
    if request_id.trim().is_empty() {
        return CommandResult::Err(AppError::validation("requestId is required"));
    }
    let request = match state.register_owned_request(&request_id) {
        Ok(token) => token,
        Err(error) => return CommandResult::Err(error),
    };
    let sink = TauriEvaluationEventSink::new(app.clone(), request_id.clone());
    let result = evaluation::retry_evaluation_run(
        &context.pool,
        &state.encryption,
        &DefaultProviderAdapter,
        &id,
        &request.handle,
        &sink,
    )
    .await;
    drop(request);
    result.into()
}

#[tauri::command(rename = "evaluation.matrixList")]
pub fn matrix_list(state: tauri::State<'_, AppState>) -> CommandResult<Vec<EvaluationRun>> {
    into_command(read_conn(&state).and_then(|conn| evaluation::list_evaluation_runs(&conn)))
}

#[tauri::command(rename = "evaluation.matrixGet")]
pub fn matrix_get(
    id: String,
    state: tauri::State<'_, AppState>,
) -> CommandResult<EvaluationRunDetail> {
    into_command(read_conn(&state).and_then(|conn| evaluation::get_evaluation_run(&conn, &id)))
}

#[tauri::command(rename = "evaluation.manualResult")]
pub fn manual_result(
    cell_id: String,
    evaluator_id: String,
    passed: bool,
    evidence: String,
    state: tauri::State<'_, AppState>,
) -> CommandResult<EvaluationCell> {
    into_command(conn(&state).and_then(|conn| {
        evaluation::set_manual_result(&conn, &cell_id, &evaluator_id, passed, &evidence)
    }))
}

#[tauri::command(rename = "evaluation.labelList")]
pub fn label_list(
    prompt_id: String,
    state: tauri::State<'_, AppState>,
) -> CommandResult<Vec<PromptLabel>> {
    into_command(read_conn(&state).and_then(|conn| evaluation::list_labels(&conn, &prompt_id)))
}

#[tauri::command(rename = "evaluation.labelMove")]
pub fn label_move(
    prompt_id: String,
    label: String,
    prompt_revision_id: String,
    state: tauri::State<'_, AppState>,
) -> CommandResult<PromptLabel> {
    into_command(conn(&state).and_then(|conn| {
        evaluation::move_label(&conn, &prompt_id, &label, &prompt_revision_id, "move")
    }))
}

#[tauri::command(rename = "evaluation.labelRollback")]
pub fn label_rollback(
    prompt_id: String,
    label: String,
    prompt_revision_id: String,
    state: tauri::State<'_, AppState>,
) -> CommandResult<PromptLabel> {
    into_command(conn(&state).and_then(|conn| {
        evaluation::move_label(&conn, &prompt_id, &label, &prompt_revision_id, "rollback")
    }))
}

#[tauri::command(rename = "evaluation.labelHistory")]
pub fn label_history(
    prompt_id: String,
    state: tauri::State<'_, AppState>,
) -> CommandResult<Vec<PromptLabelHistory>> {
    into_command(read_conn(&state).and_then(|conn| evaluation::label_history(&conn, &prompt_id)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::startup::{run_startup, state_from_base};
    use crate::services::evaluation::{
        EvaluationEventSink, ProviderAdapter, ProviderOutput, ProviderRequest,
    };
    use std::{
        future::Future,
        pin::Pin,
        sync::{Arc, Mutex},
        time::Duration,
    };
    use tokio_util::sync::CancellationToken;

    struct Sink;
    impl EvaluationEventSink for Sink {
        fn emit_run_chunk(&self, _run: &str, _chunk: &str) {}
        fn emit_run_terminal(&self, _run: &str, _status: &str) {}
        fn emit_matrix_progress(&self, _run: &str, _completed: i64, _total: i64, _cell: &str) {}
    }
    struct PausedProvider {
        entered: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
        release: tokio::sync::Semaphore,
    }
    impl ProviderAdapter for PausedProvider {
        fn execute<'a>(
            &'a self,
            _request: ProviderRequest,
            _cancel: &'a CancellationToken,
            _run: &'a str,
            _sink: &'a dyn EvaluationEventSink,
        ) -> Pin<Box<dyn Future<Output = Result<ProviderOutput, AppError>> + Send + 'a>> {
            Box::pin(async move {
                self.entered
                    .lock()
                    .unwrap()
                    .take()
                    .unwrap()
                    .send(())
                    .unwrap();
                self.release.acquire().await.unwrap().forget();
                Ok(ProviderOutput {
                    content: "yes".into(),
                    usage: None,
                })
            })
        }
    }

    #[tokio::test]
    async fn run_matrix_and_retry_leases_span_await_and_cancellation_finalization() {
        for mode in ["run", "matrix", "retry"] {
            for cancel in [false, true] {
                let tmp = tempfile::TempDir::new().unwrap();
                let state = Arc::new(state_from_base(&tmp.path().join("app")));
                run_startup(&state).unwrap();
                let (revision, profile, test_set, evaluator) = {
                    let connection = conn(&state).unwrap();
                    let prompt = crate::services::prompt::create(
                        &connection,
                        crate::services::prompt::PromptCreate {
                            title: "Fixture".into(),
                            user_prompt: "hello".into(),
                            ..Default::default()
                        },
                    )
                    .unwrap();
                    let revision = crate::services::version::list(&connection, &prompt.id)
                        .unwrap()
                        .pop()
                        .unwrap();
                    let profile = evaluation::create_profile(
                        &connection,
                        &state.encryption,
                        ExecutionProfileInput {
                            profile_id: None,
                            name: "Mock".into(),
                            provider: "mock".into(),
                            endpoint: None,
                            model: "deterministic".into(),
                            parameters: serde_json::json!({"response":"yes"}),
                            credential: None,
                        },
                    )
                    .unwrap();
                    let test_set = evaluation::save_test_set(
                        &connection,
                        TestSetInput {
                            id: None,
                            name: "Set".into(),
                            cases: vec![TestCaseInput {
                                id: None,
                                name: "Case".into(),
                                inputs: Default::default(),
                                expected_output: Some("yes".into()),
                                annotations: serde_json::json!({}),
                            }],
                        },
                    )
                    .unwrap();
                    let evaluator = evaluation::create_evaluator(
                        &connection,
                        EvaluatorInput {
                            name: "Exact".into(),
                            kind: "exact".into(),
                            config: serde_json::json!({}),
                        },
                    )
                    .unwrap();
                    (revision, profile, test_set, evaluator)
                };
                let matrix = EvaluationMatrixInput {
                    test_set_id: test_set.id,
                    prompt_revision_ids: vec![revision.id.clone()],
                    profile_revision_ids: vec![profile.id.clone()],
                    evaluator_ids: vec![evaluator.id],
                };
                let retry_id = if mode == "retry" {
                    let context = async_context(&state).unwrap();
                    let cancelled = CancellationToken::new();
                    cancelled.cancel();
                    Some(
                        evaluation::run_matrix(
                            &context.pool,
                            &state.encryption,
                            &DefaultProviderAdapter,
                            matrix.clone(),
                            &cancelled,
                            &Sink,
                        )
                        .await
                        .unwrap()
                        .run
                        .id,
                    )
                } else {
                    None
                };
                let (entered_tx, entered_rx) = tokio::sync::oneshot::channel();
                let provider = Arc::new(PausedProvider {
                    entered: Mutex::new(Some(entered_tx)),
                    release: tokio::sync::Semaphore::new(0),
                });
                let active_state = Arc::clone(&state);
                let adapter = Arc::clone(&provider);
                let operation = tokio::spawn(async move {
                    let context = async_context(&active_state).unwrap();
                    let request = active_state.register_owned_request("request").unwrap();
                    if mode == "run" {
                        let run = evaluation::execute_run(
                            &context.pool,
                            &active_state.encryption,
                            adapter.as_ref(),
                            PromptRunInput {
                                prompt_revision_id: revision.id,
                                profile_revision_id: profile.id,
                                inputs: Default::default(),
                                test_case_id: None,
                            },
                            None,
                            &request.handle,
                            &Sink,
                        )
                        .await
                        .unwrap();
                        ("prompt_runs", run.id, run.status)
                    } else {
                        let result = if let Some(id) = retry_id {
                            evaluation::retry_evaluation_run(
                                &context.pool,
                                &active_state.encryption,
                                adapter.as_ref(),
                                &id,
                                &request.handle,
                                &Sink,
                            )
                            .await
                        } else {
                            evaluation::run_matrix(
                                &context.pool,
                                &active_state.encryption,
                                adapter.as_ref(),
                                matrix,
                                &request.handle,
                                &Sink,
                            )
                            .await
                        }
                        .unwrap();
                        ("evaluation_runs", result.run.id, result.run.status)
                    }
                });
                tokio::time::timeout(Duration::from_secs(5), entered_rx)
                    .await
                    .unwrap()
                    .unwrap();
                // The provider is paused with zero checked-out connections.
                let pool = state.pool.lock().unwrap().as_ref().unwrap().clone();
                assert_eq!(pool.state().connections, pool.state().idle_connections);
                drop(pool);
                if cancel {
                    assert!(state.cancel_request("request").unwrap());
                }
                let handoff_state = Arc::clone(&state);
                let target = tmp.path().join("target");
                let destination = target.clone();
                let handoff = std::thread::spawn(move || {
                    let mut exclusive =
                        handoff_state.begin_handoff(Duration::from_secs(5)).unwrap();
                    crate::services::data_path::apply_confirmed_change(
                        &handoff_state.paths.data,
                        &handoff_state.config_path,
                        &destination,
                        "migrate",
                    )
                    .unwrap();
                    exclusive.pending_restart();
                });
                state.wait_for_quiescing();
                assert!(!target.exists());
                assert!(async_context(&state).is_err());
                provider.release.add_permits(1);
                let (table, id, status) = tokio::time::timeout(Duration::from_secs(5), operation)
                    .await
                    .unwrap()
                    .unwrap();
                handoff.join().unwrap();
                assert_eq!(status, if cancel { "cancelled" } else { "success" });
                let snapshot = rusqlite::Connection::open(target.join("prompthub.db")).unwrap();
                assert_eq!(
                    snapshot
                        .query_row(
                            &format!("SELECT status FROM {table} WHERE id=?1"),
                            [id],
                            |r| r.get::<_, String>(0)
                        )
                        .unwrap(),
                    status
                );
                assert!(state.requests.lock().unwrap().is_empty());
            }
        }
    }

    #[tokio::test]
    async fn dropped_async_context_releases_pool_owner_and_admission() {
        let tmp = tempfile::TempDir::new().unwrap();
        let state = state_from_base(tmp.path());
        run_startup(&state).unwrap();
        let context = async_context(&state).unwrap();
        let request = state.register_owned_request("aborted").unwrap();
        let future = async move {
            let _context = context;
            let _request = request;
            std::future::pending::<()>().await;
        };
        let mut future = Box::pin(future);
        assert!(
            tokio::time::timeout(Duration::from_millis(1), future.as_mut())
                .await
                .is_err()
        );
        drop(future);
        assert!(state.requests.lock().unwrap().is_empty());
        assert!(state.begin_handoff(Duration::ZERO).is_ok());
    }
}
