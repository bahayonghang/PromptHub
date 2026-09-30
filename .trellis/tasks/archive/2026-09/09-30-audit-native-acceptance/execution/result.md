# T08-A supported-toolchain acceptance

Date: 2026-09-30. Status: approved T08-A is complete. T08 remains in progress
because T08-B/C fresh harness and native application scenarios are unapproved.

## Authorization and isolated setup

The user approved the concrete research/environment-execution-plan.md with
"批准 T08-A 隔离工具链与完整验收". The parent approval.md records this addition.
Node 22.23.3 and npm 10.9.9 run from the task-local runtime directory. The Node
archive passed the official SHA256 check. Rust 1.88.0, rustfmt and Clippy use
the task-local RUSTUP_HOME and separate CARGO_TARGET_DIR. Runtime files are
ignored. No global PATH or default toolchain changed.

The Windows npm.cmd launcher initially selected global npm through its prefix.
The process-local npm_config_prefix selects the isolated Node directory.
research/supported-versions-isolated.json records the corrected versions;
research/node-install.json and research/rust-install.json record installation.

## Exact acceptance results

Evidence prefix: ../../09-30-evergreen-five-harness-audit/execution/.

| Command / check | Result | Receipt |
| --- | --- | --- |
| npm ci, supported environment | PASS; 0 vulnerabilities | supported-npm-ci.json and .log |
| Rust 1.88 Clippy preflight | PASS | supported-clippy-preflight.json and .log |
| Complete just ci | Exit 0; 09:11:09-09:15:04 UTC | supported-just-ci.json and .log |
| Python regressions | 35 passed | supported-test-summary.json |
| Instruction contract checker | PASS | supported-just-ci.log |
| Calendar matrix | 26 passed in each of 3 zones | supported-test-summary.json |
| Frontend build / TypeScript | PASS | supported-just-ci.log |
| Frontend suite | 510 passed in 64 files | supported-test-summary.json |
| Rust formatting and Clippy | PASS | supported-just-ci.log |
| Rust suite | 555 passed; 0 failed; 1 ignored | supported-test-summary.json |

The existing ignored test, services::evaluation::tests::live_openai_compatible_smoke,
requires explicit PROMPTHUB_LIVE_OPENAI_* variables. It remains unverified under
the no-provider/no-credentials authorization boundary. All deterministic recipes
in just ci ran. The live-provider test was not reclassified as passed.

## Clause status

- T08-AC1: PASS, supported Windows local toolchain and complete repository gate.
- T08-AC2: OPEN. The explicit desktop Codex help/version receipt exists; compatible
  Trellis reconstruction remains unverified. No PATH launcher repair was made.
- T08-AC3: OPEN. Five fresh authenticated sessions, role model resolution, hooks,
  permissions and resume require the separate T08-B plan and approval.
- T08-AC4: OPEN. Native isolated import and repeated directory restarts require
  T08-C approval and, for data-path scenarios, completion of T05.
- T08-AC5: PASS for the executed increment. No production paths, real credentials,
  native app launch, provider, signing, hosted dispatch or publication was used.

The result proves local deterministic acceptance. Hosted CI, native WebView,
notifications, tray/window interaction and signed installer/updater acceptance
remain unverified. Keep the parent active. No commit or archive was performed.

## Coordinator delivery addendum (2026-09-30)

The final combined supported gate passed: Python 35, timezone 26 in each of
three zones, frontend 512 in 64 files, Rust 586 passed and one existing ignored
provider test. Build, formatting, and all-target Clippy passed. The final reviewer
added the pool-reopen failure regression. See the parent execution/
implementation-report.md and delivery-final-just-ci.json/.log. Earlier tables
remain historical increment evidence. The user authorized local commits and
administrative archival; native/hosted acceptance remains unverified.
