# Independent strong review of approved repairs

Reviewed on 2026-09-30 by the dispatched trellis-check role. Scope: T01, T02,
T03, T04 and T06 delivered changes, plus read-only T07 gate review. The user
approved implementation and T08-A isolated toolchains. T05 scope expansion
remains unapproved. No recursive agents or model sessions were used.

## Conclusion

The inspected product changes match their approved contracts. No new product
source defect was found in the reviewed changes. T01 and T02 implementation,
T04 returned-error rollback and T06 durable writeback are acceptable at their
documented unit/static boundaries. T03 audit remediation is acceptable;
T03-AC3 and final parent acceptance await the supported full gate.

Three local documentation issues were corrected. The reviewer changed only
`docs/harness-workflows.md`, `src/AGENTS.md`, `src-tauri/AGENTS.md`, and parent
execution evidence. Product source, lockfiles, T07-owned scripts/workflows,
public interfaces, schema, permission defaults and original Trellis changes
were not altered by this reviewer.

## Findings (fixed)

### R1 / P2: OMP approval controls were missing from the refreshed guide

- File: `docs/harness-workflows.md`, model and permission sections.
- Issue: The guide omitted OMP plan auto-approval. T06-AC1 requires a permission
  boundary for every harness.
- Evidence: The dated `research/evidence/harness-omp-help.txt` identifies
  `--plan-yolo` and `--plan-yolo-into` at lines 24-25, selectors at lines 18-20,
  and `--auto-approve` / `--approval-mode` at lines 66-67.
- Fix: Describe these controls, prohibit plan-yolo when manual approval is
  required, and retain UNVERIFIED native execution. No native mode was invoked.

### R2 / P2: A historical Grok capability appeared as a current fact

- File: `docs/harness-workflows.md`, model selection and work assignment.
- Issue: The categorical claim that native plan/explore lacks shell access came
  from the September 7 guide. The retained current help/inspect/source receipts
  do not enumerate those built-in role tools.
- Fix: Mark current native shell access unverified, date the older statement,
  and require a role with verified shell access for command checks. No claim
  is made that current plan/explore does have shell access.

### R3 / P3: Instruction paths relied on implicit directory context

- Files: `src/AGENTS.md`, `src-tauri/AGENTS.md`, and the harness guide.
- Issue: Backend shorthand omitted the internal `src/` directory. Frontend
  examples and evidence directories required context to resolve.
- Fix: Use explicit `src-tauri/src/...` paths, frontend feature templates, and
  `<task>/execution/`. The coordinator and gate owner requested these
  clarifications. Application behavior and verification rules are unchanged.

## Acceptance trace

| Clause | Result | Evidence and limit |
| --- | --- | --- |
| T01-AC1 | PASS | Exact false-path arrays omit approval tokens; reviewer adapter suite passes 8 methods. |
| T01-AC2 | PASS | Grok resume retains both exact IDs, adds no approval flag, and preserves the method signature. |
| T01-AC3 | PASS, unit boundary | True/default maps to Grok `--always-approve` and Kimi `--yolo`; unrelated arrays pass. No Kimi `--auto` or native mode trial. |
| T02-AC1 | PASS, child evidence | Three calendar labels remain unchanged; final child receipts show 26/26 in UTC, Chicago and Shanghai. |
| T02-AC2 | PASS, source and tests | Four local-component cases and fourteen fixed expected-value cases cover midnight, offsets, both Chicago DST transitions and following midnight. Expected values do not repeat production local getters. |
| T02-AC3 | PASS on supplemental toolchain | Five malformed cases preserve fallback, including newline behavior. Child build and 510 frontend tests pass on Node 26. Supported Node 22 aggregate remains the parent gate. |
| T03-AC1 | PASS for vulnerability findings | Exact approved npm/Cargo graph changes match package-manager output. No advisory exception or MSRV change. |
| T03-AC2 | PASS with warning dispositions | npm: 0 vulnerabilities. Cargo: 0 vulnerabilities, 7 unmaintained and 1 unsound warning. All 8 have dated owners, paths and dispositions. No suppression. |
| T03-AC3 | OPEN pending parent gate | Rust 1.88 Clippy passes on matching source/dependency hashes. Full supported `just ci` and affected behavior acceptance remain with the coordinator. |
| T04-AC1 | PASS, service boundary | First/later ancestor collisions run under skip, duplicate and replace. Full snapshots cover prompts, revisions, references, folders, definitions and original media. |
| T04-AC2 | PASS, service boundary | A real deferred SQLite constraint fails at commit after installation. Database state and new media roll back. Partial staging and copy failures are also covered. |
| T04-AC3 | PASS, service boundary | Injected unlink failures preserve initial errors, roll back the database, preserve original media and log the exact residual path. |
| T04-AC4 | PASS in child receipt | All 17 prior portable tests plus 5 new methods pass, 22/22. Full Rust suite and native import smoke remain separate. |
| T06-AC1 | PASS in documentation | Five entrypoints, routes, selectors, permission/review boundaries, fallback and evidence statuses are explicit. R1/R2 close the found gaps. |
| T06-AC2 | PASS | Root and both nested CLAUDE files import sibling AGENTS. Root retains its loading note; nested files are import-only. T07 rejects extra nested rules. |
| T06-AC3 | PASS | Reviewer reran 11 phase methods. Five canonical IDs retain alias-resolved manifest/dispatch/task content; Codex modes and marker balance are covered. |
| T06-AC4 | PASS | Current Kimi roles, permission distinctions, generator/version drift and historical receipts are explicit. Native discovery remains unverified. |
| T06-AC5 | PASS | Harness, calendar and portable specs name all five harnesses and deterministic checks. Application contracts remain separate from native controls. |
| T06-AC6 | PASS | Research fallback remains isolated; implement/check load their proper context. OMP model-field differences and historical Kimi claims are qualified. |
| T07-AC1 | PASS, fixture boundary | Broken/new imports and novel missing rule paths fail. Reviewer's conflicting nested-rule fixture is rejected. |
| T07-AC2 | PASS in definitions | PR CI selects Node 22, Rust 1.88 and Python, then runs Python, structure, three zones and all existing product gates. Hosted execution remains unverified. |
| T07-AC3 | PASS in definitions | npm/Cargo jobs are independent. Each audit saves status and exits with that status; receipt uploads use `always()`. |
| T07-AC4 | PASS, static boundary | Reviewer actionlint passes. Audit definitions record command, revision, versions, exit and boundary. T07 preserves initial failures and final receipts. |
| T07-AC5 | PASS | Docs and receipts separate static, supported-toolchain, native, hosted and signing evidence. |

## Source and ownership checks

- `portable.rs:900-1079`: public API is unchanged. Media stages before the
  transaction and installs before commit. On error, the transaction leaves
  scope before the outer media tracker is dropped. Only successful commit
  retains installed media.
- `portable.rs:1147-1279`: `create_new` avoids overwriting existing leaf files.
  The tracker records a created file before a fallible write/copy. Existing
  files are compared and never added to cleanup. Cleanup walks only owned
  entries, removes directories nonrecursively and logs failures without
  replacing the import error.
- `portable.rs:1525-1666`: failure tests assert complete database/media
  snapshots, a real commit failure, partial writes and exact cleanup warnings.
  The injected foreign-key schema exists only in test databases.
- `dates.ts:18-25`: exact ten-character labels return before Date parsing.
  Real instants and malformed values retain their former paths. Calendar
  validity checks were deliberately not added.
- T03 contains exactly the 16 approved npm entry updates and recorded Cargo
  delta. `package.json` and root lock metadata are unchanged. Disabling
  rusty-s3 response parsers preserves the signing methods used by sync.rs.
  Supported Rust 1.88 Clippy compiles those calls.
- Runtime Bridge, wire/error codes, SSRF checks, private-data handling, schema
  and data-path startup source have no changes in the reviewed repairs.
- All 20 unrelated original tracked diff blocks match `baseline.patch`. The
  adapter AST matches its pre-T01 file outside approved branches and method
  documentation; signatures match. Original DSH support is preserved. See
  `strong-review-checks.json`.
- T07's timezone runner uses the same Node executable for each child, verifies
  the requested zone, runs all three zones after a failure and returns nonzero
  on selection/process/test failure. Global timezone is unchanged.
- The structural checker uses Git-visible source and concrete documented
  paths. Ignored adapters and historical task/runtime evidence are excluded.
  A temporary conflicting nested CLAUDE fixture is rejected. The root loading
  note remains allowed and was manually reviewed.

## Findings (not fixed)

1. **T05 product defect remains open.** Startup still ignores the selected data
   directory. Expanded writer-quiescence/handoff scope needs the pending
   decision. No resolver-only patch or data migration was applied.
2. **Eight dependency warnings remain open.** Dated child dispositions explain
   upstream ownership and target limits. Zero vulnerability findings do not
   remove those warnings or establish other-platform safety. Upstream/API
   migrations exceed the approved package list.
3. **Generated Kimi meta reference remains stale.** Tracked guidance records the
   contradiction and current local route. External generator/global skill
   repair remains outside this review and requires an approved target.
4. **PATH Codex and Trellis reconstruction remain environment follow-ups.**
   The working desktop binary is distinct from the broken npm PATH launcher.
   No global repair, trust adjustment or generator upgrade was performed.
5. **Supported full acceptance is pending at handoff.** The coordinator owns
   Node 22 npm ci / complete just ci and settlement. The supported Clippy
   receipt matches the reviewed product/dependency bytes.
6. **Native/hosted evidence remains unverified.** No native WebView import,
   data-path restart, five fresh sessions, native permissions/resume, provider,
   installer, signed updater or hosted workflow run was executed. These are
   evidence limits, not additional reproduced failures.

No further product source fix is recommended before the approved supported
full gate. Keep parent acceptance open while T05 and required native controls
remain open. Commit and archive remain unapproved.

## Verification

- Lint: PASS. Rust 1.88 Clippy receipt is hash-aligned. Reviewer actionlint and
  scoped `git diff --check` pass. T04's rustfmt receipt passes.
- TypeCheck: child frontend build PASS on Node 26; supported Node 22 full build
  remains pending the coordinator's aggregate gate.
- Tests: reviewer adapter 8/8 and phase 11/11 pass. Child portable 22/22 and
  calendar 26/26 in three zones pass. T07's final receipt reports 35/35 Python methods and
  supported Node 22 timezone checks. No final full product result is claimed.
- Structure: reviewer `just check-harness` PASS after documentation corrections.
- Audit evidence: 0 npm vulnerabilities; 0 Cargo vulnerabilities with 8 visible
  warnings. Dated post-remediation receipts match unchanged lockfile hashes.

Receipts are `strong-review-checks.json`, `strong-review-final-checks.json`,
`strong-review-test_cli_adapter.txt`, `strong-review-test_workflow_phase.txt`,
`strong-review-structure.txt`, `strong-review-actionlint.txt`,
`strong-review-whitespace.txt`, and `strong-review-duplicate-rule.json`.
The supported compilation receipt is `supported-clippy-preflight.json`.

## Coordinator settlement after review

At 09:15:04 UTC on 2026-09-30, the unchanged product and gate sources passed
the complete supported Node 22.23.3 / Rust 1.88.0 `just ci` gate, exit 0.
`supported-just-ci.json` and `supported-just-ci.log` retain the environment,
hashes and full output. Results: 35 Python tests, 26 calendar tests in each
of three zones, successful frontend build, 510 frontend tests, Rust fmt/Clippy,
and 555 Rust tests. The existing credential-dependent provider smoke test remains
ignored and unverified. This settlement closes the pending local TypeCheck and
full-gate conditions in the review; it does not close T05 or native/hosted limits.
