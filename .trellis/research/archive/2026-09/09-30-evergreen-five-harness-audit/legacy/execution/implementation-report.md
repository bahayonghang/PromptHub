# Authorized local implementation and delivery report

Date: 2026-09-30. Repository: PromptHub, branch dev. Audit base:
`bf3946cfa4de5fd6b0d7130be724f6dda3e49fb6`. The user approved implementation,
T08-A isolated tooling, T05 pointer-preserving expansion, further bounded repairs,
local commits, and administrative task archival. See ../approval.md.

## Delivered scope

| Task | Delivered result |
| --- | --- |
| T01 | Correct Grok approval flag and preserve false/default permission and exact resume contracts; task-only patch excludes unrelated DSH work |
| T02 | Exact calendar labels precede timestamp parsing; midnight, offset, DST, and malformed-input regressions |
| T03 | npm/Cargo vulnerability repairs, unused S3 XML feature removal, and fontdb 0.24 maintenance migration with deterministic licensed font fixture |
| T04 | Portable media staging and rollback cover partial writes, collisions, database commit failure, and cleanup failure |
| T05 | Stable bootstrap pointer, startup selection, complete-operation admission/drain, consistent SQLite snapshots, pointer-preserving promotion, rollback, and read-only pending restart |
| T06 | Five-harness instruction/context/model/permission/evidence guidance with committed beta.3 versus local beta.4 boundaries |
| T07 | Python, instruction and timezone gates; independent weekly/manual security jobs; workflow syntax checks |
| T08-A | Isolated Node 22.23.3/npm 10.9.9/Rust 1.88.0 setup, npm ci, and supported complete gate |

Each child retains its result.md, source/test inventories, exact commands, and
first-failure receipts. T05 covers all 128 registered command annotations at the
source inventory boundary. Async/WAL/rollback tests supply separate runtime
fixture evidence. Inventories alone do not prove behavior.

## Final supported acceptance

`delivery-final-just-ci.json` and `.log` record the final complete `just ci`,
executed 2026-09-30 from 09:59:30 to 10:02:36 UTC, exit 0. The earlier
`supported-just-ci` receipts and `implementation-report-increment-1.md` describe
the first increment and remain historical evidence.

| Check | Final result |
| --- | --- |
| Python harness regressions | 35 passed |
| Instruction imports and documented paths | PASS |
| Calendar matrix | 26 passed in each of UTC, America/Chicago, Asia/Shanghai |
| Frontend build and TypeScript | PASS |
| Frontend suite | 512 passed in 64 files |
| Rust formatting and all-target Clippy with warnings denied | PASS |
| Rust unit/integration/doc suites | 586 passed; 0 failed; 1 existing test ignored |

`delivery-final-test-summary.json` records parsed counts. Its Rust totals do not
add overlapping focused test runs. All 39 code/check file fingerprints in
`delivery-source-freeze.json` remained unchanged across the complete gate.

The ignored test remains `services::evaluation::tests::live_openai_compatible_smoke`.
Its `PROMPTHUB_LIVE_OPENAI_*` credentials/provider conditions were not authorized.
No assertion, seed, threshold, or existing ignored-test condition was weakened.

## Independent review and retained failures

The final review rechecks T01/T06 delivery against both HEAD beta.3 plus the
approved adapter patch and the current local beta.4 runtime: each passes 35/35.
The tested adapter patch contains no DSH changes. The review validates T05
clauses, topology, full-operation leases, hidden writers, rollback, and pointer
publication, and independently checks font hashes, exact dependency delta, and
license provenance.

The T05 owner corrected prepublication target usability and pending status after
in-place recovery. The final reviewer added the missing successful-replacement /
failed-pool-reopen regression and clarified IO/VALIDATION classification in the
shared spec. The exact test passes and is included in the complete gate. Product
logic did not change during the final reviewer increment.

Original workflow-marker, structural-check, portable-import, evaluator-fixture,
and Clippy failures remain in dated receipts. Fixed retests do not erase them.
The final aggregate gate has no failures.

## Dependency result and remaining work

The current npm audit has 0 vulnerabilities. The final Cargo audit has
0 vulnerabilities, 6 unmaintained warnings, and 1 unsound warning. No advisory
ignore or exception was added. Exact data and dispositions are under T03
`execution/fontdb-maintenance.md` and its audit/source-review files.

The remaining warnings concern proc-macro-error, five UNIC packages, and glib.
Reviewed upstream routes exceed the current Rust 1.88 or dependency contract.
They remain open for a separately reviewed dependency/platform update.
fontdb 0.24 includes a minimal parser derived from ttf-parser 0.25.1. Removal of
the external package warning establishes maintenance migration, not a parser
security repair or native font-discovery acceptance.

## Durable project writeback

The applicable contracts are in AGENTS.md, docs/harness-workflows.md, the README
pair, backend navigation/admission instructions, and cross-layer harness,
calendar, portable-import, and data-path specifications. They apply to Claude
Code, Codex, Grok Build, Kimi Code, and OMP; native adapter differences stay
explicitly labeled. Strong review owns permission, state, rollback, dependency,
and evidence decisions. Bounded approved fixture/docs/package edits may use a
lower-cost model after availability and price verification.

Global skills and Basic Memory were not modified. No unrelated Trellis scaffold
upgrade is delivered. The 20 unrelated files, remaining DSH adapter edits, and
pre-existing review directory remain local. The full registry snapshot and two
unrelated source snapshots are retained under exact local ignore rules with
hashes; reduced evidence is committed.

## Archive and acceptance boundary

The user authorized local work commits followed by archival of the parent and
8 children. `delivery-plan.md` records commit boundaries. Delivery/archive records
retain commit hashes, original parent-child relations, and repaired references.
Administrative archive status does not mark unrun controls as passed.

T08-B/C fresh authenticated harness sessions, ignored-adapter reconstruction,
native repeated restart/import, WebView/notifications/tray/window behavior,
signed updater acceptance, and hosted CI remain UNVERIFIED. No native app,
production data path, real provider, credential, signing, hosted dispatch, push,
PR, or release was used. Crash/power-loss and external-process locking guarantees
are outside the approved T05 contract.

Final independent report: review-final-t05-fontdb-20260930.md. The reviewer
records zero remaining blocking findings and has stopped all writes.
