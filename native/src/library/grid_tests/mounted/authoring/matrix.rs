use super::*;
use prompthub_core::{
    commands::evaluation as api,
    models::{EvaluatorInput, ExecutionProfileInput, TestCaseInput, TestSetInput},
};
use serde_json::json;

fn fixture(state: &AppState, delay: u64) -> String {
    let prompt = prompt_create(
        PromptCreate {
            title: "Greetings".into(),
            user_prompt: "Hi {{who}}".into(),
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
    .unwrap();
    for name in ["Alpha", "Beta"] {
        api::profile_save(
            ExecutionProfileInput {
                profile_id: None,
                name: name.into(),
                provider: "mock".into(),
                endpoint: None,
                model: "local".into(),
                parameters: json!({"delayMs": delay}),
                credential: None,
            },
            state,
        )
        .unwrap();
    }
    api::test_set_save(
        TestSetInput {
            id: None,
            name: "People".into(),
            cases: vec![
                TestCaseInput {
                    id: None,
                    name: "Missing".into(),
                    inputs: Default::default(),
                    expected_output: None,
                    annotations: json!({}),
                },
                TestCaseInput {
                    id: None,
                    name: "Traveler".into(),
                    inputs: [("who".into(), "Ada".into())].into(),
                    expected_output: Some("Hi Ada".into()),
                    annotations: json!({}),
                },
            ],
        },
        state,
    )
    .unwrap();
    api::evaluator_create(
        EvaluatorInput {
            name: "Greeting".into(),
            kind: "exact".into(),
            config: json!({}),
        },
        state,
    )
    .unwrap();
    prompt.id
}

fn open(state: Arc<AppState>, id: &str, revise: bool) -> Window {
    let mut window = Window::new(state, by_title());
    window.key(&format!("prompt-row-{id}"), "Enter");
    window.until(|w| w.find("editor-body").is_some());
    if revise {
        window.type_value("editor-body", "Hello {{who}}");
        window.press("editor-save");
        window.until(|w| w.text.values().any(|s| s == "Saved"));
    }
    window.press("editor-playground");
    window.until(|w| w.find("play-setup").is_some());
    window.press("play-matrix");
    window.until(|w| w.find("matrix-set-0").is_some());
    window
}

#[test]
fn matrix_order_render_error_and_keyboard_evidence() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let id = fixture(&state, 0);
    let mut window = open(state.state.clone(), &id, true);
    window.press("matrix-set-0");
    window.press("matrix-revision-1");
    window.press("matrix-revision-0");
    window.press("matrix-profile-1");
    window.press("matrix-profile-0");
    window.press("matrix-evaluator-0");
    window.press("matrix-run");
    window.until(|w| w.find("matrix-cell-7").is_some());
    assert!(
        window
            .label("matrix-cell-0")
            .contains("v2 · Alpha v1 · Missing")
    );
    assert!(
        window
            .label("matrix-cell-2")
            .contains("v2 · Beta v1 · Missing")
    );
    assert!(
        window
            .label("matrix-cell-4")
            .contains("v1 · Alpha v1 · Missing")
    );
    assert!(
        window
            .label("matrix-cell-7")
            .contains("v1 · Beta v1 · Traveler")
    );
    assert!(window.text[&window.id("matrix-summary")].contains("8/8 · Failed: 6"));
    assert!(window.text[&window.id("matrix-error")].contains("required variable `who`"));
    assert!(window.find("matrix-child").is_none());
    let first = window.id("matrix-cell-0");
    window.key("matrix-cell-0", "ArrowDown");
    assert_eq!(window.focus, Some(window.id("matrix-cell-1")));
    assert!(window.text[&window.id("matrix-result-0")].contains("Failed"));
    assert!(window.text[&window.id("matrix-evidence-0")].contains("Hi Ada"));
    window.key("matrix-cell-1", "End");
    assert_eq!(window.focus, Some(window.id("matrix-cell-7")));
    assert!(window.text[&window.id("matrix-result-0")].contains("Passed"));
    window.press("matrix-child");
    window.until(|w| w.find("play-result").is_some());
    assert!(window.text.values().any(|s| s == "Hi Ada"));
    window.key("matrix-cell-7", "Home");
    assert_eq!(window.focus, Some(first));
    assert!(window.find("play-result").is_none());
    assert_eq!(api::run_list(&state).unwrap().len(), 4);
}

#[test]
fn matrix_paged_keys_and_changed_cases_keep_original_evidence() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let id = fixture(&state, 0);
    let mut window = open(state.state.clone(), &id, false);
    let set = api::test_set_list(&state).unwrap().remove(0);
    let mut input = TestSetInput {
        id: Some(set.id),
        name: set.name,
        cases: (0..10)
            .map(|i| TestCaseInput {
                id: None,
                name: format!("Person {i}"),
                inputs: [("who".into(), i.to_string())].into(),
                expected_output: Some(format!("Hi {i}")),
                annotations: json!({}),
            })
            .collect(),
    };
    let cases = api::test_set_save(input.clone(), &state).unwrap().cases;
    window.press("play-setup");
    window.press("play-matrix");
    window.until(|w| w.find("matrix-set-0").is_some());
    window.press("matrix-set-0");
    window.press("matrix-revision-0");
    window.press("matrix-profile-0");
    window.press("matrix-evaluator-0");
    window.press("matrix-run");
    window.until(|w| w.find("matrix-cell-0").is_some());
    window.key("matrix-cell-0", "End");
    assert_eq!(window.focus, Some(window.id("matrix-cell-9")));
    assert!(window.text[&window.id("matrix-evidence-0")].contains("Hi 9"));
    window.key("matrix-cell-9", "PageUp");
    assert!(window.text[&window.id("matrix-evidence-0")].contains("Hi 1"));
    window.key("matrix-cell-1", "ArrowUp");
    assert_eq!(window.focus, Some(window.id("matrix-cell-0")));
    window.press("play-setup");
    input.name = "Edited".into();
    input.cases.truncate(1);
    input.cases[0].id = Some(cases[0].id.clone());
    input.cases[0].name = "Renamed".into();
    input.cases[0].expected_output = Some("Changed expectation".into());
    api::test_set_save(input, &state).unwrap();
    window.press("play-matrix");
    window.until(|w| w.find("matrix-record-0").is_some());
    window.press("matrix-record-0");
    window.until(|w| w.find("matrix-cell-0").is_some());
    assert!(window.label("matrix-cell-0").contains(&cases[0].id));
    assert!(window.text[&window.id("matrix-evidence-0")].contains("Hi 0"));
    assert!(window.text[&window.id("matrix-changed")].contains("Edited"));
    window.press("matrix-retry");
    window.until(|w| w.find("matrix-cell-0").is_some());
    assert!(window.label("matrix-cell-0").contains("Renamed"));
    assert!(!window.label("matrix-cell-0").contains("Reused"));
    assert!(window.text[&window.id("matrix-evidence-0")].contains("Changed expectation"));
    assert!(window.text[&window.id("matrix-summary")].contains("1/1 · Failed: 1"));
}

#[test]
fn matrix_cancel_before_admission_does_not_require_another_frame() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let id = fixture(&state, 0);
    let mut window = open(state.state.clone(), &id, false);
    window.press("matrix-set-0");
    window.press("matrix-revision-0");
    window.press("matrix-profile-0");
    window.press("matrix-evaluator-0");
    let registration = state.requests.lock().unwrap();
    window.press("matrix-run");
    window.press("matrix-cancel");
    drop(registration);

    // Delay rendering until the worker records its terminal state. The UI has
    // already accepted Cancel; processing a progress event must not be required.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        if let Some(run) = api::matrix_list(&state).unwrap().first()
            && run.status != "running"
        {
            assert_eq!(run.status, "cancelled");
            break;
        }
        window
            .wake
            .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
            .unwrap();
    }
    window.render();
    window.until(|w| w.find("matrix-summary").is_some());
    assert!(window.text[&window.id("matrix-summary")].contains("Cancelled"));
    assert!(api::run_list(&state).unwrap().is_empty());
}

#[test]
fn matrix_progress_cancel_last_cell_reopen_and_retry_with_cache() {
    let root = tempfile::tempdir().unwrap();
    let state = startup::open(root.path()).unwrap();
    let id = fixture(&state, 1500);
    let mut window = open(state.state.clone(), &id, false);
    window.press("matrix-set-0");
    window.press("matrix-revision-0");
    window.press("matrix-profile-0");
    window.press("matrix-evaluator-0");
    window.press("matrix-run");
    window.until(|w| {
        w.find("matrix-progress")
            .is_some_and(|node| w.text[&node].contains("1/2"))
            && w.find("matrix-active-child").is_some()
    });
    let run = api::matrix_list(&state).unwrap().remove(0);
    assert!(window.text[&window.id("matrix-progress")].contains(&run.id));
    window.press("matrix-cancel");
    window.until(|w| w.find("matrix-summary").is_some());
    let summary = &window.text[&window.id("matrix-summary")];
    assert!(summary.contains("Cancelled"));
    assert!(summary.contains("2/2 · Failed: 2"));
    assert!(window.label("matrix-cell-1").contains("Cancelled"));
    assert!(window.find("matrix-progress").is_none());
    drop(window);
    drop(state);

    let state = startup::open(root.path()).unwrap();
    let mut window = open(state.state.clone(), &id, false);
    window.press("matrix-record-0");
    window.until(|w| w.find("matrix-summary").is_some());
    assert!(window.text[&window.id("matrix-summary")].contains("2/2 · Failed: 2"));
    window.press("matrix-retry");
    window.until(|w| w.find("matrix-summary").is_some());
    assert!(window.text[&window.id("matrix-summary")].contains("2/2 · Failed: 1"));
    assert!(!window.label("matrix-cell-1").contains("Reused"));
    assert!(window.text[&window.id("matrix-source")].contains(&run.id));
    let next = api::matrix_list(&state).unwrap().remove(0);
    assert_ne!(next.id, run.id);
    window.press("matrix-retry");
    window.until(|w| {
        w.find("matrix-source")
            .is_some_and(|node| w.text[&node].contains(&next.id))
    });
    assert!(!window.label("matrix-cell-0").contains("Reused"));
    assert!(window.label("matrix-cell-1").contains("Reused"));
    assert_eq!(api::run_list(&state).unwrap().len(), 2);
    assert_eq!(
        api::matrix_get(run.id, &state).unwrap().run.status,
        "cancelled"
    );
    window.press("matrix-back");
    window.press("matrix-record-2");
    window.until(|w| w.find("matrix-summary").is_some());
    assert!(window.text[&window.id("matrix-summary")].contains("Cancelled"));
}
