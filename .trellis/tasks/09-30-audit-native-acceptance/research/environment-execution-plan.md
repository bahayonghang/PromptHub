# T08-A: Isolated supported-toolchain execution plan

Date: 2026-09-30. Status: separately approved and executed for T08-A.
The user approved "批准 T08-A 隔离工具链与完整验收". Results are in
../execution/result.md; the parent approval record retains the scope boundary.

## Decision and scope

Approve only an isolated Node 22.23.3 and Rust 1.88.0 setup plus the existing
repository gate. No global PATH/default changes, npm launcher repair, Trellis
regeneration, model session, native app launch, signing, commit, or publication.
The parent approval explicitly reserves installation changes for this concrete
plan. This approval does not open the T05 migration scope or T08-B/C sessions.

## Inputs and destinations

- Official Node source: https://nodejs.org/dist/v22.23.3/
- Artifact: node-v22.23.3-win-x64.zip. Verify against the same release's
  SHASUMS256.txt before extraction. Release index evidence is node22-plan-source.json.
- Tool root: D:/Documents/Code/Rust/Exp/PromptHub/.trellis/tasks/09-30-audit-native-acceptance/research/runtime/
- Node extraction: runtime/node-v22.23.3-win-x64/.
- RUSTUP_HOME for this process tree: runtime/rustup/.
- CARGO_TARGET_DIR for supported validation: runtime/target-rust-1.88/.
- Keep existing CARGO_HOME for public registry/build cache. No credentials read.
- Pin RUSTUP_TOOLCHAIN=1.88.0 and RUSTUP_AUTO_INSTALL=0 after installation.

## Execution order after approval

1. Create only the named task-local directories and ignore runtime artifacts.
2. Download the named Node archive and checksum file from nodejs.org. Verify SHA256.
3. Extract Node into the named path. Invoke its node.exe and npm.cmd explicitly
   and record versions. Prepend that directory to the child process PATH only.
4. Under the isolated RUSTUP_HOME, run the existing rustup executable:
   `rustup toolchain install 1.88.0 --profile minimal --component clippy --component rustfmt --no-self-update`.
5. In the same scoped environment, select RUSTUP_TOOLCHAIN=1.88.0, record
   `rustc --version`, `cargo --version`, `node --version` and `npm --version`.
6. Once repository dependency/source writes settle, run `npm ci` then `just ci`
   from the repository root. Retain all output and exit codes. If dependencies
   reject Rust 1.88 or Node 22, report the package constraints; do not raise MSRV.
7. Process exit restores inherited environment. Leave owned caches for inspection;
   do not recursively delete anything without a verified path and authorization.

## Acceptance

- Selected node.exe resolves inside the task-local Node directory.
- rustup uses the task-local RUSTUP_HOME and exactly Rust 1.88.0.
- The complete just ci result is retained, including every unrun later recipe
  if an earlier prerequisite fails. Narrow passes cannot replace the full gate.
- Expected monetary API cost: none; no paid model/provider invocation.
- Downloads consume disk and network; build artifacts remain task-local.

## Other T08 boundaries remain closed

T08-B needs a matching beta.4 Trellis generator source plus five exact model,
trust, permission and session commands with an approved cost cap. The current
PATH generator 0.6.17 is not a substitute. The working explicit Codex binary is
C:/Users/lyh/AppData/Local/OpenAI/Codex/bin/c6fe824d725f02d7/codex.exe.

T08-C needs verified isolated Tauri app-data identity/path and T05 completion
before repeated data-directory restart scenarios. Import/native window scenarios
need their own synthetic profile plan. Changing APPDATA alone is not proof that
the Tauri platform path resolver is isolated. No production app launch is allowed
under this plan.
