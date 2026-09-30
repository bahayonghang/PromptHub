# T07 execution result

Date: 2026-09-30. Status: implementation complete; focused checks pass.
Parent supported-toolchain integration and independent review remain separate.
No commit, archive, hosted dispatch, native application, or model session ran.

## Files changed

- justfile: add test-harness, check-harness, test-timezones, check-workflows;
  include the first three in ci; retain all existing frontend/backend recipes;
  require the Cargo lockfile for Clippy and Rust tests.
- .github/workflows/ci.yml: provision Python 3.14.7 for the Windows Node 22 /
  Rust 1.88 gate; add an independent actionlint 1.7.12 job with a pinned
  official release SHA256; retain pull-request-only trigger scope.
- .github/workflows/security-audit.yml: independent npm and Cargo jobs,
  workflow_dispatch and Monday 08:23 UTC schedule; public registry/advisory
  sources; pinned cargo-audit 0.22.2 installed with --locked on Rust 1.88.0;
  preserve raw JSON, stderr, lock hash, versions, revision and audit exit code;
  always upload each receipt and retain nonzero audit status.
- scripts/check-harness-contracts.py: discover indexed/nonignored instruction
  additions, enforce root/nested sibling imports, reject extra nested rules,
  and derive concrete repository rule/document paths from actual guide text.
  Inline paths are repository-relative unless prefixed with ./ or ../;
  Markdown links are document-relative. Ignore generated adapters, historical
  task receipts, fenced command examples and explicit template placeholders.
- .trellis/scripts/tests/test_harness_contracts.py: 16 structural fixtures,
  including CLI nonzero failures for broken imports and novel missing paths,
  missing nested imports, extra rules, unrelated same-name scope rejection,
  root loading-note allowance, and ignored adapter/runtime controls.
- scripts/test-dashboard-timezones.mjs: run the date suite in separate Node
  processes under UTC, America/Chicago, Asia/Shanghai; verify effective TZ;
  continue the matrix after one failure and return a nonzero aggregate result.

There is no packages/cli/src/templates/trellis/scripts mirror in this project.
Main owns README, AGENTS, docs and specification updates. No product source,
lockfile, global tool, generated adapter or task lifecycle file was changed.

## Checks

| Check | Result | Receipt |
| --- | --- | --- |
| just test-harness | PASS, 35 methods | test-harness-final-v2.* |
| just check-harness | PASS | check-harness-final-v2.* |
| just test-timezones, isolated Node 22.23.3 | PASS, 26 tests in each of 3 zones | test-timezones-final.* |
| just check-workflows, actionlint 1.7.12 | PASS, all workflow YAML | actionlint-final.* |
| just --dry-run ci | PASS, all eight ordered prerequisites present | just-ci-dry-run-final.* |
| Synthetic audit-step replay | npm exit 7 and Cargo exit 9 retained independently with raw output | failure-propagation.json |
| Synthetic timezone failure | Chicago child exit 42 yields runner exit 1; all 3 zones visited | failure-propagation.json |
| Git whitespace checks | PASS | whitespace-validation.json |

Each command result identifies command, revision, versions, exit code and
local evidence boundary. Source hashes identify the uncommitted implementation.
The timezone and actionlint receipts precede the final checker-only hardening;
their affected files are unchanged. owned-source-sha256.json is the final source
manifest. No npm ci or full just ci was run by this child; main owns both.

## First failure and correction

The initial structural run rejected valid source-layout shorthand and a generic
execution directory. check-harness-initial.* preserves that failure. The checker
now targets concrete rule/document paths and explicit repository paths; bare
source conventions and task templates are excluded. No global basename search
or acceptance of an unrelated same-name file was added. Novel undocumented
path fixtures remain failing controls. Parent owns any prose clarification.

## Remaining boundaries

- The workflow definitions and local shell replays do not prove hosted execution.
- Public advisory results and dependency dispositions belong to T03; synthetic
  exit fixtures do not constitute a dependency audit.
- actionlint and cargo-audit provisioning sources are recorded in
  provisioning-sources.json. Hosted installation is not locally accepted.
- Parent runs the full gate on Node 22.23.3 / Rust 1.88.0 after all source owners
  settle, then independent review determines acceptance. Native/fresh-session,
  signing and real-data scenarios remain outside these deterministic checks.
