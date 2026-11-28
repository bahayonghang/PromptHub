# Research: Product architecture and critical workflow audit

- Query: Trace high-value failures across the Runtime Bridge, command layer, services, persistence, and native boundaries. Propose approval-ready repairs and tests.
- Scope: Internal repository review and isolated synthetic service probes.
- Date: 2026-09-30
- Active task: `.trellis/research/archive/2026-09/09-30-evergreen-five-harness-audit`
- Product baseline: The coordinator reports HEAD `bf3946c` with no product-source edits during this audit. Source and linked-library SHA256 values and UTC timestamps are in `evidence/product-probe-metadata.txt`.

## Findings

Two P1 defects were confirmed. The probe calls the actual compiled service APIs. The data-path check repeats the startup resolver used by `build_app_state`; the check does not launch Tauri. No product code, existing test, instruction file, adapter, lifecycle record, user database, provider, or credential was changed by this researcher.

| ID | Priority | Result | User-visible consequence |
| --- | --- | --- | --- |
| PRODUCT-01 | P1 | Reproduced against the service API | An import reports failure but retains imported database rows with missing media. |
| PRODUCT-02 | P1 | Reproduced against the service API and startup resolver | A configured data-directory change remains pending after the resolver runs again. The application continues to select the old directory. |

### PRODUCT-01: Media installation can fail after bundle database commit

**Contract.** `.trellis/spec/cross-layer/prompt-library-foundations.md:77-79` requires private-key validation, backup, media staging, database apply, media install, and then commit. Any failure must roll back database writes and remove new media.

**Call chain.** `src/features/prompts/api.ts:114` invokes `prompt.bundleImport`. `src-tauri/src/commands/portable.rs:35-55` obtains a connection and calls `portable::import_bundle`. The service owns database and filesystem changes.

**Cause.** `src-tauri/src/services/portable.rs:904-913` validates the bundle and current media, then creates a backup. The transaction starts at line 957. The transaction commits at lines 1045-1046. Media installation runs at line 1048. If media installation fails, lines 1058-1060 remove recorded new files, but the completed transaction cannot roll back. `validate_existing_media` only checks existing leaf paths at lines 1068-1081; a regular file in an ancestor path is not rejected by that check.

**Counterexample.** Create a valid public bundle with one prompt and `blocked/image.png`. In the target media root, create a regular file named `blocked`. The destination leaf does not exist, so preflight continues. The database commit succeeds. `fs::create_dir_all` at lines 1095-1098 then fails because `blocked` is a file.

Observed result from `evidence/product-probe-run.log`:

```text
portable: error_code=IO, error_message="failed to create media directory: Cannot create a file when that file already exists. (os error 183)", prompts_before=0, prompts_after=1, media_installed=false
```

The original target file remains unchanged. The synthetic database is in memory; filesystem fixtures stay under the task research directory. The result confirms failed-import partial database mutation. The probe does not claim native dialog coverage or process-crash atomicity.

**Why current tests miss the failure.** `media_conflict_rolls_back_database_and_cleans_staging` at `portable.rs:1315-1365` creates a conflicting existing leaf `image.png`. `validate_existing_media` rejects that condition before a transaction starts. The test does not reach the rollback path named in the test. The round-trip test at lines 1127-1175 exercises successful installation. The frontend test at `src/features/prompts/api.test.ts:115-140` verifies wire calls only.

**Proposed repair scope.**

| File | Required change | Required regression evidence |
| --- | --- | --- |
| `src-tauri/src/services/portable.rs` | Stage all media before mutation. Keep the database transaction open until media installation succeeds. Track every newly created file before a write can fail. Clean new files on install or commit failure; preserve pre-existing files. | The exact regular-file-ancestor counterexample returns an error with zero added rows and unchanged original files. |
| `src-tauri/src/services/portable.rs` tests | Add deterministic filesystem and database failure seams. Keep the existing conflict test, but make its preflight-only coverage clear. | Fail before the first install, after one new media file, during a write, and during commit. Compare prompts, revisions, references, folders, type definitions, and all pre-existing media before and after. Assert no new partial files or staging directories. |
| `src/features/prompts/promptStore.test.ts` | Extend only if the implementation changes how a failed import is surfaced. | A failed import leaves prior UI state usable and does not show a success result. Backend atomicity must be verified in Rust, not inferred from a fake bridge. |
| `.trellis/spec/cross-layer/prompt-library-foundations.md` | After approval, record the actual failure boundary and required fault-injection cases. | The documented sequence matches the implementation. State process-crash guarantees separately from returned-error rollback. |

Acceptance: focused portable-service regressions, `just fmt-check`, `just clippy`, `just test-rust`, and final `just ci`. The existing spec also requires an isolated native Tauri export/preview/import smoke. Native acceptance remains a separate gate. No real library restore is needed for development tests.

### PRODUCT-02: Startup never consumes the configured data path

**Contract.** `src-tauri/src/services/data_path.rs:4-9` states that the selected directory takes effect after restart. `get_status` at lines 445-450 explains the same behavior.

**Call chain.** `src/features/settings/api.ts:98` invokes `data.applyChange`. `src-tauri/src/commands/data_path.rs:21-23` locates the configuration under the active data directory. `data_path_apply_change` at line 64 passes that path and the selected target into the service. `services/data_path.rs:572-575` writes `data-path.json` and returns `restart_required=true`.

**Cause.** `src-tauri/src/lib.rs:42-48` builds every application state from `app_data_dir()` and `resolve_runtime_paths(&base)`. `services/data_path.rs:81-88` always returns fixed child directories, including `base/data`. The only production read of `read_configured_path` is `get_status` at line 452. No startup path selection consumes the stored target.

**Counterexample.** Under a fresh task-owned fake application base, invoke the real preview and switch APIs with a fake target. Resolve runtime paths again with the same base, exactly as `build_app_state` does at launch. The selected directory is not used. `get_status` continues to report a pending restart.

Observed result from `evidence/product-probe-run.log`:

```text
apply_restart_required=true
selected=<fixture>/selected-data
resolved_after_restart_simulation=<fixture>/fake-app-base/data
status_restart_required=true
```

The probe modifies synthetic paths under `research/evidence/product-fixtures-*` only. It does not change the real application data path, run startup, or open the desktop application.

**Why current tests miss the failure.** `apply_migrate_copies_data_and_writes_config` at `data_path.rs:976-994` checks copied files and stored JSON. `apply_switch_does_not_copy_but_writes_config` at lines 997-1013 checks the same one-process boundary. Neither runs the startup resolver after the change. `src-tauri/tests/data_path_properties.rs:10-20` explicitly covers only read-only preview. `src/features/settings/settingsStore.test.ts:387-405` injects a successful restart-required response.

**Required design decision before implementation.** The current `RuntimePaths` has five sibling directories under the application base (`data`, `media`, `rule`, `backup`, `log`), but the module introduction describes one directory for all application data. The repair must define whether the selected path is the SQLite data directory or an entire runtime root. The configuration authority must have a stable location that is readable after the switch. A startup-only patch must not leave the next configuration write inside an undiscoverable selected directory. Preserve existing wire names and make any migration of configuration format or location an explicit reviewed decision.

The recommended minimal contract changes only the `data` directory. Preserve the existing sibling `media`, `rule`, `backup`, and `log` roots. Any migration of the full runtime topology requires separate approval. The plan must also specify how the stable bootstrap pointer reads the current default `data/data-path.json` without losing the target on the second or third restart.

**Data-preservation constraint.** The current migrate path uses recursive byte copies (`data_path.rs:717`, `757-774`); the command keeps the current application ready. Before enabling path adoption, decide how to stop new writes and snapshot the live SQLite database through the final restart boundary. The backup code already provides a consistent-snapshot pattern at `services/sync.rs:843-898`. This report does not claim a reproduced concurrent-write or WAL corruption failure. The design must avoid making startup adoption expose a stale copy.

**Proposed repair scope.**

| File | Required change | Required regression evidence |
| --- | --- | --- |
| `src-tauri/src/services/data_path.rs` | Add an explicit startup-selection function that reads a stable configuration anchor. Keep the existing default resolver usable by isolated tests. Define validated fallback/error behavior. | No config selects the default. A valid synthetic config selects its target. Invalid, unavailable, relative, and unwritable targets follow the approved contract without silently creating an empty replacement library. |
| `src-tauri/src/lib.rs` | Build `AppState` from the selected startup paths and surface a selection failure through the existing startup error mechanism. | Test the extracted startup seam with synthetic roots; confirm the reported data path equals the database path that is opened. |
| `src-tauri/src/commands/data_path.rs` | Use the stable config anchor for status and apply operations. Preserve preview tokens and error codes. Add write quiescence/snapshot coordination if required by the approved migration design. | Apply a change, rebuild state, observe the target, and observe `restartRequired=false`. Change again from the selected location and verify second and third restarts. |
| `src-tauri/src/commands/startup.rs`, `src-tauri/tests/runtime_paths_properties.rs`, `src-tauri/tests/data_path_properties.rs` | Cover startup selection and the approved live-database handoff using synthetic databases and roots. | Persist known rows before and after preview; verify all accepted rows at the selected destination. Test migration failure, config-write failure, safe restart, and a second path change. |
| `src/features/settings/settingsStore.test.ts` | Preserve the typed pending-state contract. Add a test for the post-restart status. | A confirmed target clears the restart banner. A rejected change preserves the prior active path and reports failure. |
| `.trellis/spec/cross-layer/` and `src-tauri/code_map.md` | After approval, document the selected-root meaning, stable configuration anchor, restart sequence, and native evidence boundary. | One source of truth for path semantics; links and code references resolve. Applies to all five harnesses. |

Acceptance: focused data-path/startup tests, `just fmt-check`, `just clippy`, `just test-rust`, and final `just ci`. An isolated native two-launch Windows test must verify the chosen database and restart banner. Real-user path changes remain separately authorized operations.

## Architecture and inspected boundaries

| Files found | Responsibility and observed pattern |
| --- | --- |
| `AGENTS.md`, `src/AGENTS.md`, `src-tauri/AGENTS.md` | Repository and layer contracts; code maps were read before source searches. |
| `code_map.md`, `src/code_map.md`, `src-tauri/code_map.md` | Navigation, service ownership, IPC names, and generated-path exclusions. |
| `src/runtime/index.ts` | The only frontend Tauri bridge; capability gating and structured command errors. |
| `src-tauri/src/lib.rs` | App-state construction, plugin/window setup, startup, and command registration. |
| `src-tauri/src/commands/portable.rs`, `services/portable.rs` | Portable command adapters and database/media import ownership. |
| `src-tauri/src/commands/data_path.rs`, `services/data_path.rs` | Confirmation tokens, configured data path, staged directory promotion, and runtime-path resolution. |
| `src-tauri/src/commands/sync.rs:117-140`, `services/sync.rs:843-898` | Backup restore unloads the pool; backup snapshots SQLite rather than byte-copying live WAL artifacts. No live restore was run. |
| `src-tauri/src/services/network_safety.rs:148-223` | HTTP(S) validation, address filtering, DNS pinning, and disabled automatic redirects. |
| `src-tauri/src/services/ai.rs:227-269`, `services/evaluation.rs:732-844` | Redirect handling and monotonic Authorization suppression. Existing local-HTTP tests cover same-origin and cross-origin cases. |
| `src-tauri/src/services/sync.rs:168-191`, `419-430` | WebDAV and S3 client construction uses shared network-safety preparation. No provider was contacted. |
| `src-tauri/src/services/security.rs:194-223`, `300-329`, `530-558` | Password rotation and private-run write coordination use an encryption mutex and transactions. Full race coverage was not reviewed. |
| `src-tauri/src/services/evaluation.rs:994-1119` | Private evaluation-run insert/result commit and lock-at-completion handling; provider await remains outside the encryption guard. |
| `.trellis/spec/cross-layer/window-close-tray.md`, `src-tauri/src/lib.rs:114-149` | Shared close path and explicit native tray/OS-window test boundary. No native window checks were run. |
| `src-tauri/tauri.conf.json` | Updater endpoint and public key are placeholders; updater artifacts are disabled. Signed production updates were not tested. |

The inspection is risk-directed. Unreported areas are not certified defect-free. Whole-suite results, dates, dependency advisories, harness instruction conflicts, and hosted workflow evidence belong to the coordinator and other research reports.

## Tool and model assignment

Harness choice and model cost are separate decisions. Repository instructions at `docs/harness-workflows.md:143-155` require an actually selectable cheaper model; the report does not infer a price from a harness name. The model-routing notes below are repository guidance, not fresh-session execution evidence.

| Work | Planning and independent review | Bounded lower-cost execution | Boundary |
| --- | --- | --- | --- |
| Import transaction/filesystem design | Strong model in Codex or Claude Code with explicit read-only review authority. Review failure order, cleanup, and transaction ownership before edits. | Add named regression fixtures and perform approved local changes after the design fixes the sequence. Review resulting diff with a strong model. | No model can replace disk-failure and rollback evidence. |
| Data-path restart and database handoff | Strong model in Codex or Claude Code. Grok plan/explore can review the text and source when shell work is assigned elsewhere. | Implement approved DTO/status tests or small extracted resolver cases with fixed acceptance criteria. Keep runtime-root and database-handoff decisions with the strong reviewer. | Repository guidance says Grok native plan/explore lack a shell. A shell-capable role must execute tests. |
| Documentation and test-case expansion | Strong model approves semantics and exact expected results. | Claude/Codex per-agent model settings, Grok/Kimi session model selection, or OMP's documented override/frontmatter route can carry bounded work after availability/cost is checked. | Kimi routing must follow current evidence in `harness-audit.md`; historical skills-only guidance must not limit the verified native custom-agent route. OMP uses native `task`; do not assume a CLI agent or per-call model argument. |
| Native acceptance | A human or an explicitly available native-control tool with isolated app data. | Script setup and evidence summaries can be bounded tasks. | No live WebView, OS window/tray, signed updater, or fresh five-harness PASS follows from service probes. |

`trellis-check` is documented as a self-fixing role (`docs/harness-workflows.md:196-201`). This audit used the research role and read-only product authority. Later independent approval reviews must keep an explicit read-only scope.

## Evidence and reproducibility

- `evidence/product-probe.rs`: source of the two synthetic probes; assertions pin the currently observed defects. These are audit assertions, not passing acceptance tests for the desired behavior.
- `evidence/product-probe-metadata.txt`: date, rustc version, source/library SHA256 values and timestamps, and exact compile/run arguments.
- `evidence/product-probe-build.log`: first direct-rustc link attempt failed because native search paths were omitted (`windows.0.53.0.lib`). This is a probe setup failure, not a repository test failure.
- `evidence/product-probe-build-retry.log`: the retry used existing Cargo build-output link-search paths and exited 0. No Cargo build or test suite ran in this researcher.
- `evidence/product-probe-run.log`: the fresh-library probe exited 0 after reproducing both defects.
- `evidence/product-fixtures-6a2b31af7a6444c5b45ac98293002e43/`: synthetic public bundle, media files, and fake data-path configuration. No private data is present.
- Generated `product-probe.exe` and `product-probe.pdb` were removed after the successful run. Source, hashes, compile/run records, and synthetic fixtures remain.

## Related specs and approved writeback

Read `.trellis/workflow.md`, `.trellis/spec/cross-layer/index.md`, `prompt-library-foundations.md`, `prompt-evaluation-loop.md`, `window-close-tray.md`, and frontend/guides indexes. `trellis-start` was read as required. No skill, project instruction, or shared memory was updated.

After user approval and successful implementation, record PRODUCT-01 failure-order requirements in `prompt-library-foundations.md`. Record PRODUCT-02 selected-root and restart contracts in a cross-layer data-path specification, linked from the cross-layer index and code map. Label application contracts as applicable to Claude Code, Codex, Grok Build, Kimi Code, and OMP. Keep account/model/permission details in the harness workflow guide. Writeback must describe tested behavior and list unrun native gates.

## External references

No external documentation or network research was used for these two repository defects. The source contracts and direct synthetic service results are the evidence. Current harness versions and vendor capability claims are outside this subreport.

## Caveats / Not Found

- No live Tauri startup, window/tray, provider, cloud sync, updater-signing, installer, or five-session harness test ran in this researcher.
- Full test results are owned by the coordinator. The synthetic probe is additional evidence and does not replace `just ci`.
- Process termination during import, live concurrent path migration, disk exhaustion, and Windows file-lock failure modes remain untested. The proposed acceptance matrix covers these boundaries where required by the approved design.
- The selected-path meaning and stable config location require a reviewed design. The current documentation and sibling RuntimePaths layout do not settle that decision.
- No code implementation is authorized by this report. Parent and child tasks must remain in planning until the user approves the plan.
