use super::*;
use prompthub_core::{
    commands::evaluation as api,
    models::{EvaluatorInput, ExecutionProfileInput, TestCaseInput, TestSetInput},
};
use serde_json::json;

fn recorded(state: &Arc<AppState>, private: bool) -> (String, Window) {
    if private {
        security_set_master_password("synthetic review passphrase".into(), state).unwrap();
    }
    let id = prompt_create(
        PromptCreate {
            title: "Review greetings".into(),
            user_prompt: "Hello {{who}}".into(),
            is_private: Some(private),
            variables: Some(vec![Variable {
                name: "who".into(),
                label: None,
                r#type: "text".into(),
                required: true,
                default_value: None,
                options: None,
            }]),
            ..Default::default()
        },
        state,
    )
    .unwrap()
    .id;
    api::profile_save(
        ExecutionProfileInput {
            profile_id: None,
            name: "Echo".into(),
            provider: "mock".into(),
            endpoint: None,
            model: "local".into(),
            parameters: json!({}),
            credential: None,
        },
        state,
    )
    .unwrap();
    api::test_set_save(
        TestSetInput {
            id: None,
            name: "People".into(),
            cases: ["", "Ada", "Ben", "Cy"]
                .into_iter()
                .enumerate()
                .map(|(i, who)| TestCaseInput {
                    id: None,
                    name: format!("Person {i}"),
                    inputs: [("who".into(), who.into())].into(),
                    expected_output: None,
                    annotations: json!({}),
                })
                .collect(),
        },
        state,
    )
    .unwrap();
    api::evaluator_create(
        EvaluatorInput {
            name: "Tone".into(),
            kind: "manual".into(),
            config: json!({}),
        },
        state,
    )
    .unwrap();
    let mut window = Window::new(state.clone(), by_title());
    window.key(&format!("prompt-row-{id}"), "Enter");
    window.until(|w| w.find("editor-body").is_some());
    window.press("editor-playground");
    window.until(|w| w.find("play-setup").is_some());
    window.press("play-matrix");
    window.until(|w| w.find("matrix-set-0").is_some());
    for control in [
        "matrix-set-0",
        "matrix-revision-0",
        "matrix-profile-0",
        "matrix-evaluator-0",
        "matrix-run",
    ] {
        window.press(control);
    }
    window.until(|w| w.find("matrix-cell-3").is_some());
    (id, window)
}

#[test]
fn keyboard_picks_only_the_last_two_and_switches_recorded_evidence() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let (_, mut window) = recorded(&state.state, false);
    let set = api::test_set_list(&state).unwrap().remove(0);
    api::test_set_save(
        TestSetInput {
            id: Some(set.id),
            name: set.name,
            cases: set
                .cases
                .into_iter()
                .map(|case| TestCaseInput {
                    id: Some(case.id),
                    name: case.name,
                    inputs: [("who".into(), "Edited later".into())].into(),
                    expected_output: None,
                    annotations: json!({}),
                })
                .collect(),
        },
        &state,
    )
    .unwrap();
    window.press("play-setup");
    window.press("play-matrix");
    window.until(|w| w.find("matrix-record-0").is_some());
    window.press("matrix-record-0");
    window.until(|w| w.find("matrix-cell-0").is_some());
    window.key("matrix-cell-0", "Enter");
    window.key("matrix-cell-0", "ArrowDown");
    window.key("matrix-cell-1", "Enter");
    window.press("review-outputs");
    window.until(|w| w.find("review-output-1").is_some());
    assert!(window.label("review-output-0").contains("No prompt run"));
    assert!(
        window
            .label("review-output-0")
            .contains("required variable")
    );
    assert!(window.label("review-output-1").contains("Hello Ada"));
    window.press("review-cell");
    window.key("matrix-cell-1", "End");
    assert_eq!(window.focus, Some(window.id("matrix-cell-3")));
    window.key("matrix-cell-3", "Enter");
    window.key("matrix-cell-3", "ArrowUp");
    window.press("review-inputs");
    window.until(|w| w.find("review-input-1").is_some());
    assert!(window.label("review-input-0").contains("who: Ada"));
    assert!(window.label("review-input-1").contains("who: Cy"));
    assert!(!window.text.values().any(|v| v.contains("Edited later")));
    window.press("review-checks");
    window.until(|w| w.find("review-check-1").is_some());
    assert!(
        window
            .label("review-check-0")
            .contains("Tone · Manual review · Skipped")
    );
    assert!(
        window
            .label("review-check-1")
            .contains("Awaiting manual review")
    );
    window.press("review-outputs");
    window.until(|w| w.find("review-output-1").is_some());
    assert!(window.label("review-output-0").contains("v1 · Echo v1"));
    assert!(window.label("review-output-0").contains("Hello Ada"));
    assert!(window.label("review-output-1").contains("Hello Cy"));
    for side in ["review-output-0", "review-output-1"] {
        let bounds = window.core.measure(window.id(side)).unwrap();
        assert!(bounds.frame.size.height.0 >= 48., "{side} is not readable");
    }
    window.key("review-output-1", "PageDown");
    window.until(|w| {
        w.scroll
            .get(&w.id("editor-scroll"))
            .is_some_and(|y| *y > 0.)
    });
    window.press("review-cell-0");
    assert_eq!(window.focus, Some(window.id("matrix-cell-1")));
    window.key("matrix-cell-1", "Enter");
    window.press("review-outputs");
    window.until(|w| w.find("review-output-0").is_some());
    assert!(window.label("review-output-0").contains("Hello Cy"));
    assert!(window.find("review-output-1").is_none());
    assert_eq!(api::run_list(&state).unwrap().len(), 3);
}

#[test]
fn manual_decisions_require_save_and_refresh_counts_without_losing_the_pair() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let (_, mut window) = recorded(&state.state, false);
    assert!(window.find("review-pass-0").is_none());
    assert_eq!(
        window.text[&window.id("review-pending")],
        "Awaiting review: 3"
    );
    window.key("matrix-cell-0", "ArrowDown");
    window.key("matrix-cell-1", "Enter");
    window.key("matrix-cell-1", "ArrowDown");
    window.key("matrix-cell-2", "Enter");
    let run = api::matrix_list(&state).unwrap().remove(0);
    let original = api::matrix_get(run.id.clone(), &state).unwrap();
    assert!(window.text[&window.id("matrix-result-0")].contains("Skipped"));
    window.press("review-save-0");
    window.press("review-pass-0");
    window.press("review-cancel-0");
    assert_eq!(window.focus, Some(window.id("matrix-cell-2")));
    window.press("review-save-0");
    assert_eq!(api::matrix_get(run.id.clone(), &state).unwrap(), original);
    assert_eq!(
        window.text[&window.id("review-pending")],
        "Awaiting review: 3"
    );

    window.press("review-fail-0");
    window.press("review-save-0");
    window.until(|w| {
        w.find("review-pending")
            .is_some_and(|node| w.text[&node] == "Awaiting review: 2")
    });
    assert!(window.text[&window.id("matrix-summary")].contains("4/4 · Failed: 2"));
    assert_eq!(window.focus, Some(window.id("matrix-cell-2")));
    assert!(window.text[&window.id("matrix-result-0")].contains("Failed"));
    assert_eq!(
        window.text[&window.id("matrix-evidence-0")],
        "Manual review"
    );
    window.press("review-checks");
    window.until(|w| w.find("review-check-1").is_some());
    assert!(window.label("review-check-0").contains("Skipped"));
    assert!(window.label("review-check-1").contains("Manual review"));
    window.press("review-cell-0");
    window.press("review-pass-0");
    window.press("review-save-0");
    window.until(|w| {
        w.find("review-pending")
            .is_some_and(|node| w.text[&node] == "Awaiting review: 1")
    });
    window.press("matrix-back");
    assert!(window.label("matrix-record-0").contains("4/4 · Failed: 2"));
    window.press("matrix-record-0");
    window.until(|w| w.find("matrix-cell-0").is_some());
    window.key("matrix-cell-0", "ArrowDown");
    assert!(window.text[&window.id("matrix-result-0")].contains("Passed"));
    assert_eq!(
        window.text[&window.id("matrix-evidence-0")],
        "Manual review"
    );
    window.press("review-fail-0");
    window.press("review-cancel-0");
    assert!(window.text[&window.id("matrix-result-0")].contains("Passed"));
    let saved = api::matrix_get(run.id, &state).unwrap();
    assert_eq!(saved.cells[1].results[0].passed, Some(true));
    assert_eq!(saved.cells[2].results[0].passed, Some(false));
    assert!(saved.cells[3].results[0].skipped);
    assert_eq!(saved.cells[3], original.cells[3]);
    window.press("matrix-retry");
    window.until(|w| w.find("matrix-source").is_some());
    assert_eq!(
        window.text[&window.id("review-pending")],
        "Awaiting review: 3"
    );
    window.key("matrix-cell-0", "ArrowDown");
    window.key("matrix-cell-1", "Enter");
    window.press("review-checks");
    window.until(|w| w.find("review-check-0").is_some());
    assert!(window.label("review-check-0").contains("Reused"));
    assert!(window.label("review-check-0").contains("Skipped"));
}

#[test]
fn missing_recorded_child_removes_comparison_instead_of_substituting_another_run() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let (_, mut window) = recorded(&state.state, false);
    window.press("matrix-cell-1");
    window.press("matrix-cell-2");
    window.press("review-outputs");
    window.until(|w| w.find("review-output-1").is_some());
    assert!(window.label("review-output-1").contains("Hello Ben"));
    let id = api::matrix_list(&state).unwrap().remove(0).id;
    let detail = api::matrix_get(id, &state).unwrap();
    let db = state.pool.lock().unwrap().as_ref().unwrap().get().unwrap();
    db.execute(
        "DELETE FROM prompt_runs WHERE id=?1",
        [&detail.cells[2].prompt_run_id],
    )
    .unwrap();
    window.press("review-inputs");
    assert!(window.find("review-output-1").is_none());
    window.until(|w| {
        w.find("play-notice")
            .is_some_and(|id| w.text[&id].contains("unavailable"))
    });
    assert!(window.find("review-input-0").is_none());
    assert!(window.find("review-picked").is_none());
    assert!(!window.text.values().any(|s| s.contains("Hello Ben")));
}

#[test]
fn lock_discards_private_comparison_and_review_actions() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let (_, mut window) = recorded(&state.state, true);
    window.press("matrix-cell-1");
    window.press("matrix-cell-2");
    window.press("review-outputs");
    window.until(|w| w.find("review-output-1").is_some());
    assert!(window.label("review-output-0").contains("Hello Ada"));
    window.press("editor-lock");
    assert!(window.find("review-picked").is_none());
    assert!(window.find("review-output-0").is_none());
    assert!(window.find("review-save-0").is_none());
    assert!(
        !window
            .text
            .values()
            .any(|v| v.contains("Hello Ada") || v.contains("Hello Ben"))
    );
}

#[test]
fn denied_review_write_keeps_committed_evidence_and_pending_cases() {
    use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let (_, mut window) = recorded(&state.state, false);
    let id = api::matrix_list(&state).unwrap().remove(0).id;
    let before = api::matrix_get(id.clone(), &state).unwrap();
    let pool = state.pool.lock().unwrap().clone().unwrap();
    let dbs: Vec<_> = (0..pool.max_size()).map(|_| pool.get().unwrap()).collect();
    for db in dbs {
        db.authorizer(Some(|ctx: AuthContext<'_>| {
            if matches!(
                ctx.action,
                AuthAction::Update {
                    table_name: "evaluation_cells",
                    ..
                }
            ) {
                Authorization::Deny
            } else {
                Authorization::Allow
            }
        }));
    }
    window.key("matrix-cell-0", "ArrowDown");
    window.press("review-fail-0");
    window.press("review-save-0");
    window.until(|w| {
        w.find("play-notice")
            .is_some_and(|id| w.text[&id].contains("Could not save"))
    });
    assert_eq!(
        window.text[&window.id("review-pending")],
        "Awaiting review: 3"
    );
    assert!(window.text[&window.id("matrix-result-0")].contains("Skipped"));
    assert_eq!(api::matrix_get(id, &state).unwrap(), before);
}
