# Design

## Boundary and mechanism

Reuse Mutex<EncryptionState> for synchronous key-and-database mutation boundaries. Obtain a database connection before the encryption guard, then acquire the guard before any write transaction; no path may hold a SQLite write transaction while waiting for this guard. Rotation must hold that same guard from verifier/current-key observation through rekey transaction commit and cache replacement. Normal V2 unlock must also hold the guard from verifier read and key recovery through cache publication, so an unlock that recovered an old key cannot publish it after rotation. Include set and V1 unlock/migration entrypoints in this same key-publication review. Provide a small security-owned guarded operation helper rather than exposing key copies across await or adding a second global lock. Private run insertion and completion obtain the current key inside this boundary; remove the retained seal_key across provider await. Never call unlocked_key/cache_key or another locking helper recursively while a guard is held. No guard spans provider await. On locked completion use the existing error taxonomy, persist terminal failure with no output, and emit a matching terminal event. This explicit lock-at-completion behavior is part of the proposed approval contract.

Add a deterministic V2 unlock-versus-rotation interleaving regression: coordinate threads at the verifier/key observation and cache-publication boundaries with a test-only barrier or the guarded helper seam; establish that a recovered pre-rotation key cannot overwrite the new cache. Assert persisted private fields and a subsequent completed run remain decryptable. Include failed password verification/transaction rollback so no failed operation publishes a key. Do not substitute a sleep or a sequential unlock/rotate test for the interleaving.

## Owned files

- src-tauri/src/services/evaluation.rs
- src-tauri/src/services/security.rs
- .trellis/spec/cross-layer/prompt-evaluation-loop.md

## Scheduling

After redirect-credential-boundary; before matrix-cancel-terminal. Do not concurrently edit evaluation.rs/security.rs.

## Harness and model allocation

Strong model only for design, lock ordering, implementation, and independent review (Codex or Claude Code). A lower-cost model may prepare paused-provider test fixtures with exclusive ownership after design review.
The harness is not a model ranking. Verify model availability and actual account price before calling a choice cheaper. No billable comparative trial is required.

## Durable writeback

- .trellis/spec/cross-layer/prompt-evaluation-loop.md
Applicability: application invariants apply to all five tools; native adapter details apply only to the named tools. Project docs remain the source of truth. No user-global skill or team-vault update is included in this execution target.

## Rollback and limits

Revert only this child's patch before delivery if a required invariant fails. Preserve other children and all unrelated user data. No compatibility shim or database migration is introduced. Missing native/provider/CI evidence remains UNVERIFIED.
