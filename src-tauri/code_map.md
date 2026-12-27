# Rust workspace code map

Read the repository and backend instructions before changing the Rust packages.
Paths below are relative to the repository root.

## Dependency direction

- `src-tauri/src/lib.rs` registers Runtime Bridge commands, binds the local
  endpoint and runs startup. `src-tauri/src/commands/` converts the shared
  results to `CommandResult` and delivers events. Window handles, updater
  plugin objects and platform menu dispatch stay in this package.
- `crates/helper/src/main.rs` is the standalone JSON console entry point.
  `scripts/stage-helper.mjs` builds that package for the legacy bundle.
  `crates/helper/tests/` exercises real processes and the published examples.
- Both depend on `crates/core/`, never the reverse. The root `Cargo.toml`
  owns the release version and `Cargo.lock`. `crates/core/src/identity.rs`
  owns the application identifier. The Tauri build and runtime reject mixed pairs.

## Shared behavior under `crates/core/src/`

- `commands/` — typed use cases. `conn` and `read_conn` own operation leases;
  the data-path and backup operations share the 30-second exclusive handoff.
  `commands/startup.rs` resolves the stable pointer before database creation.
- `state.rs` — AppState, RuntimePaths, request ownership, authorization
  snapshots and handoff. `error.rs` defines ErrorCode and CommandResult.
- `ownership/` and `helper/ipc/` — canonical per-user ownership, same-user
  pipe/socket, bounded frames, version matching and uncertain write receipts.
  `helper/` owns the six operations and offline database checks.
- `models/` and `storage/` — DTOs, connection pool, SCHEMA_SQL, MIGRATIONS,
  CURRENT_SCHEMA_VERSION, FTS, snapshot, mapping and time helpers.
- `services/` — business rules and injected I/O. Search by domain name.
  `prompt.rs` and `version.rs` preserve encrypted, immutable revisions;
  `portable.rs` validates manifests and stages media with rollback;
  `evaluation.rs` owns runs, matrices, labels and cache identity;
  `network_safety.rs` applies outbound policy.

## Verification

Run `just legacy-check-shared` for isolated core and helper builds,
`just legacy-test-rust` for the full Tauri workspace including property tests,
and `just legacy-ci` for the Tauri gate.
Never edit `target/`, staged sidecars, generated schemas or regression seeds.
