# Implementation plan

## Entry gate

- [ ] Receive explicit approval of the latest root plan, including this child and its semantics.
- [ ] Review current git/task state, load child PRD/design and JSONL context, and read applicable nested AGENTS/specs.
- [ ] Activate this child only after approval using the Trellis lifecycle CLI.
- [ ] Follow scheduling: After five-harness-guidance. README ownership belongs only to this child. Final combined application gate may be reused if run after the last relevant edit.

## Work and checks

- [ ] Reproduce the owning finding using a focused regression or the recorded read-only probe before correcting behavior.
- [ ] Implement only the design's owned files and mechanism.
- [ ] Run these commands from repository root (new test paths are created during approved execution):

- `cargo metadata --offline --locked --manifest-path src-tauri/Cargo.toml --format-version 1 --filter-platform x86_64-pc-windows-msvc`
- `npm ci (isolated baseline CI only)`
- `just ci`
- `git diff --check`

- [ ] Inspect semantics, not only exit codes; retain exact failure output if any check fails.
- [ ] Independent strong-model review verifies each AC and the absence of unrelated changes.
- [ ] Write the accepted invariant/tool applicability to the owning guide/spec; coordinate shared docs with the root.
- [ ] Report missing external/native evidence separately. Do not rerun passed broad gates without relevant new changes or concerns.

## Delivery boundary

No commit, push, archive, global update, paid model launch, or external knowledge publication is authorized by this planning turn. The root owns final integration and any later delivery authorization.

