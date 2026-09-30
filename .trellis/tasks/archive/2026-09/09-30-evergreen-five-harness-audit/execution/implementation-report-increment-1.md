# Approved implementation report

Date: 2026-09-30. Repository: PromptHub, branch dev. Audit HEAD:
bf3946cfa4de5fd6b0d7130be724f6dda3e49fb6. No commit or archive is authorized.

Status: approved T01-T04 and T06-T07 changes pass independent review and the full
supported local gate. T08-A is complete. T05 and T08-B/C remain open; the parent
is not fully accepted and remains active.

## Delivered scope

| Task | Implemented change | Evidence |
| --- | --- | --- |
| T01 | Grok/Kimi false-path permission handling, approved true/default flags, exact Grok resume ID | ../../09-30-audit-harness-contracts/execution/result.md |
| T02 | Exact calendar labels before timestamp parsing; midnight, offset, DST and malformed-input regressions | ../../09-30-audit-calendar-dates/execution/result.md |
| T03 | 16 npm entries and 10 Cargo upgrades; remove unused S3 XML feature | ../../09-30-audit-dependency-security/execution/result.md |
| T04 | Stage and track new media, install before SQLite commit, rollback owned artifacts and preserve original errors | ../../09-30-audit-portable-atomicity/execution/result.md |
| T06 | Current five-harness context/model/permission/evidence guide, alias regressions, shared executable spec | ../../09-30-audit-harness-guidance/execution/result.md |
| T07 | Python, instruction and timezone gates; independent scheduled security jobs; actionlint job | ../../09-30-audit-evergreen-gates/execution/result.md |
| T08-A | Approved isolated Node 22.23.3 / npm 10.9.9 / Rust 1.88.0 setup, npm ci and full just ci | ../../09-30-audit-native-acceptance/execution/result.md |

## Supported local acceptance

The complete `just ci` command exited 0 on 2026-09-30, from 09:11:09 to
09:15:04 UTC (approximately 235 seconds). `supported-just-ci.json` records the
revision, source/dependency hashes, exact environment and exit code;
`supported-just-ci.log` retains the full output. `supported-test-summary.json`
records the counts parsed from that log.

| Required check | Result |
| --- | --- |
| Python harness regressions | 35 passed |
| Instruction imports and documented paths | PASS |
| Calendar timezone matrix | 26 passed in each of UTC, America/Chicago and Asia/Shanghai |
| Frontend build / TypeScript | PASS |
| Frontend suite | 510 passed in 64 files |
| Rust formatting | PASS |
| Rust Clippy, all targets, locked graph, warnings denied | PASS |
| Rust unit and integration suites | 555 passed; 0 failed; 1 existing live-provider test ignored |

The ignored test is `services::evaluation::tests::live_openai_compatible_smoke`.
The test requires explicit `PROMPTHUB_LIVE_OPENAI_*` environment variables.
No provider call or real credentials were authorized, so the test remains
unverified. No test, assertion, threshold or seed was weakened for acceptance.

## Complementary checks and retained failures

- npm audit: 0 vulnerabilities, exit 0. Cargo audit: 0 vulnerabilities, exit 0.
- Cargo still reports seven unmaintained warnings and one glib unsound warning.
  T03 records each owner/platform/disposition. No ignore or exception was added.
- Calendar focused checks: 26/26 in each of UTC, America/Chicago, Asia/Shanghai.
- Supplemental frontend suite: 510 passed in 64 files on Node 26.7.0.
- Portable service tests: 22 passed; five new methods cover collisions, partial
  writes, commit failure and cleanup failure. Historical red failure retained.
- New Python gate: 35 passed. Structural checker and actionlint pass.
- Supported Node 22 npm ci and Rust 1.88 clippy preflight pass.
- All nine task contexts validate. Twenty pre-existing diff blocks are unchanged;
  the twenty-first is cli_adapter.py with its approved scoped AST delta verified.

Independent review is recorded in `strong-review.md`. The reviewer found no
new product defect in the delivered changes and corrected three documentation
issues. The supported gate closes the review's pending local TypeCheck and
aggregate test evidence. Native and hosted evidence remain separate.

Original workflow-marker, portable-import and initial instruction-check failures
remain in child execution receipts. Their passing retests do not erase the
initial failure evidence. No new supported full-gate failure occurred.

## Durable project writeback

Applicable to all five harnesses: AGENTS.md, docs/harness-workflows.md,
README.md/README.en.md and the cross-layer harness, calendar and portable-import
contracts. Native-specific flags and role context are labeled by harness.
Generated ignored adapters, global skills and Basic Memory were not modified.
The guide preserves historical beta.3 evidence separately and marks current
native sessions and model/permission resolution as unverified where appropriate.

## Open approval and acceptance boundaries

T05 remains planning. The inventory covers 128 registered handlers and identifies
12 additional command files needed for complete operation admission/drain. The
concrete scope-amendment.md awaits the user's choice. No T05 product code was
changed. In particular, configured-path adoption has not been enabled by a
startup-only patch. The source bug remains open under that approval gate.

T08-A does not authorize T08-B/C. Five fresh authenticated harness sessions,
Trellis reconstruction, native isolated data migration/import, notification,
tray/window interaction and signed updater acceptance remain unverified.
No global PATH/default, real credentials/data, provider call, hosted dispatch,
commit, archive, push or release is included in this execution.

Do not mark the parent fully accepted while T05 and required native controls
remain open. The task tree remains active for those decisions and evidence.

## Final artifact checks

After documentation settlement, the instruction checker passes and whitespace
checks pass for 25 authored source paths and 48 new task Markdown files. The
supported-gate input hashes still match. final-source-checks.json records these
checks; raw historical receipts and runtime files are excluded from text edits.
All nine task contexts validate. Trellis set-meta records local verification
and open boundaries without completing or archiving the parent. The active task
remains this parent; final-task-state.json records the script results.
