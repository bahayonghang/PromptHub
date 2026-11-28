# T02 execution result

Date: 2026-09-30 (America/Chicago). Status: implementation and required local
frontend checks passed; parent review and spec writeback remain with the main
session. User approval is recorded in `../../09-30-evergreen-five-harness-audit/approval.md`.

## Changed files

- `src/features/dashboard/dates.ts`: return exact, ten-character `YYYY-MM-DD`
  labels before parsing. Keep ISO instant conversion and malformed-input
  fallback unchanged. The length guard excludes the trailing newline accepted
  by JavaScript's regular-expression `$` anchor.
- `src/features/dashboard/dates.test.ts`: 26 cases covering three calendar
  labels, four local month/year boundary values, fourteen fixed expected-value
  instant cases, and five malformed inputs. The instant matrix covers UTC,
  America/Chicago, and Asia/Shanghai; positive and negative ISO offsets; local
  midnight; the Chicago DST gap and repeated hour; and midnight after each DST
  transition.
- This child's `execution/` records: command logs, exit codes, environment, and
  source/dependency hashes. No dependency or package file was edited.

## Final checks

| Check | Result | Receipt |
| --- | --- | --- |
| Focused dates tests, process `TZ=UTC` | PASS, 26/26, exit 0 | `final-dates-UTC.log` and `.result.json` |
| Focused dates tests, process `TZ=America/Chicago` | PASS, 26/26, exit 0 | `final-dates-America-Chicago.log` and `.result.json` |
| Focused dates tests, process `TZ=Asia/Shanghai` | PASS, 26/26, exit 0 | `final-dates-Asia-Shanghai.log` and `.result.json` |
| `just build` | PASS, exit 0 | `final-just-build.log` and `.result.json` |
| `just test` | PASS, 510/510 in 64 files, exit 0 | `final-just-test.log` and `.result.json` |
| Scoped `git diff --check` | PASS, exit 0 | `final-diff-check.result.json` |

The focused command is `npx vitest run src/features/dashboard/dates.test.ts`.
Each matrix command ran in a separate shell process. The shell set and restored
its own `TZ` environment value. The system timezone was unchanged.

Before the production fix, the new tests produced three calendar-label failures
and 22 passes under America/Chicago. See `red-America-Chicago.log` and
`red-America-Chicago.result.json`. The initial fix passed 25 focused tests in
each zone and 509 full-suite tests. Those receipts remain under the unprefixed
`dates-*` and `just-*` names. The `final-*` receipts follow the additional exact
length guard and newline regression; no earlier receipt was overwritten.

## Evidence limits

Checks used Node 26.7.0, npm 12.1.0, Vitest 4.1.7, and Vite 6.4.3. See
`final-environment.json` for the revision and file hashes. These checks do not
establish the declared Node 22 compatibility. The full test run emitted four
Node experimental localStorage warnings and had no failed or skipped tests.
The fourteen fixed timezone cases are skipped outside the three named zones;
calendar-label, local-component boundary, and malformed-input cases still run.
All three required process runs executed all 26 cases.

The production `RecentEdits` caller supplies ISO instants. The demonstrated
defect concerns the helper's calendar-label contract. No production timestamp
defect, native WebView behavior, hosted CI run, or new harness session was
established by these checks. No commit, archive, or lifecycle change was made by
this agent.

## Proposed spec text for parent writeback

Add to `.trellis/spec/cross-layer/dashboard-stats.md`, section 3:

> `localDayLabel` preserves an exact, ten-character `YYYY-MM-DD` calendar label.
> The label already identifies a calendar day and has no timezone conversion.
> ISO timestamp instants use host-local date conversion. Unparseable input
> retains the existing fallback: return its first ten characters when those
> characters match the date-label shape; otherwise return the original input.
> Shape recognition does not add calendar-validity checks. These rules apply
> to Claude Code, Codex, Grok Build, Kimi Code, and OMP.

Add to section 6:

> Run `src/features/dashboard/dates.test.ts` in separate processes with
> `TZ=UTC`, `TZ=America/Chicago`, and `TZ=Asia/Shanghai`. Cover unchanged
> calendar labels, fixed expected dates around midnight and ISO offsets,
> Chicago DST transitions and subsequent midnight, and malformed-input
> fallback. Set timezone only in the child process. Run `just build` and
> `just test` after the focused matrix.
