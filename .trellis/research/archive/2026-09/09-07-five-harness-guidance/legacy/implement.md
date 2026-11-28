# Implementation plan

## Entry gate

- [ ] Receive explicit approval of the latest root plan, including this child and its semantics.
- [ ] Review current git/task state, load child PRD/design and JSONL context, and read applicable nested AGENTS/specs.
- [ ] Activate this child only after approval using the Trellis lifecycle CLI.
- [ ] Follow scheduling: After harness-phase-context and harness-adapter-arguments. Before toolchain-ci-contract writes README navigation. Final cross-child knowledge reconciliation remains at the root.

## Work and checks

- [ ] Reproduce the owning finding using a focused regression or the recorded read-only probe before correcting behavior.
- [ ] Implement only the design's owned files and mechanism.
- [ ] Run these commands from repository root (new test paths are created during approved execution):

- `trellis --version`
- `trellis init --help`
- `trellis update --dry-run`
- `python -X utf8 .trellis/scripts/get_context.py --mode phase --step 2.1 --platform claude`
- `python -X utf8 .trellis/scripts/get_context.py --mode phase --step 2.1 --platform kimi`
- `python -X utf8 .trellis/scripts/get_context.py --mode phase --step 2.1 --platform omp`
- `git diff --check`

- [ ] Inspect semantics, not only exit codes; retain exact failure output if any check fails.
- [ ] Independent strong-model review verifies each AC and the absence of unrelated changes.
- [ ] Write the accepted invariant/tool applicability to the owning guide/spec; coordinate shared docs with the root.
- [ ] Report missing external/native evidence separately. Do not rerun passed broad gates without relevant new changes or concerns.

## Delivery boundary

No commit, push, archive, global update, paid model launch, or external knowledge publication is authorized by this planning turn. The root owns final integration and any later delivery authorization.

