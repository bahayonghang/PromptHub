use prompthub_core::{
    commands::evaluation as operations, error::CommandResult, models::*, state::AppState,
};
use tauri::Manager;

#[tauri::command(rename = "evaluation.profileList")]
pub fn profile_list(
    state: tauri::State<'_, AppState>,
) -> CommandResult<Vec<ExecutionProfileRevision>> {
    operations::profile_list(&state).into()
}

#[tauri::command(rename = "evaluation.profileSave")]
pub fn profile_save(
    input: ExecutionProfileInput,
    state: tauri::State<'_, AppState>,
) -> CommandResult<ExecutionProfileRevision> {
    operations::profile_save(input, &state).into()
}

#[tauri::command(rename = "evaluation.render")]
pub fn render(
    prompt_revision_id: String,
    inputs: std::collections::BTreeMap<String, String>,
    state: tauri::State<'_, AppState>,
) -> super::LibraryResponse<RenderedPrompt> {
    super::library_reply(&state, || {
        operations::render(prompt_revision_id, inputs, &state)
    })
}

#[tauri::command(rename = "evaluation.run")]
pub async fn run<R: tauri::Runtime>(
    request_id: String,
    input: PromptRunInput,
    app: tauri::AppHandle<R>,
) -> super::LibraryResponse<PromptRun> {
    let sink = super::events::TauriEvaluationEventSink::new(app.clone(), request_id.clone());
    let state = app.state::<AppState>();
    super::library_reply_async(&state, operations::run(&request_id, input, &state, &sink)).await
}

#[tauri::command(rename = "evaluation.runList")]
pub fn run_list(state: tauri::State<'_, AppState>) -> super::LibraryResponse<Vec<PromptRun>> {
    super::library_reply(&state, || operations::run_list(&state))
}

#[tauri::command(rename = "evaluation.runGet")]
pub fn run_get(id: String, state: tauri::State<'_, AppState>) -> super::LibraryResponse<PromptRun> {
    super::library_reply(&state, || operations::run_get(id, &state))
}

#[tauri::command(rename = "evaluation.cancel")]
pub fn cancel(request_id: String, state: tauri::State<'_, AppState>) -> CommandResult<()> {
    operations::cancel(request_id, &state).into()
}

#[tauri::command(rename = "evaluation.testSetList")]
pub fn test_set_list(state: tauri::State<'_, AppState>) -> CommandResult<Vec<TestSet>> {
    operations::test_set_list(&state).into()
}

#[tauri::command(rename = "evaluation.testSetSave")]
pub fn test_set_save(
    input: TestSetInput,
    state: tauri::State<'_, AppState>,
) -> CommandResult<TestSet> {
    operations::test_set_save(input, &state).into()
}

#[tauri::command(rename = "evaluation.testSetExport")]
pub fn test_set_export(id: String, state: tauri::State<'_, AppState>) -> CommandResult<String> {
    operations::test_set_export(id, &state).into()
}

#[tauri::command(rename = "evaluation.testSetImport")]
pub fn test_set_import(json: String, state: tauri::State<'_, AppState>) -> CommandResult<TestSet> {
    operations::test_set_import(json, &state).into()
}

#[tauri::command(rename = "evaluation.evaluatorList")]
pub fn evaluator_list(state: tauri::State<'_, AppState>) -> CommandResult<Vec<EvaluatorConfig>> {
    operations::evaluator_list(&state).into()
}

#[tauri::command(rename = "evaluation.evaluatorCreate")]
pub fn evaluator_create(
    input: EvaluatorInput,
    state: tauri::State<'_, AppState>,
) -> CommandResult<EvaluatorConfig> {
    operations::evaluator_create(input, &state).into()
}

#[tauri::command(rename = "evaluation.matrixRun")]
pub async fn matrix_run<R: tauri::Runtime>(
    request_id: String,
    input: EvaluationMatrixInput,
    app: tauri::AppHandle<R>,
) -> super::LibraryResponse<EvaluationRunDetail> {
    let sink = super::events::TauriEvaluationEventSink::new(app.clone(), request_id.clone());
    let state = app.state::<AppState>();
    super::library_reply_async(
        &state,
        operations::matrix_run(&request_id, input, &state, &sink),
    )
    .await
}

#[tauri::command(rename = "evaluation.matrixRetry")]
pub async fn matrix_retry<R: tauri::Runtime>(
    request_id: String,
    id: String,
    app: tauri::AppHandle<R>,
) -> super::LibraryResponse<EvaluationRunDetail> {
    let sink = super::events::TauriEvaluationEventSink::new(app.clone(), request_id.clone());
    let state = app.state::<AppState>();
    super::library_reply_async(
        &state,
        operations::matrix_retry(&request_id, id, &state, &sink),
    )
    .await
}

#[tauri::command(rename = "evaluation.matrixList")]
pub fn matrix_list(state: tauri::State<'_, AppState>) -> CommandResult<Vec<EvaluationRun>> {
    operations::matrix_list(&state).into()
}

#[tauri::command(rename = "evaluation.matrixGet")]
pub fn matrix_get(
    id: String,
    state: tauri::State<'_, AppState>,
) -> CommandResult<EvaluationRunDetail> {
    operations::matrix_get(id, &state).into()
}

#[tauri::command(rename = "evaluation.manualResult")]
pub fn manual_result(
    cell_id: String,
    evaluator_id: String,
    passed: bool,
    evidence: String,
    state: tauri::State<'_, AppState>,
) -> CommandResult<EvaluationCell> {
    operations::manual_result(cell_id, evaluator_id, passed, evidence, &state).into()
}

#[tauri::command(rename = "evaluation.labelList")]
pub fn label_list(
    prompt_id: String,
    state: tauri::State<'_, AppState>,
) -> CommandResult<Vec<PromptLabel>> {
    operations::label_list(prompt_id, &state).into()
}

#[tauri::command(rename = "evaluation.labelMove")]
pub fn label_move(
    prompt_id: String,
    label: String,
    prompt_revision_id: String,
    state: tauri::State<'_, AppState>,
) -> CommandResult<PromptLabel> {
    operations::label_move(prompt_id, label, prompt_revision_id, &state).into()
}

#[tauri::command(rename = "evaluation.labelRollback")]
pub fn label_rollback(
    prompt_id: String,
    label: String,
    prompt_revision_id: String,
    state: tauri::State<'_, AppState>,
) -> CommandResult<PromptLabel> {
    operations::label_rollback(prompt_id, label, prompt_revision_id, &state).into()
}

#[tauri::command(rename = "evaluation.labelHistory")]
pub fn label_history(
    prompt_id: String,
    state: tauri::State<'_, AppState>,
) -> CommandResult<Vec<PromptLabelHistory>> {
    operations::label_history(prompt_id, &state).into()
}
