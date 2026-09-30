# T01/T06 delivery isolation result

Date: 2026-09-30 (America/Chicago).
Status: the bounded test repair passes on both runtime boundaries. Final repository gates remain with the parent session.

## Scope and cause

The working tree contains an unrelated Trellis beta.4 upgrade. The approved harness changes must also pass on the committed beta.3 runtime. The earlier tests coupled the task to uncommitted DSH support and exact display-label resolver mappings. Those assertions introduced 19 subtest failure entries when the task changes were tested with the committed runtime.

This repair changes only `.trellis/scripts/tests/test_cli_adapter.py` and `.trellis/scripts/tests/test_workflow_phase.py`, plus T01/T06 execution evidence. It removes the two DSH expected arrays, the fixed display-label map, and assertions that require the map's internal representation. The canonical extraction checks now assert required content from the shipped workflow.

All Grok/Kimi permission and named-resume checks remain. All five canonical platform content guards, raw display-name heading-only negatives, marker balancing, hook/pull context distinctions, and exact Codex default/auto/sub-agent/inline mode checks remain. No adapter, renderer, workflow, backend, documentation, lifecycle, or workspace Git index was changed by this repair.

The earlier `test-result.md` and T01 `result.md` remain historical receipts. Their DSH coverage and fixed display-label mapping claims are superseded by this delivery-boundary report. Their original passing and failing logs are retained.

## Reproduction boundary

HEAD is `bf3946cfa4de5fd6b0d7130be724f6dda3e49fb6`. The current runtime is `0.7.0-beta.4`; the committed runtime is `0.7.0-beta.3`. Python is `3.14.7` on Windows.

`runtime-boundary-check.py` reconstructs a disposable runtime using HEAD blobs for `.trellis/scripts/`, `.trellis/workflow.md`, `.trellis/config.yaml`, and `.trellis/.version`. It overlays the three current test files, `scripts/check-harness-contracts.py`, and the task-only adapter saved in T01 as `delivery-task-only-cli-adapter.py`.

The task-only adapter starts from the HEAD adapter. The construction copies the current launch/resume docstrings, changes the Grok launch approval flag to `--always-approve`, and changes the Kimi approval comment. The existing exact Grok resume implementation remains unchanged. The artifact asserts that DSH support is absent. The working adapter and workflow are never replaced. The script verifies their hashes, and all overlaid file hashes, after each run.

The 16 instruction-checker tests use disposable fixture repositories and fixture indexes. The workspace repository index is not modified.

## Results

| State | Runtime | Methods | Failure entries | Error entries | Exit |
| --- | --- | ---: | ---: | ---: | ---: |
| Before repair | Current beta.4 | 35 | 0 | 0 | 0 |
| Before repair | HEAD beta.3 plus task-only adapter | 35 | 19 | 0 | 1 |
| After repair | Current beta.4 | 35 | 0 | 0 | 0 |
| After repair | HEAD beta.3 plus task-only adapter | 35 | 0 | 0 | 0 |

The 35 methods comprise 8 adapter, 11 workflow, and 16 instruction-checker methods. The 19 baseline entries comprise 4 DSH entries and 15 fixed display-alias entries. A subtest entry count is not a failed-method count.

Commands:

```text
python -B -X utf8 .trellis/tasks/09-30-audit-harness-guidance/execution/runtime-boundary-check.py before
python -B -X utf8 .trellis/tasks/09-30-audit-harness-guidance/execution/runtime-boundary-check.py after
```

Each boundary uses:

```text
python -B -X utf8 -m unittest discover -s .trellis/scripts/tests -p test_*.py
```

That command matches the `just test-harness` recipe. The four `delivery-before/after-*-runtime.txt` files retain output and exit codes. `delivery-before-metadata.json` and `delivery-after-metadata.json` retain the exact hashes, runtime versions, commands' result counts, and HEAD revision. The before snapshots and `delivery-repair.diff` retain the bounded source change.

## SHA256 after repair

| File or boundary | SHA256 |
| --- | --- |
| Task-only adapter | `e75ef46364bdb1a8bb34f775e98742027ab3a174caa6eac0b4784946f1f61258` |
| Current adapter | `f08e27f70ec2d51d3c2d55dcfbf6ef68a02cc2b2e71a92872c6207e5c0bdbe1b` |
| HEAD workflow | `3fd440739aa2186349790279d778dc22f1fa6a49996201a3f90e5debbe75902f` |
| Current workflow | `84b065cb31a924e4529dbc21bf94f00059ef10369cfacd363f669b48361cdedb` |
| `test_cli_adapter.py` | `7e265466d51dffca159d9bc643007c101dc688f92f33e8288ece133480cb868e` |
| `test_workflow_phase.py` | `15bc10fdfd296a7b518bbb37359516fbe4e52d1b15df44edac4feb7429d15844` |
| `test_harness_contracts.py` | `db9c2add19286522abfb2fe7eb597e3af306b31d3c1068218dcb806dd2a43455` |
| `scripts/check-harness-contracts.py` | `2ee3f19b3a123462e960a9af66f35ef6cc44d592288e4e32297f60004f81a6f0` |

## Limits and remaining gates

These are local deterministic tests. No model CLI was launched. Native approval behavior, session recovery, hook execution, model routing, and isolated machine acceptance remain outside these results. No commit, archive, install, or trust change was performed.

The parent session owns `just check-harness`, final aggregate gates, staging the approved task-only changes, and final delivery review. The uncommitted beta.4 runtime remains outside this test repair.
