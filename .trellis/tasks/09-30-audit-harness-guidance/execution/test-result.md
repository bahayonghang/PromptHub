# T06 workflow test result

Date: 2026-09-30 (America/Chicago).
Status: the delegated T06-AC3 test work is complete. Documentation, specifications, instruction links, and final review remain with the parent.

## Scope and baseline

Only `.trellis/scripts/tests/test_workflow_phase.py` and this task's execution test evidence changed in this delegation. The renderer, workflow markers, ignored adapters, native settings, and product files were not edited. No model CLI, native approval mode, live session resume, commit, or archive ran.

`test_workflow_phase.py.before` preserves the pre-T06 file. The file had no pre-existing tracked diff. The baseline suite ran 11 test methods and failed only `test_markers_use_canonical_ids_not_product_names`. `workflow-baseline.txt` retains the failure and exit code 1.

The removed assertion prohibited valid display labels. The current resolver explicitly maps the relevant canonical IDs to those labels. The replacement exercises that resolver and the production filter against actual workflow step content. No runtime repair was required.

## Verified behavior

- Canonical `claude`, `codex`, `grok`, `kimi`, and `omp` resolve to the expected marker labels or the Codex virtual platform ID.
- Canonical extraction equals direct filtering by the expected label for steps 1.3, 2.1, and 2.2.
- Step 1.3 retains manifest curation, `implement.jsonl`, `check.jsonl`, and `add-context` for all five canonical IDs.
- Steps 2.1 and 2.2 retain the implementation/check dispatch instructions and `Active task:` guards for all five IDs. Missing content fails explicit assertions.
- Claude and OMP retain hook/plugin context instructions. Grok and Kimi retain pull-based context instructions.
- Codex default, `auto`, and `sub-agent` resolve to sub-agent mode. Explicit `inline` retains before-dev/check skill instructions and excludes dispatch instructions and dispatch guards.
- Platform markers exist, opening and closing labels match, and no marker remains unclosed.
- The synthetic lower-level regression still demonstrates that raw filtering with `claude`, `kimi`, or `omp` omits display-label blocks. Resolving the same ID before filtering the same fixture preserves the dispatch content and guard.

## Checks

| Check | Result | Evidence |
| --- | --- | --- |
| Original workflow suite | Exit 1; 11 methods; 1 failure | `workflow-baseline.txt` |
| Updated workflow suite | Exit 0; 11 methods passed | `workflow-green.txt` |
| Full Python suite after T01 and T06 | Exit 0; 19 methods passed | `python-suite-green.txt` |
| Five public step 2.1 invocations | All exit 0; all retain dispatch and guard | `phase-output-summary.json`, `phase-2.1-*.txt` |
| Owned test whitespace check | Exit 0 | `test-diff-check.txt` |

Commands:

```text
python -B -X utf8 -m unittest discover -s .trellis/scripts/tests -p test_workflow_phase.py
python -B -X utf8 -m unittest discover -s .trellis/scripts/tests -p test_*.py
python -B -X utf8 .trellis/scripts/get_context.py --mode phase --step 2.1 --platform <claude|codex|grok|kimi|omp>
git diff --check -- .trellis/scripts/tests/test_workflow_phase.py
```

The platform placeholder denotes five separate invocations. These are local parser and emitted-text checks. They do not establish five native sessions, hook execution, model selection, permissions, or isolated-environment acceptance. T08 owns those evidence boundaries.

## Handoff

`test-implementation.diff` records the delegated test-only change. The parent may complete T06 documentation and specification writeback, then obtain strong review. The passing 19-method aggregate receipt supersedes the known T06 marker failure in the earlier T01 diagnostic; both receipts remain preserved.
