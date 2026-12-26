use std::{
    future::Future,
    ops::Deref,
    pin::{Pin, pin},
    sync::Mutex,
    task::{Context, Poll, Waker},
};

use prompthub_core::{
    commands::{
        evaluation::{profile_save, run_get, run_list},
        prompt::{prompt_create, prompt_get, prompt_update_at},
        version::prompt_version_list,
    },
    error::AppError,
    models::{ExecutionProfileInput, PromptRun, PromptRunInput},
    services::{
        evaluation::{
            EvaluationEventSink, ProviderAdapter, ProviderOutput, ProviderRequest, execute_run,
        },
        prompt::{PromptCreate, PromptUpdate},
    },
    state::RequestHandle,
};
use prompthub_native::{publication::LibraryView, startup::open};
use tokio::sync::oneshot;

use super::*;

const FIRST: &str = "native fixture initial";
const SECOND: &str = "native fixture replacement";

#[test]
fn setup_conflict_and_failed_unlock_preserve_the_original_library() {
    let root = tempfile::tempdir().unwrap();
    let state = open(root.path()).unwrap();
    assert!(!security_status(&state).unwrap().has_master_password);
    assert_eq!(
        Command::Setup("short".into()).run(&state),
        Err(ErrorCode::Validation)
    );
    Command::Setup(FIRST.into()).run(&state).unwrap();
    let original = state.authorization_snapshot().unwrap();
    assert_eq!(
        Command::Setup(SECOND.into()).run(&state),
        Err(ErrorCode::Conflict)
    );
    assert_eq!(state.authorization_snapshot().unwrap(), original);
    Command::Lock.run(&state).unwrap();
    assert_eq!(
        Command::Unlock(SECOND.into()).run(&state),
        Err(ErrorCode::Unauthorized)
    );
    assert!(security_status(&state).unwrap().is_locked);
    Command::Unlock(FIRST.into()).run(&state).unwrap();
    assert!(!security_status(&state).unwrap().is_locked);
}

// Pause the provider future after the running row exists, not inside an event
// callback (chunk delivery holds the authorization mutex). No network or timer.
#[derive(Default)]
struct Paused {
    completion: Mutex<Option<oneshot::Receiver<ProviderOutput>>>,
    terminal: Mutex<Option<String>>,
}

impl ProviderAdapter for Paused {
    fn execute<'a>(
        &'a self,
        request: ProviderRequest,
        _: &'a <RequestHandle as Deref>::Target,
        _: &'a str,
        _: &'a dyn EvaluationEventSink,
    ) -> Pin<Box<dyn Future<Output = Result<ProviderOutput, AppError>> + Send + 'a>> {
        Box::pin(async move {
            assert!(request.credential.as_deref() == Some("synthetic credential"));
            assert!(
                request
                    .messages
                    .iter()
                    .any(|m| m.content.contains("synthetic input"))
            );
            let response = self.completion.lock().unwrap().take().unwrap();
            Ok(response.await.unwrap())
        })
    }
}

impl EvaluationEventSink for Paused {
    fn emit_run_chunk(&self, _: &str, _: &str) {
        unreachable!()
    }
    fn emit_run_terminal(&self, _: &str, status: &str) {
        *self.terminal.lock().unwrap() = Some(status.into());
    }
    fn emit_matrix_progress(&self, _: &str, _: i64, _: i64, _: &str) {
        unreachable!()
    }
}

fn fixture(state: &AppState) -> (String, PromptRunInput) {
    Command::Setup(FIRST.into()).run(state).unwrap();
    let prompt = prompt_create(
        PromptCreate {
            title: "SyntheticMetadata".into(),
            description: Some("SyntheticDescription".into()),
            user_prompt: "SyntheticBody {{topic}}".into(),
            variables: Some(vec![prompthub_core::models::Variable {
                name: "topic".into(),
                r#type: "text".into(),
                label: None,
                default_value: None,
                options: None,
                required: true,
            }]),
            is_private: Some(true),
            ..Default::default()
        },
        state,
    )
    .unwrap();
    let revision = prompt_version_list(prompt.id.clone(), state)
        .unwrap()
        .pop()
        .unwrap();
    let profile = profile_save(
        ExecutionProfileInput {
            profile_id: None,
            name: "Local fixture".into(),
            provider: "mock".into(),
            endpoint: None,
            model: "isolated".into(),
            parameters: serde_json::json!({}),
            credential: Some("synthetic credential".into()),
        },
        state,
    )
    .unwrap();
    (
        prompt.id,
        PromptRunInput {
            prompt_revision_id: revision.id,
            profile_revision_id: profile.id,
            inputs: [("topic".into(), "synthetic input".into())].into(),
            test_case_id: None,
        },
    )
}

fn complete_during(
    state: &AppState,
    input: PromptRunInput,
    command: Command,
) -> Result<PromptRun, ErrorCode> {
    let _lease = state.admit(true).unwrap();
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let (release, response) = oneshot::channel();
    let adapter = Paused {
        completion: Mutex::new(Some(response)),
        ..Default::default()
    };
    let mut context = Context::from_waker(Waker::noop());
    let cancel = Default::default();
    let mut run = pin!(execute_run(
        &pool,
        &state.encryption,
        &adapter,
        input,
        None,
        &cancel,
        &adapter
    ));
    assert!(run.as_mut().poll(&mut context).is_pending());
    assert!(
        run_list(state)
            .unwrap()
            .iter()
            .any(|r| r.status == "running")
    );
    let output = ProviderOutput {
        content: "synthetic completion".into(),
        usage: None,
    };
    if matches!(command, Command::Change(..)) {
        // Force rotation onto the only available connection. The provider
        // completes inside the real transaction, before key publication.
        let mut held: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
        let writer = held.pop().unwrap();
        let mut delivery = Some((release, output));
        writer.commit_hook(Some(move || {
            if let Some((release, output)) = delivery.take() {
                let _ = release.send(output);
            }
            false
        }));
        drop(writer);
        command.run(state).unwrap();
        pool.get().unwrap().commit_hook(None::<fn() -> bool>);
    } else {
        command.run(state).unwrap();
        assert!(release.send(output).is_ok());
    }
    let Poll::Ready(result) = run.as_mut().poll(&mut context) else {
        panic!("fixture provider did not finish");
    };
    let expected = if result.is_ok() { "success" } else { "error" };
    assert!(adapter.terminal.lock().unwrap().as_deref() == Some(expected));
    result.map_err(|e| e.code)
}

fn encrypted(db: &rusqlite::Connection) -> Vec<String> {
    let values = db
        .prepare(
            "SELECT user_prompt FROM prompts
        UNION ALL SELECT description FROM prompts
        UNION ALL SELECT user_prompt FROM prompt_versions
        UNION ALL SELECT description FROM prompt_versions
        UNION ALL SELECT credential FROM execution_profile_revisions
        UNION ALL SELECT inputs FROM prompt_runs
        UNION ALL SELECT rendered_messages FROM prompt_runs
        UNION ALL SELECT output FROM prompt_runs",
        )
        .unwrap()
        .query_map([], |row| row.get::<_, String>(0))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert!(values.len() == 8 && values.iter().all(|s| s.starts_with("ENC::")));
    let indexed: bool = db.query_row("SELECT EXISTS(SELECT 1 FROM prompts_fts WHERE prompts_fts MATCH 'SyntheticMetadata OR SyntheticBody OR SyntheticDescription')", [], |r| r.get(0)).unwrap();
    assert!(!indexed);
    values
}

#[test]
fn rotation_rekeys_in_flight_results_but_never_republishes_the_old_generation() {
    let root = tempfile::tempdir().unwrap();
    let state = open(root.path()).unwrap();
    let (id, input) = fixture(&state);
    let mut view = LibraryView::default();
    let (pending, _) = view.request(&state).unwrap();
    let access = pending.authorization();
    let run = complete_during(
        &state,
        input.clone(),
        Command::Change(FIRST.into(), SECOND.into()),
    )
    .unwrap();
    assert!(run.output.as_deref() == Some("synthetic completion"));
    let mut visible = None;
    assert!(!pending.publish(&state, || visible = run.output).unwrap());
    assert!(visible.is_none());
    let stale = prompt_update_at(
        id.clone(),
        PromptUpdate {
            title: Some("Stale".into()),
            ..Default::default()
        },
        access,
        &state,
    );
    assert!(matches!(stale, Err(e) if e.code == ErrorCode::Unauthorized));
    {
        let db = state.pool.lock().unwrap().as_ref().unwrap().get().unwrap();
        let before = encrypted(&db);
        let generation = state.authorization_snapshot().unwrap();
        // Fail the final verifier replacement after all protected tables were updated.
        db.execute_batch("CREATE TRIGGER reject_verifier BEFORE INSERT ON settings WHEN NEW.key='master_password' BEGIN SELECT RAISE(ABORT, 'fixture'); END;").unwrap();
        assert_eq!(
            Command::Change(SECOND.into(), FIRST.into()).run(&state),
            Err(ErrorCode::Internal)
        );
        db.execute_batch("DROP TRIGGER reject_verifier").unwrap();
        assert_eq!(state.authorization_snapshot().unwrap(), generation);
        assert!(encrypted(&db) == before);
    }
    drop(state);
    let state = open(root.path()).unwrap();
    assert!(security_status(&state).unwrap().is_locked);
    let locked = prompt_get(id.clone(), &state).unwrap();
    assert!(
        locked.title == "SyntheticMetadata"
            && locked.is_locked
            && locked.user_prompt.is_empty()
            && locked.description.is_none()
    );
    assert!(
        prompt_version_list(id.clone(), &state).unwrap()[0]
            .user_prompt
            .is_empty()
    );
    let redacted = run_get(run.id.clone(), &state).unwrap();
    assert!(
        redacted.output.is_none()
            && redacted.inputs.is_empty()
            && redacted.rendered_messages.is_empty()
    );
    assert_eq!(
        Command::Unlock(FIRST.into()).run(&state),
        Err(ErrorCode::Unauthorized)
    );
    Command::Unlock(SECOND.into()).run(&state).unwrap();
    assert!(
        prompt_get(id.clone(), &state)
            .unwrap()
            .user_prompt
            .contains("SyntheticBody")
    );
    assert!(
        prompt_version_list(id, &state).unwrap()[0]
            .user_prompt
            .contains("SyntheticBody")
    );
    let opened = run_get(run.id, &state).unwrap();
    assert!(opened.output.as_deref() == Some("synthetic completion"));
    assert!(opened.inputs["topic"] == "synthetic input");
    // The paused adapter also verifies the credential survived both rotations.
    assert!(matches!(
        complete_during(&state, input, Command::Lock),
        Err(ErrorCode::Locked)
    ));
    Command::Unlock(SECOND.into()).run(&state).unwrap();
    let runs = run_list(&state).unwrap();
    assert!(
        runs.iter()
            .any(|r| r.status == "error" && r.output.is_none())
    );
}
