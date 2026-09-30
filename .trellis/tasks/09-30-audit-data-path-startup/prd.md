# T05: Persisted data-directory startup resolution

## Goal

Persisted data-directory startup resolution. Parent requirements: R1, R3, R5. Priority: P1.

## Confirmed Finding

Synthetic applyChange returns restartRequired=true, but the startup resolver selects the default data directory again.

## Scope

- `src-tauri/src/services/data_path.rs`
- `src-tauri/src/commands/data_path.rs`
- `src-tauri/src/commands/startup.rs`
- `src-tauri/src/lib.rs`
- `src-tauri/src/state.rs`
- `src-tauri/src/commands/window.rs`
- `.trellis/spec/cross-layer/data-path-startup.md (new)`
- `.trellis/spec/cross-layer/index.md`
- `src-tauri/src/commands/mod.rs`
- `src-tauri/src/services/sync.rs (reuse the SQLite snapshot seam)`
- `src-tauri/tests/data_path_properties.rs`
- `src-tauri/tests/runtime_paths_properties.rs`
- `src/features/settings/settingsStore.test.ts`
- `src-tauri/code_map.md`

The user-approved scope-amendment.md also includes these command files under
src-tauri/src/commands/: evaluation.rs, sync.rs, media.rs, dashboard.rs,
prompt.rs, prompt_type.rs, folder.rs, version.rs, settings.rs, security.rs,
rules.rs and portable.rs. src-tauri/AGENTS.md records the admission convention.
The recommended pointer-preserving promotion is the selected behavior.

## Acceptance Criteria

- T05-AC1: No-config startup preserves default layout.
- T05-AC2: Synthetic switch/migrate and restart use the selected database; the same applied path is no longer pending.
- T05-AC3: Two subsequent switches/restarts retain a stable pointer and select the last target.
- T05-AC4: Invalid/unavailable target fails before readiness and preserves source/config without creating a replacement database.
- T05-AC5: Storage, status and runtime-path reporting agree; sibling roots remain unchanged.
- T05-AC6: Before implementation, the write-path inventory and strong-reviewed handoff design establish ownership of every accepted/in-flight/background write. No resolver-only patch may enable migrate adoption.
- T05-AC7: A deterministic synthetic WAL/concurrent-writer test proves all accepted writes before the handoff are present at the destination, and subsequent writes are rejected until restart.
- T05-AC8: Snapshot, target-validation, and pointer-publication failures preserve the source and old selection, restore write availability, and never expose a half-prepared target.

## Authorization and Exclusions

The parent plan and recommended scope amendment were explicitly approved on
2026-09-30. Local task commits and archival are also authorized after checks.
Preserve pre-existing changes. Push, release, live credentials and production
data operations remain excluded. T08 native sessions are separate scope.

Do not operate on user data. Moving media or changing on-disk layout reopens scope review. Reuse existing fatal startup UI.
