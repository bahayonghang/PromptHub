# Current gate results and failure analysis

Audit date: 2026-09-30 (America/Chicago). Product revision: `bf3946cfa4de5fd6b0d7130be724f6dda3e49fb6`. Pre-existing Trellis changes remain present. Receipts are relative to `research/evidence/`. No product repair was performed.

## Current results

| Command | Result | Boundary and receipt |
| --- | --- | --- |
| `just ci` | FAIL, exit 1 | `just-ci.log`, `just-ci.result.json`; frontend build passed, then 486 tests passed and 1 failed in 64 files. The recipe stopped before Rust. |
| `just fmt-check` | PASS | `fmt-check.log`, `fmt-check.result.json`; formatting only. |
| `just clippy` | PASS | `clippy.log`, `clippy.result.json`; all targets, warnings denied. Build-cache warning is not a Clippy failure. |
| `just test-rust` | PASS | `test-rust.log`, `test-rust.result.json`; 550 passed, 0 failed, 1 ignored across unit/property/integration suites. The live provider test was not enabled. |
| `actionlint -color` | PASS | `actionlint.log`, `actionlint.result.json`; workflow syntax/static analysis, not a hosted run. |
| `npm audit --json` | FAIL, exit 1 | `npm-audit.json` and `npm-audit-summary.json`; 7 affected packages: 3 high, 3 moderate, 1 low. All seven are development dependencies in package-lock.json. |
| `cargo audit --file src-tauri/Cargo.lock --json` | FAIL, exit 1 | `cargo-audit.json` and `cargo-audit-summary.json`; 6 vulnerable package/advisory pairs across 4 advisory IDs and 3 package names. Also 7 unmaintained, 4 unsound, and 1 yanked-package warnings. |
| `npm ls --all --json` | PASS, exit 0 | `npm-tree.json`; installed graph inspection only. |

The local run used Node 26.7.0, npm 12.1.0, Rust/Cargo 1.98.0, and Python 3.14.7. `package.json` supports Node 22; `.github/workflows/ci.yml:22-32` selects Node 22 and Rust 1.88. Those exact supported toolchains were not available on PATH or in the installed Rust toolchain list. These results do not establish Node 22 / Rust 1.88 compatibility. The bundled Node executable reports 24.19.0, so it is not a substitute.

## F1: Calendar-only input is converted as an instant (P1)

Owner: `src/features/dashboard/dates.ts:16-25`; failed assertion: `dates.test.ts:22-24`. `localDayLabel` parses before checking the calendar-label form. `2026-09-09` is parseable and bypasses the invalid-date fallback. On the current host the parsed instant is `Tue Sep 08 2026 19:00:00 GMT-0500`; local getters return `2026-09-08`.

Existing focused test command: `npx vitest run src/features/dashboard/dates.test.ts`. Process-local timezone controls produced:

| TZ | Result | Receipt |
| --- | --- | --- |
| UTC | 3 passed | `dates-UTC.log`, `dates-UTC.result.json` |
| America/Chicago | 2 passed, 1 failed | `dates-America-Chicago.log`, `dates-America-Chicago.result.json` |
| Asia/Shanghai | 3 passed | `dates-Asia-Shanghai.log`, `dates-Asia-Shanghai.result.json` |

Proposed repair: recognize exact calendar-label inputs before instant parsing; preserve local conversion for ISO instants and the existing malformed-input fallback. Add explicit calendar-label, local-midnight, offset, and DST cases. Do not force UTC to conceal the defect or replace all timestamp handling with slicing. Production `RecentEdits.tsx:38` currently calls the function with an ISO timestamp; the reproduced defect concerns the helper's calendar-only tolerance contract. No incorrect production timestamp label was demonstrated.

Required checks: focused tests under the three listed zones, `just build`, and `just test`. Update `.trellis/spec/cross-layer/dashboard-stats.md` to state the calendar-label/instant distinction. Applies to all five harnesses; bounded implementation can use a cheaper model after strong review fixes the contract.

## F2: Dependency advisories are outside the current main gate (P1)

The Rust advisory database receipt identifies commit `9b3a3b73a7f42606494c943e95f8196e9994df46`, updated 2026-09-30. The current lockfile contains:

| Package | Version | Advisory | Patched range from audit | Current dependency evidence |
| --- | --- | --- | --- | --- |
| rustls | 0.23.40 | RUSTSEC-2026-0285 | >=0.23.45 | Active Windows graph through reqwest 0.12/0.13, WebDAV, and updater. |
| quick-xml | 0.37.5 | RUSTSEC-2026-0194, RUSTSEC-2026-0195 | >=0.41.0 | Active Windows graph through tauri-winrt-notification. |
| quick-xml | 0.39.4 | RUSTSEC-2026-0194, RUSTSEC-2026-0195 | >=0.41.0 | Active graph through plist/tauri-utils, including build paths. |
| quinn-proto | 0.11.14 | RUSTSEC-2026-0185 | >=0.11.15 | Locked; the current Windows inverse tree has no active parent. Runtime exposure is not established. |

Receipts: `dependency-windows-*.log`. Attempts to resolve every target with `cargo tree --locked --offline --target all -i <package>` failed because `fontconfig-parser 0.5.8` is not cached. Those failures are environment/cache limits, not product test failures. Windows-only inverse-tree retries succeeded.

The npm findings cover `@vitest/mocker`, `baseline-browser-mapping`, `browserslist`, `nanoid`, `postcss`, `postcss-selector-parser`, and `vitest`. Treat the findings as tooling/build exposure until a reachable product path is demonstrated. Do not call seven package reports seven independently exploitable application vulnerabilities. Rust informational warnings need separate triage; `cargo audit` returning zero would not by itself close them.

Proposed repair: review advisory reachability and select the smallest compatible direct/transitive upgrades. Keep Node 22 and Rust 1.88 unless a separate compatibility decision is approved. Update Cargo.lock and package-lock.json through package managers; edit manifests only when required. Do not use `npm audit fix --force`, suppress reports to obtain a green result, or change security settings.

Required checks: repeat both audits; document each remaining item with target, path, rationale, owner, and review date; run `just ci` under the declared supported toolchains; exercise network_safety, AI/evaluation, sync, notifications, and updater seams affected by dependency changes. No live provider calls or updater signing are implied.

## F3: The evergreen verification surface is incomplete (P2)

`justfile:136` runs build, frontend tests, formatting, Clippy, and Rust tests. It omits Python harness tests, instruction consistency, dependency audits, and actionlint. `.github/workflows/ci.yml:4-6` triggers only for pull requests to main/dev. No hosted or scheduled execution was performed during this review.

Proposed repair: add deterministic harness/instruction checks to the PR gate, plus a separate dependency-review workflow with manual and weekly triggers after approval. Keep provider smoke, native UI, fresh-session trust/hook, installer, and signing evidence separate. No service credentials are needed for public dependency audit data. A failing audit must remain visible. Any exception needs a scoped record and explicit approval.

## Current exclusions

No native WebView interaction, real user data-path transition, live five-harness model session, installer run, signed updater validation, live provider request, or hosted GitHub job was executed. The test summary must retain these exclusions after remediation.
