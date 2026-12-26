use crate::error::AppError;
use crate::models::*;
use crate::services::evaluation::{self, DefaultProviderAdapter};
use crate::state::{AppState, AuthorizationSnapshot, OperationLease, RequestHandle};

use super::{conn, ensure_ready, read_conn};

pub fn profile_list(state: &AppState) -> Result<Vec<ExecutionProfileRevision>, AppError> {
    read_conn(state).and_then(|conn| evaluation::list_profiles(&conn))
}

pub fn profile_save(
    input: ExecutionProfileInput,
    state: &AppState,
) -> Result<ExecutionProfileRevision, AppError> {
    conn(state).and_then(|conn| evaluation::create_profile(&conn, &state.encryption, input))
}

pub fn profile_save_at(
    input: ExecutionProfileInput,
    source: Option<&str>,
    admitted: AuthorizationSnapshot,
    state: &AppState,
) -> Result<ExecutionProfileRevision, AppError> {
    let db = conn(state)?;
    state.with_admitted_key(admitted, |key| {
        evaluation::append_profile(&db, key, source, input)
    })
}

pub fn profile_delete_unused_at(
    latest_id: &str,
    admitted: AuthorizationSnapshot,
    state: &AppState,
) -> Result<(), AppError> {
    let db = conn(state)?;
    state.with_admitted_key(admitted, |key| {
        evaluation::delete_unused_profile(&db, latest_id, key.is_some())
    })
}

pub fn prompt_history(
    prompt: &str,
    offset: u32,
    limit: u32,
    state: &AppState,
) -> Result<Vec<evaluation::RunSummary>, AppError> {
    super::with_access(state, || {
        read_conn(state).and_then(|db| evaluation::prompt_history(&db, prompt, offset, limit))
    })
}

pub fn render(
    prompt_revision_id: String,
    inputs: std::collections::BTreeMap<String, String>,
    state: &AppState,
) -> Result<RenderedPrompt, AppError> {
    super::with_access(state, || {
        read_conn(state).and_then(|conn| {
            evaluation::render_prompt(&conn, &state.encryption, &prompt_revision_id, &inputs)
        })
    })
}

pub async fn run(
    request_id: &str,
    input: PromptRunInput,
    state: &AppState,
    sink: &dyn evaluation::EvaluationEventSink,
) -> Result<PromptRun, AppError> {
    execute(admit_request(state, request_id, sink)?, input).await
}

/// Bind the native cancel action to this registration, not an ID lookup which
/// may race admission or cancel a subsequent user of the same identifier.
pub async fn run_at(
    admitted: AuthorizationSnapshot,
    input: PromptRunInput,
    state: &AppState,
    sink: &dyn evaluation::EvaluationEventSink,
    on_admitted: impl FnOnce(RequestHandle),
) -> Result<PromptRun, AppError> {
    execute(admit_request_at(admitted, state, sink, on_admitted)?, input).await
}

async fn execute(request: ActiveRequest<'_>, input: PromptRunInput) -> Result<PromptRun, AppError> {
    let result = evaluation::execute_run(
        &request.context.pool,
        &request.publication.state.encryption,
        &DefaultProviderAdapter,
        input,
        None,
        &request.registration.handle,
        &request,
    )
    .await?;
    request.publication.finish(result)
}

pub fn run_list(state: &AppState) -> Result<Vec<PromptRun>, AppError> {
    super::with_access(state, || {
        read_conn(state).and_then(|conn| evaluation::list_runs(&conn, &state.encryption))
    })
}

pub fn run_get(id: String, state: &AppState) -> Result<PromptRun, AppError> {
    super::with_access(state, || {
        read_conn(state).and_then(|conn| evaluation::get_run(&conn, &state.encryption, &id))
    })
}

pub fn cancel(request_id: String, state: &AppState) -> Result<(), AppError> {
    ensure_ready(state)?;
    if !state.cancel_request(&request_id)? {
        return Err(AppError::not_found(format!(
            "evaluation request `{request_id}` is not active"
        )));
    }
    Ok(())
}

pub fn test_set_list(state: &AppState) -> Result<Vec<TestSet>, AppError> {
    read_conn(state).and_then(|conn| evaluation::list_test_sets(&conn))
}

pub fn test_set_save(input: TestSetInput, state: &AppState) -> Result<TestSet, AppError> {
    conn(state).and_then(|conn| evaluation::save_test_set(&conn, input))
}

pub fn test_set_export(id: String, state: &AppState) -> Result<String, AppError> {
    read_conn(state).and_then(|conn| evaluation::export_test_set(&conn, &id))
}

pub fn test_set_import(json: String, state: &AppState) -> Result<TestSet, AppError> {
    conn(state).and_then(|conn| evaluation::import_test_set(&conn, &json))
}

pub fn evaluator_list(state: &AppState) -> Result<Vec<EvaluatorConfig>, AppError> {
    read_conn(state).and_then(|conn| evaluation::list_evaluators(&conn))
}

pub fn evaluator_create(
    input: EvaluatorInput,
    state: &AppState,
) -> Result<EvaluatorConfig, AppError> {
    conn(state).and_then(|conn| evaluation::create_evaluator(&conn, input))
}

struct ActiveRequest<'a> {
    registration: crate::state::RegisteredRequest<'a>,
    context: AsyncContext,
    publication: super::Publication<'a>,
    sink: &'a dyn evaluation::EvaluationEventSink,
}

fn admit_request<'a>(
    state: &'a AppState,
    request_id: &str,
    sink: &'a dyn evaluation::EvaluationEventSink,
) -> Result<ActiveRequest<'a>, AppError> {
    ensure_ready(state)?;
    if request_id.trim().is_empty() {
        return Err(AppError::validation("requestId is required"));
    }
    let publication = super::Publication::capture(state)?;
    let context = async_context(state)?;
    let registration = state.register_owned_request(request_id)?;
    Ok(ActiveRequest {
        registration,
        context,
        publication,
        sink,
    })
}

fn admit_request_at<'a>(
    admitted: AuthorizationSnapshot,
    state: &'a AppState,
    sink: &'a dyn evaluation::EvaluationEventSink,
    on_admitted: impl FnOnce(RequestHandle),
) -> Result<ActiveRequest<'a>, AppError> {
    let id = uuid::Uuid::new_v4().to_string();
    let request = admit_request(state, &id, sink)?;
    if request.publication.admitted != admitted {
        return Err(AppError::unauthorized(
            "library access changed before execution",
        ));
    }
    on_admitted(request.registration.handle.clone());
    Ok(request)
}

impl ActiveRequest<'_> {
    fn emit_if_active(&self, emit: impl FnOnce()) -> bool {
        let published =
            self.publication
                .state
                .publish_if_current(self.publication.admitted, || {
                    if !self.registration.handle.is_cancelled() {
                        emit();
                    }
                });
        matches!(published, Ok(true))
    }
}

impl evaluation::EvaluationEventSink for ActiveRequest<'_> {
    fn emit_run_chunk(&self, run_id: &str, chunk: &str) {
        self.emit_if_active(|| self.sink.emit_run_chunk(run_id, chunk));
    }

    fn emit_run_terminal(&self, run_id: &str, status: &str) {
        self.sink.emit_run_terminal(run_id, status);
    }

    fn emit_matrix_progress(&self, id: &str, completed: i64, total: i64, cell: &str) {
        if !self.emit_if_active(|| self.sink.emit_matrix_progress(id, completed, total, cell)) {
            // Do not start another cell after the original authorization was lost.
            self.registration.handle.cancel();
        }
    }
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

pub async fn matrix_run(
    request_id: &str,
    input: EvaluationMatrixInput,
    state: &AppState,
    sink: &dyn evaluation::EvaluationEventSink,
) -> Result<EvaluationRunDetail, AppError> {
    execute_matrix(admit_request(state, request_id, sink)?, input).await
}

pub async fn matrix_run_at(
    admitted: AuthorizationSnapshot,
    input: EvaluationMatrixInput,
    state: &AppState,
    sink: &dyn evaluation::EvaluationEventSink,
    on_admitted: impl FnOnce(RequestHandle),
) -> Result<EvaluationRunDetail, AppError> {
    execute_matrix(admit_request_at(admitted, state, sink, on_admitted)?, input).await
}

async fn execute_matrix(
    request: ActiveRequest<'_>,
    input: EvaluationMatrixInput,
) -> Result<EvaluationRunDetail, AppError> {
    let result = evaluation::run_matrix(
        &request.context.pool,
        &request.publication.state.encryption,
        &DefaultProviderAdapter,
        input,
        &request.registration.handle,
        &request,
    )
    .await?;
    request.publication.finish(result)
}

pub async fn matrix_retry(
    request_id: &str,
    id: String,
    state: &AppState,
    sink: &dyn evaluation::EvaluationEventSink,
) -> Result<EvaluationRunDetail, AppError> {
    retry_matrix(admit_request(state, request_id, sink)?, &id).await
}

pub async fn matrix_retry_at(
    admitted: AuthorizationSnapshot,
    id: String,
    state: &AppState,
    sink: &dyn evaluation::EvaluationEventSink,
    on_admitted: impl FnOnce(RequestHandle),
) -> Result<EvaluationRunDetail, AppError> {
    retry_matrix(admit_request_at(admitted, state, sink, on_admitted)?, &id).await
}

async fn retry_matrix(
    request: ActiveRequest<'_>,
    id: &str,
) -> Result<EvaluationRunDetail, AppError> {
    let result = evaluation::retry_evaluation_run(
        &request.context.pool,
        &request.publication.state.encryption,
        &DefaultProviderAdapter,
        id,
        &request.registration.handle,
        &request,
    )
    .await?;
    request.publication.finish(result)
}

pub fn matrix_list(state: &AppState) -> Result<Vec<EvaluationRun>, AppError> {
    read_conn(state).and_then(|conn| evaluation::list_evaluation_runs(&conn))
}

pub fn matrix_get(id: String, state: &AppState) -> Result<EvaluationRunDetail, AppError> {
    let publication = super::Publication::capture(state)?;
    let conn = read_conn(state)?;
    let detail = evaluation::get_evaluation_run(&conn, &id)?;
    evaluation::authorize_matrix(
        &conn,
        &detail.run.prompt_revision_ids,
        publication.admitted.is_unlocked(),
    )?;
    publication.finish(detail)
}

pub fn manual_result(
    cell_id: String,
    evaluator_id: String,
    passed: bool,
    evidence: String,
    state: &AppState,
) -> Result<EvaluationCell, AppError> {
    super::write_with_access(state, |db, key| {
        evaluation::set_manual_result(
            db,
            &cell_id,
            &evaluator_id,
            passed,
            &evidence,
            key.is_some(),
        )
    })
}

pub fn manual_result_at(
    cell_id: String,
    evaluator_id: String,
    passed: bool,
    evidence: String,
    admitted: AuthorizationSnapshot,
    state: &AppState,
) -> Result<EvaluationCell, AppError> {
    let db = conn(state)?;
    state.with_admitted_key(admitted, |key| {
        if evidence != evaluation::MANUAL_REVIEW {
            return Err(AppError::validation("invalid manual review evidence"));
        }
        evaluation::set_manual_result(
            &db,
            &cell_id,
            &evaluator_id,
            passed,
            &evidence,
            key.is_some(),
        )
    })
}

fn read_labels<T>(
    prompt_id: &str,
    state: &AppState,
    read: impl FnOnce(&rusqlite::Connection, &str, bool) -> Result<T, AppError>,
) -> Result<T, AppError> {
    let publication = super::Publication::capture(state)?;
    let db = read_conn(state)?;
    let tx = db
        .unchecked_transaction()
        .map_err(|e| AppError::internal(format!("failed to start label read: {e}")))?;
    let unlocked = publication.admitted.is_unlocked();
    evaluation::authorize_labels(&tx, prompt_id, unlocked)?;
    publication.finish(read(&tx, prompt_id, unlocked)?)
}

pub fn label_list(prompt_id: String, state: &AppState) -> Result<Vec<PromptLabel>, AppError> {
    read_labels(&prompt_id, state, |db, prompt, _| {
        evaluation::list_labels(db, prompt)
    })
}

pub fn label_targets(prompt_id: String, state: &AppState) -> Result<Vec<String>, AppError> {
    read_labels(&prompt_id, state, evaluation::label_targets)
}

pub fn label_move(
    prompt_id: String,
    label: String,
    prompt_revision_id: String,
    state: &AppState,
) -> Result<PromptLabel, AppError> {
    label_move_at(
        prompt_id,
        label,
        prompt_revision_id,
        state.authorization_snapshot()?,
        state,
    )
}

pub fn label_move_at(
    prompt_id: String,
    label: String,
    prompt_revision_id: String,
    admitted: AuthorizationSnapshot,
    state: &AppState,
) -> Result<PromptLabel, AppError> {
    let db = conn(state)?;
    state.with_admitted_key(admitted, |key| {
        evaluation::move_label(
            &db,
            &prompt_id,
            &label,
            &prompt_revision_id,
            "move",
            key.is_some(),
        )
    })
}

pub fn label_rollback(
    prompt_id: String,
    label: String,
    prompt_revision_id: String,
    state: &AppState,
) -> Result<PromptLabel, AppError> {
    label_rollback_at(
        prompt_id,
        label,
        prompt_revision_id,
        state.authorization_snapshot()?,
        state,
    )
}

pub fn label_rollback_at(
    prompt_id: String,
    label: String,
    prompt_revision_id: String,
    admitted: AuthorizationSnapshot,
    state: &AppState,
) -> Result<PromptLabel, AppError> {
    let db = conn(state)?;
    state.with_admitted_key(admitted, |key| {
        evaluation::move_label(
            &db,
            &prompt_id,
            &label,
            &prompt_revision_id,
            "rollback",
            key.is_some(),
        )
    })
}

pub fn label_history(
    prompt_id: String,
    state: &AppState,
) -> Result<Vec<PromptLabelHistory>, AppError> {
    read_labels(&prompt_id, state, |db, prompt, _| {
        evaluation::label_history(db, prompt)
    })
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
    #[test]
    fn revocation_drops_late_chunks_and_results_but_not_terminal_status() {
        struct Events(Mutex<Vec<String>>);
        impl EvaluationEventSink for Events {
            fn emit_run_chunk(&self, run: &str, chunk: &str) {
                self.0.lock().unwrap().push(format!("{run}:{chunk}"));
            }
            fn emit_run_terminal(&self, run: &str, status: &str) {
                self.0.lock().unwrap().push(format!("{run}:{status}"));
            }
            fn emit_matrix_progress(&self, _: &str, _: i64, _: i64, _: &str) {
                panic!("unexpected matrix event");
            }
        }
        let tmp = tempfile::TempDir::new().unwrap();
        let state = state_from_base(tmp.path());
        run_startup(&state).unwrap();
        let events = Events(Mutex::new(Vec::new()));
        let db = conn(&state).unwrap();
        let security = &state.encryption;
        crate::services::security::set_master_password(&db, security, "test-password").unwrap();
        let stale = admit_request(&state, "active", &events).unwrap();
        stale.emit_run_chunk("one", "before");
        crate::services::security::lock(security).unwrap();
        stale.emit_run_chunk("one", "locked");
        crate::services::security::unlock(&db, security, "test-password").unwrap();
        stale.emit_run_chunk("one", "after");
        stale.emit_run_terminal("one", "success");
        assert_eq!(
            stale.publication.finish("old").unwrap_err().code_str(),
            "UNAUTHORIZED"
        );
        let fresh = admit_request(&state, "new", &events).unwrap();
        fresh.emit_run_chunk("two", "fresh");
        assert_eq!(
            *events.0.lock().unwrap(),
            ["one:before", "one:success", "two:fresh"]
        );
    }

    #[test]
    fn playground_credentials_follow_the_selected_revision_and_never_a_new_endpoint() {
        use crate::services::security;
        let tmp = tempfile::tempdir().unwrap();
        let state = state_from_base(tmp.path());
        run_startup(&state).unwrap();
        let db = conn(&state).unwrap();
        security::set_master_password(&db, &state.encryption, "fixture-password").unwrap();
        let access = state.authorization_snapshot().unwrap();
        let mut input = ExecutionProfileInput {
            profile_id: None,
            name: "Synthetic".into(),
            provider: "openai-compatible".into(),
            endpoint: Some("https://first.invalid/chat".into()),
            model: "local".into(),
            parameters: serde_json::json!({}),
            credential: Some("fixture-only".into()),
        };
        let first = profile_save_at(input.clone(), None, access, &state).unwrap();
        assert!(first.has_credential);
        input.profile_id = Some(first.profile_id.clone());
        input.credential = Some(String::new());
        let cleared = profile_save_at(input.clone(), Some(&first.id), access, &state).unwrap();
        assert!(!cleared.has_credential);
        input.credential = None;
        let copied = profile_save_at(input.clone(), Some(&first.id), access, &state).unwrap();
        assert!(copied.has_credential);
        input.endpoint = Some("https://second.invalid/chat".into());
        let moved = profile_save_at(input.clone(), Some(&first.id), access, &state).unwrap();
        assert!(!moved.has_credential);
        security::lock(&state.encryption).unwrap();
        assert!(profile_save_at(input, Some(&first.id), access, &state).is_err());
        let locked = state.authorization_snapshot().unwrap();
        assert!(profile_delete_unused_at(&moved.id, locked, &state).is_err());
        let dto = profile_list(&state).unwrap();
        assert_eq!(dto.len(), 4);
        assert!(!serde_json::to_string(&dto)
            .unwrap()
            .contains("fixture-only"));
    }

    #[test]
    fn playground_reused_request_drops_old_chunks_and_cancels_only_its_registration() {
        struct Chunks(Mutex<Vec<String>>);
        impl EvaluationEventSink for Chunks {
            fn emit_run_chunk(&self, _: &str, chunk: &str) {
                self.0.lock().unwrap().push(chunk.to_owned());
            }
            fn emit_run_terminal(&self, _: &str, _: &str) {}
            fn emit_matrix_progress(&self, _: &str, _: i64, _: i64, _: &str) {}
        }
        let tmp = tempfile::tempdir().unwrap();
        let state = state_from_base(tmp.path());
        run_startup(&state).unwrap();
        let sink = Chunks(Mutex::new(Vec::new()));
        let old = admit_request(&state, "same", &sink).unwrap();
        cancel("same".into(), &state).unwrap();
        let current = admit_request(&state, "same", &sink).unwrap();
        old.emit_run_chunk("old", "late");
        old.registration.handle.cancel();
        drop(old);
        current.emit_run_chunk("current", "fresh");
        assert_eq!(*sink.0.lock().unwrap(), ["fresh"]);
        assert!(!current.registration.handle.is_cancelled());
        cancel("same".into(), &state).unwrap();
        assert!(current.registration.handle.is_cancelled());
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

    fn matrix_fixture(state: &AppState) -> (String, EvaluationMatrixInput) {
        let connection = conn(state).unwrap();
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
        (
            prompt.id,
            EvaluationMatrixInput {
                test_set_id: test_set.id,
                prompt_revision_ids: vec![revision.id],
                profile_revision_ids: vec![profile.id],
                evaluator_ids: vec![evaluator.id],
            },
        )
    }

    fn add_manual(state: &AppState) -> String {
        evaluator_create(
            EvaluatorInput {
                name: "Human".into(),
                kind: "manual".into(),
                config: serde_json::json!({}),
            },
            state,
        )
        .unwrap()
        .id
    }

    #[tokio::test]
    async fn manual_review_only_changes_the_selected_result_and_processed_failures() {
        let tmp = tempfile::tempdir().unwrap();
        let state = state_from_base(tmp.path());
        run_startup(&state).unwrap();
        let (_, mut matrix) = matrix_fixture(&state);
        let manual = add_manual(&state);
        matrix.evaluator_ids.push(manual.clone());
        let detail = matrix_run("review", matrix, &state, &Sink).await.unwrap();
        let cell = &detail.cells[0];
        let id = detail.run.id.clone();
        let review = |evaluator: &str, evidence: &str| {
            manual_result(
                cell.id.clone(),
                evaluator.into(),
                false,
                evidence.into(),
                &state,
            )
        };
        for (evaluator, evidence) in [
            (&add_manual(&state), "Manual review"),
            (&manual, "  "),
            (&manual, "bad\0evidence"),
            (&manual, &"x".repeat(1001)),
        ] {
            assert_eq!(
                review(evaluator, evidence).unwrap_err().code_str(),
                "VALIDATION"
            );
        }
        assert_eq!(matrix_get(id.clone(), &state).unwrap(), detail);

        let access = state.authorization_snapshot().unwrap();
        crate::services::security::lock(&state.encryption).unwrap();
        let score = |access| {
            manual_result_at(
                cell.id.clone(),
                manual.clone(),
                false,
                "Manual review".into(),
                access,
                &state,
            )
        };
        assert_eq!(score(access).unwrap_err().code_str(), "UNAUTHORIZED");
        let current = state.authorization_snapshot().unwrap();
        let saved = score(current).unwrap();
        assert_eq!(saved.results[0], cell.results[0]);
        assert_eq!(saved.results[1].passed, Some(false));
        assert_eq!(score(current).unwrap(), saved);
        drop(state);

        let state = state_from_base(tmp.path());
        run_startup(&state).unwrap();
        let failed = matrix_get(id.clone(), &state).unwrap();
        assert_eq!(failed.cells, [saved]);
        assert_eq!(
            (failed.run.completed_cells, failed.run.failed_cells),
            (1, 1)
        );
        let correct = || {
            manual_result(
                cell.id.clone(),
                manual.clone(),
                true,
                "looks good".into(),
                &state,
            )
        };
        conn(&state)
            .unwrap()
            .execute_batch(
                "CREATE TRIGGER reject_count BEFORE UPDATE OF failed_cells ON evaluation_runs
             BEGIN SELECT RAISE(ABORT, 'count write failed'); END;",
            )
            .unwrap();
        assert!(correct().is_err());
        assert_eq!(matrix_get(id.clone(), &state).unwrap(), failed);
        conn(&state)
            .unwrap()
            .execute_batch(
                "DROP TRIGGER reject_count;
             CREATE TRIGGER skip_review BEFORE UPDATE OF results ON evaluation_cells
             BEGIN SELECT RAISE(IGNORE); END;",
            )
            .unwrap();
        assert!(correct().is_err());
        assert_eq!(matrix_get(id.clone(), &state).unwrap(), failed);
        conn(&state)
            .unwrap()
            .execute_batch("DROP TRIGGER skip_review")
            .unwrap();
        let corrected = correct().unwrap();
        assert_eq!(corrected.results[1].evidence, "looks good");
        assert_eq!(matrix_get(id.clone(), &state).unwrap().run.failed_cells, 0);

        let db = conn(&state).unwrap();
        db.execute(
            "DELETE FROM prompt_versions WHERE id=?1",
            [&cell.prompt_revision_id],
        )
        .unwrap();
        assert_eq!(correct().unwrap_err().code_str(), "NOT_FOUND");
        assert_eq!(matrix_get(id, &state).unwrap_err().code_str(), "NOT_FOUND");
        db.execute("DELETE FROM evaluation_cells WHERE id=?1", [&cell.id])
            .unwrap();
        assert_eq!(correct().unwrap_err().code_str(), "NOT_FOUND");
    }

    #[tokio::test]
    async fn label_changes_require_a_real_prior_target_and_survive_write_failure_and_restart() {
        let tmp = tempfile::tempdir().unwrap();
        let state = state_from_base(tmp.path());
        run_startup(&state).unwrap();
        let (prompt, mut matrix) = matrix_fixture(&state);
        let first = matrix.prompt_revision_ids[0].clone();
        let second = crate::services::version::create(&conn(&state).unwrap(), &prompt, None)
            .unwrap()
            .id;
        matrix.prompt_revision_ids.push(second.clone());
        assert!(label_targets(prompt.clone(), &state).unwrap().is_empty());
        let detail = matrix_run("labels", matrix, &state, &Sink).await.unwrap();
        matrix_retry("rerun", detail.run.id.clone(), &state, &Sink)
            .await
            .unwrap();
        assert_eq!(
            label_targets(prompt.clone(), &state).unwrap(),
            [first.clone(), second.clone()]
        );

        let access = state.authorization_snapshot().unwrap();
        let baseline = label_move_at(
            prompt.clone(),
            "baseline".into(),
            first.clone(),
            access,
            &state,
        )
        .unwrap();
        let candidate =
            label_move(prompt.clone(), "candidate".into(), second.clone(), &state).unwrap();
        let original = label_history(prompt.clone(), &state).unwrap();
        assert_eq!(original.len(), 2);
        for revision in [&first, &second] {
            let invalid =
                label_rollback(prompt.clone(), "candidate".into(), revision.clone(), &state);
            assert_eq!(invalid.unwrap_err().code_str(), "VALIDATION");
        }

        let move_baseline = |access| {
            label_move_at(
                prompt.clone(),
                "baseline".into(),
                second.clone(),
                access,
                &state,
            )
        };
        crate::services::security::lock(&state.encryption).unwrap();
        assert_eq!(
            move_baseline(access).unwrap_err().code_str(),
            "UNAUTHORIZED"
        );
        let current = state.authorization_snapshot().unwrap();
        conn(&state)
            .unwrap()
            .execute_batch(
                "CREATE TRIGGER reject_history BEFORE INSERT ON prompt_label_history
             BEGIN SELECT RAISE(ABORT, 'history write failed'); END;",
            )
            .unwrap();
        assert!(move_baseline(current).is_err());
        assert_eq!(
            label_list(prompt.clone(), &state).unwrap(),
            [baseline, candidate.clone()]
        );
        assert_eq!(label_history(prompt.clone(), &state).unwrap(), original);
        conn(&state)
            .unwrap()
            .execute_batch("DROP TRIGGER reject_history")
            .unwrap();

        move_baseline(current).unwrap();
        let rollback = |access| {
            label_rollback_at(
                prompt.clone(),
                "baseline".into(),
                first.clone(),
                access,
                &state,
            )
        };
        assert_eq!(rollback(access).unwrap_err().code_str(), "UNAUTHORIZED");
        let rolled = rollback(current).unwrap();
        assert_eq!(rolled.prompt_revision_id, first);
        drop(state);

        let state = state_from_base(tmp.path());
        run_startup(&state).unwrap();
        assert_eq!(
            label_list(prompt.clone(), &state).unwrap(),
            [rolled, candidate]
        );
        let history = label_history(prompt.clone(), &state).unwrap();
        assert_eq!(history.len(), 4);
        assert_eq!(&history[2..], original.as_slice());
        assert_eq!(history[0].from_revision_id.as_ref(), Some(&second));
        assert_eq!(history[0].to_revision_id, first);
        assert_eq!(history[0].action, "rollback");
        assert_eq!(history[1].from_revision_id.as_ref(), Some(&first));
        assert_eq!(history[1].to_revision_id, second);
        assert_eq!(matrix_get(detail.run.id.clone(), &state).unwrap(), detail);

        conn(&state)
            .unwrap()
            .execute("DELETE FROM prompt_versions WHERE id=?1", [&first])
            .unwrap();
        assert_eq!(
            label_move(prompt.clone(), "candidate".into(), first, &state)
                .unwrap_err()
                .code_str(),
            "NOT_FOUND"
        );
        assert_eq!(
            label_list(prompt.clone(), &state).unwrap_err().code_str(),
            "NOT_FOUND"
        );
        assert_eq!(
            label_history(prompt, &state).unwrap_err().code_str(),
            "NOT_FOUND"
        );
    }

    #[tokio::test]
    async fn native_matrix_lock_blocks_private_evidence_and_cache_replay() {
        use crate::services::{prompt, security, version};
        let tmp = tempfile::tempdir().unwrap();
        let state = state_from_base(tmp.path());
        run_startup(&state).unwrap();
        let (_, mut matrix) = matrix_fixture(&state);
        let manual = add_manual(&state);
        matrix.evaluator_ids.push(manual.clone());
        let prompt_id = {
            let db = conn(&state).unwrap();
            security::set_master_password(&db, &state.encryption, "fixture-password").unwrap();
            let prompt = prompt::create_secure(
                &db,
                &state.encryption,
                prompt::PromptCreate {
                    title: "Private".into(),
                    user_prompt: "private fixture".into(),
                    is_private: Some(true),
                    ..Default::default()
                },
            )
            .unwrap();
            matrix.prompt_revision_ids =
                vec![version::list(&db, &prompt.id).unwrap().pop().unwrap().id];
            prompt.id
        };
        let access = state.authorization_snapshot().unwrap();
        let detail = matrix_run_at(access, matrix, &state, &Sink, |_| {})
            .await
            .unwrap();
        assert_eq!(detail.cells[0].results[0].passed, Some(true));
        let id = detail.run.id.clone();
        assert_eq!(matrix_get(id.clone(), &state).unwrap(), detail);
        let cell = &detail.cells[0];
        let review =
            |text: &str| manual_result(cell.id.clone(), manual.clone(), true, text.into(), &state);
        assert_eq!(review("private note").unwrap_err().code_str(), "VALIDATION");
        let label = |name: &str| {
            label_move(
                prompt_id.clone(),
                name.into(),
                cell.prompt_revision_id.clone(),
                &state,
            )
        };
        let saved = label("baseline").unwrap();

        security::lock(&state.encryption).unwrap();
        let locked = state.authorization_snapshot().unwrap();
        assert_eq!(
            review("Manual review").unwrap_err().code_str(),
            "UNAUTHORIZED"
        );
        assert_eq!(label("candidate").unwrap_err().code_str(), "UNAUTHORIZED");
        assert_eq!(
            label_targets(prompt_id.clone(), &state)
                .unwrap_err()
                .code_str(),
            "UNAUTHORIZED"
        );
        assert_eq!(
            label_list(prompt_id.clone(), &state)
                .unwrap_err()
                .code_str(),
            "UNAUTHORIZED"
        );
        assert_eq!(
            label_history(prompt_id.clone(), &state)
                .unwrap_err()
                .code_str(),
            "UNAUTHORIZED"
        );
        assert_eq!(
            matrix_get(id.clone(), &state).unwrap_err().code_str(),
            "UNAUTHORIZED"
        );
        assert_eq!(
            matrix_retry_at(locked, id, &state, &Sink, |_| {})
                .await
                .unwrap_err()
                .code_str(),
            "UNAUTHORIZED"
        );
        assert_eq!(
            matrix_list(&state).unwrap().as_slice(),
            std::slice::from_ref(&detail.run)
        );
        assert!(state.requests.lock().unwrap().is_empty());

        security::unlock(
            &conn(&state).unwrap(),
            &state.encryption,
            "fixture-password",
        )
        .unwrap();
        assert_eq!(
            manual_result_at(
                cell.id.clone(),
                manual,
                true,
                "Manual review".into(),
                access,
                &state
            )
            .unwrap_err()
            .code_str(),
            "UNAUTHORIZED"
        );
        assert_eq!(matrix_get(detail.run.id.clone(), &state).unwrap(), detail);
        assert_eq!(label_list(prompt_id, &state).unwrap(), [saved]);
    }

    #[tokio::test]
    async fn native_matrix_admission_binds_cancel_and_retry_across_restart() {
        struct StopOnChunk(Mutex<Option<RequestHandle>>);
        impl EvaluationEventSink for StopOnChunk {
            fn emit_run_chunk(&self, _: &str, _: &str) {
                self.0.lock().unwrap().as_ref().unwrap().cancel();
            }
            fn emit_run_terminal(&self, _: &str, status: &str) {
                assert_eq!(status, "cancelled");
            }
            fn emit_matrix_progress(&self, _: &str, _: i64, _: i64, _: &str) {
                panic!("cancelled request published stale progress")
            }
        }
        let tmp = tempfile::tempdir().unwrap();
        let state = state_from_base(tmp.path());
        run_startup(&state).unwrap();
        let (_, matrix) = matrix_fixture(&state);
        let access = state.authorization_snapshot().unwrap();
        let stop = StopOnChunk(Mutex::new(None));
        let first = matrix_run_at(access, matrix.clone(), &state, &stop, |handle| {
            *stop.0.lock().unwrap() = Some(handle);
        })
        .await
        .unwrap();
        assert_eq!(first.run.status, "cancelled");
        assert_eq!((first.run.completed_cells, first.run.failed_cells), (1, 1));
        assert_eq!(first.cells[0].status, "cancelled");
        assert!(first.cells[0].results.is_empty());
        assert!(state.requests.lock().unwrap().is_empty());
        drop(state);

        let state = state_from_base(tmp.path());
        run_startup(&state).unwrap();
        let id = first.run.id.clone();
        assert_eq!(matrix_get(id.clone(), &state).unwrap(), first);
        assert_eq!(
            matrix_run_at(access, matrix, &state, &Sink, |_| panic!(
                "stale run admitted"
            ))
            .await
            .unwrap_err()
            .code_str(),
            "UNAUTHORIZED"
        );
        assert_eq!(
            matrix_retry_at(access, id.clone(), &state, &Sink, |_| panic!(
                "stale retry admitted"
            ))
            .await
            .unwrap_err()
            .code_str(),
            "UNAUTHORIZED"
        );
        assert_eq!(
            matrix_list(&state).unwrap().as_slice(),
            std::slice::from_ref(&first.run)
        );

        let current = state.authorization_snapshot().unwrap();
        let retry = matrix_retry_at(current, id.clone(), &state, &Sink, |handle| {
            stop.0.lock().unwrap().as_ref().unwrap().cancel();
            assert!(!handle.is_cancelled());
        })
        .await
        .unwrap();
        assert_ne!(retry.run.id, first.run.id);
        assert_eq!(retry.run.status, "success");
        assert_eq!(retry.run.failed_cells, 0);
        assert_eq!(retry.cells[0].results[0].passed, Some(true));
        assert!(!retry.cells[0].cache_hit);
        assert_ne!(retry.cells[0].prompt_run_id, first.cells[0].prompt_run_id);
        assert_eq!(matrix_get(id, &state).unwrap(), first);
        assert!(state.requests.lock().unwrap().is_empty());
        assert!(state.begin_handoff(Duration::ZERO).is_ok());
    }

    #[tokio::test]
    async fn run_matrix_and_retry_leases_span_await_and_cancellation_finalization() {
        for mode in ["run", "matrix", "retry"] {
            for cancel in [false, true] {
                let tmp = tempfile::TempDir::new().unwrap();
                let state = Arc::new(state_from_base(&tmp.path().join("app")));
                run_startup(&state).unwrap();
                let (_, matrix) = matrix_fixture(&state);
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
                                prompt_revision_id: matrix
                                    .prompt_revision_ids
                                    .into_iter()
                                    .next()
                                    .unwrap(),
                                profile_revision_id: matrix
                                    .profile_revision_ids
                                    .into_iter()
                                    .next()
                                    .unwrap(),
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
