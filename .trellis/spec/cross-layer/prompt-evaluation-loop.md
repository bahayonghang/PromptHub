# Prompt Evaluation Loop

## 1. Scope / Trigger

Use this contract when changing chat prompt definitions, execution profiles,
provider requests, prompt runs, test sets, evaluators, evaluation matrices,
cache behavior, or baseline/candidate labels. The flow crosses SQLite, Rust
services, typed operations and `native/src/editor/form/playground/`.
Provider transport rules apply to outbound requests, not the local
deterministic provider.

## 2. Signatures

`crates/core/src/commands/evaluation.rs` returns typed results with `AppError`.
The desktop starts work with the editor's `AuthorizationSnapshot`, an input,
`&AppState`, `&dyn EvaluationEventSink` and an `on_admitted` callback:

| Operation | Input | Success |
| --- | --- | --- |
| `run_at` | `PromptRunInput` (prompt and profile revision IDs, inputs, optional test case ID) | `PromptRun` |
| `matrix_run_at` | `EvaluationMatrixInput` | `EvaluationRunDetail` |
| `matrix_retry_at` | Existing evaluation run ID | New `EvaluationRunDetail` |

- Profiles: `profile_list`, `profile_save_at`. Preview: `render`. History:
  `prompt_history` pages summaries by prompt; `run_get` loads a run.
- Cases and scoring: `test_set_list`, `test_set_save`, `test_set_import`,
  `test_set_export`, `evaluator_list`, `evaluator_create`, `manual_result_at`.
- Review: `matrix_list`, `matrix_get`, `label_list`, `label_targets`,
  `label_move_at`, `label_rollback_at`, `label_history`.

Core allocates a request ID and gives `on_admitted` the specific
`RequestHandle`. Keep one cancellation slot per admission, including queued
delivery. Dropping the view or cancelling before delivery must cancel that
request alone. The sink receives `emit_run_chunk(run_id, chunk)`,
`emit_run_terminal(run_id, status)` and
`emit_matrix_progress(id, completed, total, cell)`. Enqueue without blocking
the key mutex. Gate chunks and progress on current access and cancellation;
stop starting cells after authorization loss. A terminal notification is not
permission to publish stale output. Check view and authorization again on
delivery. Retain the operation lease through provider awaits and final SQL.

Schema version 4 adds `prompts.messages`, `prompt_versions.messages`, and the
evaluation tables `execution_profile_revisions`, `prompt_runs`, `test_sets`,
`test_cases`, `evaluator_configs`, `evaluation_runs`, `evaluation_cells`,
`prompt_labels`, and `prompt_label_history`.

## 3. Contracts

- `messages` is an ordered JSON array of `{ role, content }`; role is `system`,
  `user`, or `assistant`. An empty array means the legacy text definition uses
  `systemPrompt` plus `userPrompt`.
- Rendering happens in Rust against an exact immutable prompt revision. Required
  variables must resolve from inputs or defaults before any provider call.
- Profile changes append `ExecutionProfileRevision`; they never mutate an older
  revision. Read models expose only `has_credential`, never the credential value.
  An omitted credential may retain the selected source revision's encrypted
  credential only for the same provider and endpoint. An explicit empty
  credential clears it. Never substitute another revision's credential when
  editing an older one.
- Credentials are AES-GCM `ENC::` values. Creating or using a credential
  requires the library to be unlocked, and master-password changes re-key every
  profile revision atomically with private Prompt content.
- Private `prompt_runs` inputs, rendered messages, and output are sealed with
  the current DEK at insert and at result commit. Those steps share the
  encryption mutex with password rotation and unlock key publication: obtain a
  database connection first, then the mutex, then any write transaction. The
  mutex is not held across the provider await. A password change that finishes
  while a private run is in flight leaves the completed row decryptable under
  the new key, including after lock/unlock with the new password. If the
  library is locked at private result commit, discard the result, persist
  terminal `error` without plaintext output, emit the matching terminal event,
  and return `LOCKED`. Failed verification or a rolled-back rotation publishes
  no replacement key.
- Native provider traffic is constructed in Rust. `openai-compatible` endpoints
  pass shared DNS-pinned SSRF validation on the initial URL and every redirect.
  HTTP origin is scheme, host, and effective port; explicit default ports 80/443
  match the omitted-port form. Authorization is forwarded only while every hop
  remains on that origin. After a hop leaves the origin, later hops never
  restore Authorization. The production evaluation adapter passes `false`
  for private-network access even if a storage connection allows it. Keep
  credential-bearing transport in core, not in the editor.
- OpenAI-compatible SSE is decoded one complete line at a time while bytes
  arrive. Each content delta calls `emit_run_chunk` immediately; buffering
  the complete response before emitting chunks does not satisfy streaming.
- After preflight a provider run writes a `prompt_runs` row and ends as
  `success`, `error`, or `cancelled`, with duration and optional usage.
  Desktop startup finalizes interrupted `running` runs, cells and matrices as
  `error`. History lists summaries without loading inputs, messages or output.
- Matrix ordering is revision, then profile, then test-case order. Cancellation
  persists remaining pending and running cells as cancelled. A persisted
  cancelled child is incompatible with parent success: a matrix cancelled while
  its only or last cell is executing remains cancelled at the parent. That
  terminal state is reconciled at the final completion boundary, not only on
  the next cell's pre-check. Commit the processed cell and counters together.
  An in-flight cancelled cell counts as processed and failed, not as a
  scored evaluator result. Unstarted cells enter neither counter. Retry
  creates a new attributable run.
- A cell-level preflight failure, such as a missing render variable, is persisted
  as terminal `error` evidence without a `promptRunId`; it must not leave the
  cell or parent evaluation run in `running` or abort later cells.
- Cache keys include exact prompt revision, profile revision, normalized inputs,
  expected output, evaluator configs, and `RUNTIME_VERSION`. Only successful
  cells with matching successful prompt runs are reusable. Check private
  revision access even on hits and keep hits visible on the new cell.
  Reset manual judgments to skipped on reuse; a review belongs to one cell.
- Manual results stay skipped until explicitly reviewed. Deterministic evaluator
  evidence is retained per cell; failed and skipped cases remain inspectable.
- `baseline` and `candidate` are movable pointers. A move or rollback appends
  `prompt_label_history` and never mutates prompt/evaluation history.

## 4. Validation & Error Matrix

| Condition | Error / behavior |
|-----------|------------------|
| Text body and messages are both empty | `VALIDATION`; no Prompt write |
| Message role is outside the three-role catalog | `VALIDATION`; no revision |
| Required render variable is missing | `VALIDATION`; no provider call/run; a matrix records a terminal error cell and continues |
| Credential is saved or used while locked | `UNAUTHORIZED`; no plaintext; no `prompt_runs` row |
| Library is locked when a private run result is committed | `LOCKED`; persist terminal `error` without plaintext output |
| Provider endpoint is local/private or resolves privately | `SSRF_BLOCKED` before the initial `prompt_runs` insert and again on every redirect hop |
| Provider redirects to a blocked host | `SSRF_BLOCKED` in transport before contacting that hop; the started run records terminal `error` |
| Provider redirect leaves HTTP origin (host, scheme, or effective port) | drop Authorization; do not restore it on later hops |
| Provider timeout/network/malformed response | terminal `error` run record |
| Request is cancelled | terminal `cancelled` run/cells; no failed score; parent matrix is `cancelled` even when the only or last cell is the cancelled one |
| Regex config is invalid | `VALIDATION`; evaluator is not created |
| Missing numeric threshold or invalid operator | `VALIDATION`; no evaluator created |
| Invalid or non-finite numeric output | Failed matrix result with evidence and no score |
| Matrix input omits revisions/profiles/evaluators/cases | `VALIDATION` |
| Label target was not successfully evaluated | `VALIDATION`; label unchanged |

## 5. Good / Base / Bad Cases

- Good: render a three-message few-shot revision, run two revisions across two
  profiles and 20 cases, inspect every result, rerun with visible cache hits,
  then move `candidate` with an audit entry.
- Base: run a public text revision with a credential-free deterministic mock;
  import/export an empty or simple test set; manual results remain skipped.
- Bad: save a plaintext key, call localhost, restore Authorization after a
  cross-origin redirect, buffer an SSE response before emitting chunks, abort a
  matrix on one preflight error, reuse cache after an evaluator change, lose
  message order, treat cancellation as failure, or show an aggregate without
  failed/skipped cell evidence.

## 6. Tests Required

- Prompt/revision: role order, few-shot assistant messages, Unicode variables,
  private at-rest ciphertext, locked redaction, re-key, rollback, and portable
  round-trip.
- Profile/provider: DTO redaction, encrypted storage, re-key, SSRF local/private
  rejection with no `prompt_runs` row, redirect re-check, timeout/cancel,
  malformed response, and optional usage provenance. Observe constructed
  requests: same-origin and default-port redirects keep Authorization; host,
  scheme, or effective-port changes drop it; A-to-B-to-B and A-to-B-to-A never
  restore it. Live-provider smoke is opt-in only.
- Run/matrix: success/error/cancel persistence, restart reads, deterministic
  ordering, 20-case progress, preflight-error terminalization, partial failure,
  retry, cache hit and invalidation. A cancelled matrix must not persist
  remaining cells as `error` or `running`, and must not report parent
  `success` when the only or last cell was cancelled during execution.
  Private runs that overlap password rotation must stay decryptable under the
  current key; locked private completion discards output and records `LOCKED`.
- Provider streaming: split SSE input across transport chunks and assert each
  completed content line emits immediately while usage metadata is retained.
- Evaluators/labels: exact/contains/regex/numeric/manual evidence, manual update,
  aggregate visibility, evaluated-target enforcement, history and rollback.
- Desktop: dispose before and after admission; stop a stream without cancelling
  an unrelated request. Reject queued output after lock/unlock. Check keyboard
  access, textual statuses, seven catalogs and narrow/default layouts.
- Run `just ci`. For interactive coverage, use the deterministic provider and
  an isolated library. Do not infer live service acceptance from that run.

## 7. Wrong vs Correct

Wrong: build a credential-bearing HTTP request in the editor or cancel by
looking up a string ID that may now belong to another request.

Correct: submit `PromptRunInput` to `run_at` and retain its own cancellation
handle. Core resolves the encrypted profile, renders the immutable revision,
checks every outbound hop, persists the terminal run and emits typed progress.
