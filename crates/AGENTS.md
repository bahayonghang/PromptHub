# Shared core and helper

Apply the root rules. Keep both crates independent of desktop runtimes and UI
libraries. Use locked builds with the shared Rust 1.90 toolchain. A change here
can affect both hosts and the installed helper. Run `just native-ci` and
`just ci` from the repository root.

- Put readiness, admission and authorization in `crates/core/src/commands/`.
  Keep domain rules in `crates/core/src/services/` behind injected I/O. Preserve
  the error codes in `crates/core/src/error.rs` across all callers.
- Acquire `conn(state)` for writes and `read_conn(state)` for reads. Use
  `write_operation` or `read_operation` for file content. Hold the lease through
  async work, cancellation and final writes. Never let a pool clone escape it.
- Migration, recovery and restore use exclusive admission. Drain accepted work
  on a blocking worker for at most 30 seconds without holding pool, encryption,
  token or request locks. After handoff, keep reads read-only and reject writes
  with `CONFLICT` until restart. Keep admission closed if rollback fails.
- A schema change requires approval, a startup safety backup, matching fresh
  schema and ordered transactional migrations, and an upgrade test. Use isolated
  fixtures and retain property-test regression seeds.
- Recheck the SSRF policy on every redirect. Keep passwords, keys and private
  content out of diagnostics. Exercise helper ownership both with and without a
  running desktop. Inspect an uncertain write receipt rather than retrying it.
