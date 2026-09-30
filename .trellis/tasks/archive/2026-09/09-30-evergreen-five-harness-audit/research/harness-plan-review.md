# Research: Harness child-plan review

- Query: Review T01, T06, and T08 PRD/design/implementation plans for approval blockers against the current harness audit.
- Scope: Internal planning review. No implementation, task start, trust change, bypass execution, or model call.
- Date: 2026-09-30.
- Reviewed files: `prd.md`, `design.md`, and `implement.md` in `09-30-audit-harness-contracts`, `09-30-audit-harness-guidance`, and `09-30-audit-native-acceptance`.

## Findings

The overall work split is supported by current evidence. Resolve the following contract and dependency points before requesting implementation approval. These findings refer to the initial child-plan text read by this reviewer; retain them if the coordinator later repairs the plans.

### B1 — P1: T01 refers to a nonexistent resume permission input

- Plan evidence: T01 `prd.md:18` requires explicit false for launch and resume. T01 `design.md:5` repeats that requirement.
- Code evidence: `.trellis/scripts/common/cli_adapter.py:382-390` defines `skip_permissions` on `build_run_command`; `build_resume_command` at line 500 accepts only `session_id`.
- Required correction: restrict the Boolean contract to launch. Require Grok named resume to preserve the exact target and contain no newly added approval flag. Do not add a new resume API parameter under this small repair. This keeps the plan consistent with its prohibition on unapproved API changes.

### B2 — P1: The approval artifact needs a concrete native policy table

T01 `prd.md:20` and `design.md:5` refer to an approved policy table, but the initial design does not include the table. An executor cannot select permission behavior from the Boolean name alone. Approve the following current-version proposal as part of the final plan, or replace it explicitly before implementation.

| Harness/version | `skip_permissions=False` launch | `True` or omitted launch argument | Named resume |
| --- | --- | --- | --- |
| Grok Build 1.0.45 | `grok -p <prompt>`; no auto-approval flag | `grok -p <prompt> --always-approve` | `grok --resume <exact_session_id>` |
| Kimi Code 2.0.0 | `kimi -p <prompt>`; no approval-mode flag | `kimi -p <prompt> --yolo`; retains Ask When Needed | `kimi --session <exact_session_id>` |

Keep the public default `skip_permissions=True`. Do not promote Kimi to `--auto`/Never Ask. Document that this legacy Boolean does not imply identical approval semantics on every harness. Current Grok help advertises `--always-approve`; it does not advertise `--yolo`. The proposed Grok true-path change therefore needs explicit inclusion in the approved plan. No bypass command needs to run to validate argv construction.

Required tests: Grok and Kimi false/true/omitted arrays; Grok named resume with two distinct exact IDs; no `-c` replacement; no new permission flag on resume; unchanged other-platform snapshots. Check current help receipts separately from any later live permission acceptance.

### B3 — P1: T01's full-suite gate conflicts with the task order

- T01 `implement.md:17-18` requires both its focused suite and the full Python suite. T01 is first (`design.md:9`).
- T06 owns `test_workflow_phase.py` (`prd.md:22`) and depends on T01 (`design.md:9`). The full suite currently contains the known obsolete marker failure that T06 must repair.
- Required correction: T01 must pass its focused adapter suite and rerun the full suite with the known remaining marker failure recorded as OPEN, not PASS. T06 then repairs the assertion and must pass the full suite. The parent final gate requires all Python tests to pass after T01 and T06. An alternative is to approve and execute the marker-test correction first, but the documents must choose one sequence.

This is a sequencing correction. It does not authorize weakening or deleting the final full-suite requirement.

### B4 — P2: T06/T08 need an acyclic document/evidence handoff

- T06 `design.md:9` consumes T08 reconstruction/native evidence. T08 `design.md:9` runs harness acceptance after T01/T06. Both tasks list `docs/harness-workflows.md` as an owned file.
- Required correction: use `T01 contract -> T06 baseline docs/tests -> T08 native acceptance -> T06 evidence-only final append`, or designate T08 as the serial owner of the final evidence append. T06 can publish accurate UNVERIFIED cells before T08; it must not wait for T08 before its own baseline is complete.
- Clarify that shared docs cannot be edited concurrently. Name the owner of T01's durable policy writeback; T01 initially owns only two Python files while its implementation checklist also promises project-document writeback. T06 can own that writeback.

### B5 — P1 for full closure: T08's authenticated acceptance remains separately gated

- T08 `prd.md:20` asks for five fresh-session receipts of context, model, and permission behavior. T08 `prd.md:22,26` excludes live credentials. `design.md:9` already requires a concrete approved environment command plan.
- Required correction: distinguish offline version/help/file discovery and deterministic reconstruction from authenticated native agent interactions. A synthetic prompt does not remove the need for credentials or a live model call. Record which native checks can run without authentication, and require separate approval for any authenticated session test. Keep that acceptance OPEN/UNVERIFIED until approved and executed.
- Each native receipt needs: executable path/version; fresh-session identity; disposable project/app data path; test prompt; expected context marker and task path; actual selected model; actual permission boundary; expected writes; observed result; and an exit criterion. The current implementation plan lists category names without these procedures (`implement.md:17-20`).
- Do not use OMP `--plan-yolo`, trust-bypass flags, global reinstalls, production credentials, or real data to satisfy an evidence gap. The existing explicit no-global-repair rule remains valid.

### N1 — P2: Avoid implying already-verified native routes

The shared model-routing paragraph in T01/T06/T08 `design.md:13` says Kimi and OMP use their verified native context/role routes. Current evidence verifies files/help and some static code paths. Native Kimi/OMP task execution remains unverified. Prefer: use the observed local adapter route; validate the native route under T08 before claiming acceptance.

### Already supported

- T06 correctly preserves `AGENTS.md` as application authority and treats `CLAUDE.md` as an import entrypoint. No current defect requires modifying the already-correct nested import files.
- T06 correctly replaces marker spelling with emitted-output behavior and preserves the valid alias resolver.
- T06 correctly records `trellis-check` self-fix authority and parent runtime permission override limits.
- T08 correctly separates environment work, blocks unpinned global reinstall/template downgrade, and retains missing native evidence as unresolved.
- Strong models own approval semantics and final review. Lower-cost executors can implement a fixed argv table or evidence-backed documentation after approval. No harness implies a specific price.

## Related Specs and Evidence

- `harness-audit.md` and `evidence/harness-python-tests-first.txt`: current failures and immediate source causes.
- `evidence/harness-grok-help.txt:26-30,103-115`: supported auto-approval and named-resume options.
- `evidence/harness-kimi-help.txt:14-24`: Kimi resume and distinct Ask When Needed/Never Ask policies.
- `.trellis/scripts/common/cli_adapter.py:382-390,468-474,500,553-556`: actual function boundaries.
- `evidence/harness-phase-summary.json`: all 15 canonical phase extractions succeed.
- Root `AGENTS.md`: smallest scoped change and explicit approval for destructive/production work.

## Caveats / Not Found

The reviewer wrote only this task's research files. The reviewer did not repair the child plans or any implementation files. The coordinating agent may now resolve these planning findings within the user-authorized planning scope. This review does not establish live native acceptance or approve the proposed permission table.

## Recheck: 2026-09-30

The reviewer reread the revised T01/T06/T08 PRD, design, and implementation plans, plus the parent design and implementation plan. The original review above remains unchanged as the first snapshot. No test, broad capability investigation, model call, installation, or native session was rerun.

### Disposition of the first findings

| Finding | Current disposition | Current evidence |
| --- | --- | --- |
| B1: Resume permission parameter | RESOLVED in the plan. The Boolean applies only to launch; Grok resume retains its original signature and gains no approval flag. | T01 `prd.md:18-19`; `design.md:5`; parent `design.md:11`. |
| B2: Missing concrete policy table | RESOLVED in the plan. Public default remains True. Grok 1.0.45 false has no flag; true/default uses `--always-approve`. Kimi 2.0.0 false has no flag; true/default keeps `--yolo`/Ask When Needed. No automatic promotion to `--auto` is allowed. This is an approval proposal, not executed behavior. | T01 `design.md:5`; parent `design.md:11`. |
| B3: T01/full-suite sequencing | RESOLVED in the plan. T01 focused adapter tests must pass. The full suite records the known marker failure as open until T06. Final aggregate Python acceptance requires both repairs. | T01 `design.md:9`; `implement.md:17-23`; parent `implement.md:9,12,32`. |
| B4: T06/T08 document dependency | RESOLVED in the plan. T06 produces baseline guidance, T08 supplies later evidence, and T06 owns the serial evidence-only append. Parent document ownership also resolves T01's generic writeback checklist. | T06 `design.md:9`; `implement.md:24`; T08 `design.md:9`; parent `design.md:32`. |
| B5: Authenticated/native acceptance | RESOLVED as an explicit planning boundary. T08 offline command planning can follow parent approval. Installations, authenticated/model-invoking sessions, and native app scenarios require a separate exact plan and approval. Missing fresh-session acceptance remains UNVERIFIED and the child remains open. | T08 `design.md:5,9`; `implement.md:25`; parent `design.md:18`; `implement.md:14,40,44`. |

The resolutions above do not establish implementation success. No user implementation approval, passing repaired tests, fresh native sessions, or authenticated acceptance is inferred from this recheck.

### Remaining wording issues

1. **N1 remains open — evidence strength.** T01, T06, and T08 `design.md:13` still refer to the current verified Kimi/OMP role/context routes. Parent `design.md:22` likewise says OMP uses verified role/model resolution. The audit verifies local declarations, help, and selected source paths. Kimi/OMP native task acceptance remains UNVERIFIED. Replace the phrasing with: `Use the observed local adapter and context declarations. Verify native role/model behavior under T08 before claiming acceptance.` The existing T08 gates prevent implicit native execution, so this is a remaining evidence-description correction rather than an unresolved execution-authority contract.

2. **R1 — approval wording needs one precise sentence.** Parent `implement.md:44` says the next user response approves or revises the plan. A question or status request can also be the next response. Replace that sentence with: `Only explicit user approval authorizes the selected implementation scope. A question or status request does not authorize task start.` The child checklists already require explicit approval; make the parent sentence equally precise.

Subject to those wording corrections, no remaining harness contract or task-order contradiction was found in the reviewed revision. T08 remains a deliberately separate acceptance phase and cannot be marked complete from offline evidence.
