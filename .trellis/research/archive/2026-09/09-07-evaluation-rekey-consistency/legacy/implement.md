# Implementation plan

## Entry gate

- [ ] Receive explicit approval of the latest root plan, including this child and its semantics.
- [ ] Review current git/task state, load child PRD/design and JSONL context, and read applicable nested AGENTS/specs.
- [ ] Activate this child only after approval using the Trellis lifecycle CLI.
- [ ] Follow scheduling: After redirect-credential-boundary; before matrix-cancel-terminal. Do not concurrently edit evaluation.rs/security.rs.

## Work and checks

- [ ] Reproduce the owning finding using a focused regression or the recorded read-only probe before correcting behavior.
- [ ] Implement only the design's owned files and mechanism.
- [ ] Run these commands from repository root (new test paths are created during approved execution):

- `cargo test --manifest-path src-tauri/Cargo.toml private_run`
- `cargo test --manifest-path src-tauri/Cargo.toml change_master_password`
- `cargo test --manifest-path src-tauri/Cargo.toml rekey`
- `cargo test --manifest-path src-tauri/Cargo.toml unlock`
- `just fmt-check`
- `just clippy`
- `just test-rust`

- [ ] Inspect semantics, not only exit codes; retain exact failure output if any check fails.
- [ ] Independent strong-model review verifies each AC and the absence of unrelated changes.
- [ ] Inspect every affected key-publication path, including normal V2 unlock, rotation verifier reads, set, and V1 migration; verify the lock order against existing transaction callers before implementing the shared guard.
- [ ] Write the accepted invariant/tool applicability to the owning guide/spec; coordinate shared docs with the root.
- [ ] Report missing external/native evidence separately. Do not rerun passed broad gates without relevant new changes or concerns.

## Delivery boundary

No commit, push, archive, global update, paid model launch, or external knowledge publication is authorized by this planning turn. The root owns final integration and any later delivery authorization.
