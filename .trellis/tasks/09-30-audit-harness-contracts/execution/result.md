# T01 execution result

Date: 2026-09-30 (America/Chicago).
Status: implementation and focused verification complete; parent strong review and T06 documentation writeback remain pending.

## Authorization and scope

The parent `approval.md` records the user's approval. The parent started T01 before dispatch. This agent changed only the two owned Python files and this execution directory. No task lifecycle, product code, generated harness adapter, trust setting, installation, credential, or user data changed. No commit or archive ran.

- `.trellis/scripts/common/cli_adapter.py`: conditionally emit the approved Grok and Kimi launch flags; preserve the requested Grok resume ID.
- `.trellis/scripts/tests/test_cli_adapter.py`: replace the obsolete Grok flag expectation with the approved policy; retain exact false/true/default arrays and two resume IDs; expand other-platform compatibility assertions.
- `execution/`: preserve the working-tree baseline, first failures, implementation diff, test output, and scope checks.

The adapter already contained uncommitted DSH support and other changes. `baseline-diff.txt`, `baseline-status.txt`, `cli_adapter.py.before`, and `test_cli_adapter.py.before` preserve the pre-T01 state. `implementation.diff` contains only this agent's changes relative to that state.

The upstream mirror directory `packages/cli/src/templates/trellis/scripts` does not exist in this application repository. No upstream or installed package was edited.

## Implemented contract

| Surface | False | True or omitted | Boundary |
| --- | --- | --- | --- |
| Grok launch | No approval-mode flag | `--always-approve` | Grok 1.0.45 recorded help and approved policy |
| Kimi launch | No approval-mode flag | `--yolo` | Kimi 2.0.0 Ask When Needed; never `--auto` |
| Grok resume | Not a parameter | Not a parameter | `grok --resume <exact supplied ID>`; no added approval flag |

`skip_permissions=True` remains the launch default. Both method signatures remain unchanged. Exact-array assertions reject additional flags. The second resume fixture has UUID form. Other-platform launch checks now cover omitted, false, and true values; DSH run and resume arrays are also covered.

Recorded help comparison: `../../09-30-evergreen-five-harness-audit/research/evidence/harness-grok-help.txt` lines 26-27 and 114-115 advertise the selected approval and named-resume forms. `harness-kimi-help.txt` lines 18-22 distinguish Ask When Needed from Never Ask. These receipts establish parser documentation, not live native acceptance.

## Checks and retained failures

| Check | Result | Evidence |
| --- | --- | --- |
| Original focused suite | Exit 1; 8 test methods; 4 failure entries across 3 methods | `adapter-baseline.txt` |
| Approved regression expectations before source fix | Exit 1; 8 test methods; 6 failure entries across 5 methods | `adapter-regression-red.txt` |
| Focused suite after source fix | Exit 0; 8 test methods passed | `adapter-green.txt` |
| Full Python diagnostic | Exit 1; 19 test methods; 18 passed, 1 failed | `python-suite-diagnostic.txt` |
| Owned-file whitespace check | Exit 0 | `diff-check.txt` |
| AST scope and signatures | Passed; signatures and all code outside the approved branches unchanged | `scope-check.txt` |

Focused command:

```text
python -B -X utf8 -m unittest discover -s .trellis/scripts/tests -p test_cli_adapter.py
```

Full diagnostic command:

```text
python -B -X utf8 -m unittest discover -s .trellis/scripts/tests -p test_*.py
```

Whitespace command:

```text
git diff --check -- .trellis/scripts/common/cli_adapter.py .trellis/scripts/tests/test_cli_adapter.py
```

The full diagnostic's only failure is `TestHeadingOnlyRegression.test_markers_use_canonical_ids_not_product_names`. The failure is the known T06 obsolete marker assertion. No marker test or renderer was changed in T01. The full-suite receipt predates the T06 repair.

The AST comparison ignored only method docstrings and the approved Grok/Kimi launch branch bodies plus the Grok resume branch body. The remaining module matched the pre-T01 working tree. The separate argument comparison verified that both method signatures were unchanged.

## Acceptance and follow-ups

- T01-AC1 passed: explicit false emits no approval-mode token for Grok or Kimi.
- T01-AC2 passed: both exact resume fixtures are preserved, no approval token is added, and the method signature is unchanged.
- T01-AC3 passed at the unit boundary: true/default policy and unrelated platform arrays pass.
- Parent strong review remains required. The parent owns durable documentation and specification writeback.
- T06 must repair its obsolete assertion and rerun the aggregate Python suite.
- Live model calls, approval-mode behavior, and native session resume were not executed. T08 remains the native evidence boundary.
- Product build, frontend, Rust, and hosted CI checks were not run for this Python-only child. The parent owns aggregate gates.
