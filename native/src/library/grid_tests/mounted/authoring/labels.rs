use super::*;
use prompthub_core::{
    commands::{evaluation as api, prompt::prompt_update, version::prompt_version_list},
    models::{EvaluatorInput, ExecutionProfileInput, TestCaseInput, TestSetInput},
    services::prompt::PromptUpdate,
};
use serde_json::json;

fn open(state: Arc<AppState>, id: &str) -> Window {
    let mut window = Window::new(state, by_title());
    window.key(&format!("prompt-row-{id}"), "Enter");
    window.until(|w| w.find("editor-body").is_some());
    window.press("editor-playground");
    window.until(|w| w.find("play-setup").is_some());
    window
}

fn evaluated(state: Arc<AppState>) -> (String, Window) {
    let id = prompt_create(
        PromptCreate {
            title: "Labels".into(),
            user_prompt: "Original".into(),
            ..Default::default()
        },
        &state,
    )
    .unwrap()
    .id;
    for body in ["Revised", "Not evaluated"] {
        prompt_update(
            id.clone(),
            PromptUpdate {
                user_prompt: Some(body.into()),
                ..Default::default()
            },
            &state,
        )
        .unwrap();
    }
    api::profile_save(
        ExecutionProfileInput {
            profile_id: None,
            name: "Offline".into(),
            provider: "mock".into(),
            endpoint: None,
            model: "local".into(),
            parameters: json!({}),
            credential: None,
        },
        &state,
    )
    .unwrap();
    api::test_set_save(
        TestSetInput {
            id: None,
            name: "Examples".into(),
            cases: vec![TestCaseInput {
                id: None,
                name: "Echo".into(),
                inputs: Default::default(),
                expected_output: Some("Original".into()),
                annotations: json!({}),
            }],
        },
        &state,
    )
    .unwrap();
    api::evaluator_create(
        EvaluatorInput {
            name: "Exact".into(),
            kind: "exact".into(),
            config: json!({}),
        },
        &state,
    )
    .unwrap();
    let mut window = open(state, &id);
    window.press("play-matrix");
    window.until(|w| w.find("matrix-set-0").is_some());
    for control in [
        "matrix-set-0",
        "matrix-revision-1",
        "matrix-revision-2",
        "matrix-profile-0",
        "matrix-evaluator-0",
        "matrix-run",
    ] {
        window.press(control);
    }
    window.until(|w| w.find("matrix-cell-1").is_some());
    window.press("play-labels");
    window.until(|w| w.find("labels-v2").is_some());
    (id, window)
}

#[test]
fn labels_move_and_rollback_reopen_without_changing_revisions_or_evidence() {
    let dir = tempfile::tempdir().unwrap();
    let state = startup::open(dir.path()).unwrap();
    let (id, mut window) = evaluated(state.state.clone());
    let versions = prompt_version_list(id.clone(), &state).unwrap();
    let runs = api::run_list(&state).unwrap();
    let matrix = api::matrix_get(api::matrix_list(&state).unwrap().remove(0).id, &state).unwrap();
    assert!(window.find("labels-v3").is_none());
    window.key("labels-v2", "ArrowRight");
    assert_eq!(window.focus, Some(window.id("labels-v1")));
    window.press("labels-set-baseline");
    window.until(|w| w.text.values().any(|s| s == "Baseline: v1"));
    window.key("labels-v1", "Home");
    assert_eq!(window.focus, Some(window.id("labels-v2")));
    window.press("labels-set-candidate");
    window.until(|w| w.text.values().any(|s| s == "Candidate: v2"));
    window.press("labels-set-baseline");
    window.until(|w| w.find("labels-rollback-2").is_some());
    assert!(window.text[&window.id("labels-history-0")].contains("Baseline · Move · v1 → v2"));
    assert!(window.label("labels-rollback-2").contains("Baseline: v1"));
    window.press("labels-rollback-2");
    window.until(|w| {
        w.text
            .values()
            .any(|s| s.contains("Baseline · Rollback · v2 → v1"))
    });
    drop(window);
    drop(state);

    let state = startup::open(dir.path()).unwrap();
    let mut window = open(state.state.clone(), &id);
    window.press("play-labels");
    window.until(|w| w.find("labels-history-3").is_some());
    assert_eq!(window.text[&window.id("labels-baseline")], "Baseline: v1");
    assert_eq!(window.text[&window.id("labels-candidate")], "Candidate: v2");
    assert_eq!(
        window.nodes[&window.id("labels-v1")]
            .accessibility
            .state
            .pressed,
        Some(Checked::True)
    );
    let history = api::label_history(id.clone(), &state).unwrap();
    assert_eq!(history.len(), 4);
    assert_eq!(history[0].action, "rollback");
    assert_eq!(history[0].to_revision_id, versions[0].id);
    assert_eq!(history[0].from_revision_id.as_ref(), Some(&versions[1].id));
    assert!(window.text[&window.id("labels-history-0")].contains(&history[0].created_at));
    assert_eq!(api::run_list(&state).unwrap(), runs);
    assert_eq!(
        api::matrix_get(matrix.run.id.clone(), &state).unwrap(),
        matrix
    );
    assert_eq!(prompt_version_list(id, &state).unwrap(), versions);
}

#[test]
fn labels_failed_history_insert_keeps_the_committed_pointer_and_allows_retry() {
    use rusqlite::hooks::{AuthAction, AuthContext, Authorization};

    let dir = tempfile::tempdir().unwrap();
    let state = startup::open(dir.path()).unwrap();
    let (id, mut window) = evaluated(state.state.clone());
    window.press("labels-set-candidate");
    window.until(|w| w.text.values().any(|s| s == "Candidate: v2"));
    let original = api::label_history(id.clone(), &state).unwrap();
    let denied = Arc::new(AtomicBool::new(true));
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let connections: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    for db in connections {
        let deny = denied.clone();
        db.authorizer(Some(move |context: AuthContext<'_>| {
            if matches!(
                context.action,
                AuthAction::Insert {
                    table_name: "prompt_label_history"
                }
            ) && deny.load(Ordering::Acquire)
            {
                Authorization::Deny
            } else {
                Authorization::Allow
            }
        }));
    }

    window.key("labels-v2", "End");
    window.press("labels-set-candidate");
    window.until(|w| {
        w.text
            .values()
            .any(|s| s == "Could not save the label. Try again.")
    });
    assert_eq!(window.text[&window.id("labels-candidate")], "Candidate: v2");
    assert!(window.find("labels-history-1").is_none());
    assert_eq!(api::label_history(id.clone(), &state).unwrap(), original);
    window.press("labels-refresh");
    window.until(|w| w.find("labels-candidate").is_some());
    assert_eq!(window.text[&window.id("labels-candidate")], "Candidate: v2");

    denied.store(false, Ordering::Release);
    window.key("labels-v2", "End");
    window.press("labels-set-candidate");
    window.until(|w| w.text.values().any(|s| s == "Candidate: v1"));
    assert!(window.text[&window.id("labels-history-0")].contains("Candidate · Move · v2 → v1"));
}
