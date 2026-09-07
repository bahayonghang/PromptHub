# Serialize private evaluation writes with rekey

## Goal

Private evaluation rows must remain decryptable when password rotation completes while a provider request is in flight.

## Confirmed evidence

Priority: P1. Source: src-tauri/src/services/evaluation.rs:1001; src-tauri/src/services/evaluation.rs:1041; src-tauri/src/services/evaluation.rs:1056; src-tauri/src/services/security.rs:426.
See the root research/audit.md for evidence level and baseline results. Current task status remains planning.

## Requirements

- R1：Private evaluation rows must remain decryptable when password rotation completes while a provider request is in flight.
- R2：Preserve existing contracts outside this child and verify the correction with focused, meaningful checks.
- R3：Record the approved invariant and tool applicability in the owning project documentation after validation.

## Acceptance Criteria

- [ ] AC1（R1，R2）：A paused fake provider permits password rotation to finish before provider release; after release, input, messages, and output decrypt with the current key, including after lock/unlock with the new password.
- [ ] AC2（R1，R2）：Private insert and result commit serialize key selection, ciphertext creation, and database mutation against rotation; no encryption guard spans network await.
- [ ] AC3（R1，R2）：If the application is locked when a private result is committed, discard the result, persist an error terminal run without plaintext output, and report the existing LOCKED error; rotation rollback preserves prior decryptability.
- [ ] AC4（R2）：All checks in implement.md pass, or unavailable external acceptance remains explicitly pending; no unsupported success claim.
- [ ] AC5（R3）：The owning project guide/spec records the accepted behavior and relevant tools after execution.
- [ ] AC6（R1，R2）：A deterministic V2 unlock-versus-rotation interleaving cannot publish a recovered old key after rotation; subsequent private writes remain decryptable, and failed verification/rotation publishes no replacement key.

## Scope and authorization

This turn creates planning artifacts only. Implementation requires approval of the current root plan. No real credentials, schema changes, external writes, commits, global installation, or task activation.
Keep ciphertext format, database schema, public command names, and password-rotation rekey semantics. No real credentials or schema changes. Before writing code, strong review must enumerate all affected guarded-helper call sites; if the existing mutex cannot support this bounded design, revise the plan before expanding into a global encryption rewrite.
