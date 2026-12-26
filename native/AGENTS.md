# Native desktop

Use the root rules and `crates/AGENTS.md` for shared operations. This is the
opt-in NSH host on GPUI Fast. Keep the UI in Rust and call typed core operations
directly. Keep window handles, system integration and rendering out of core.

- Run Cargo from `native/` with `--locked` so `native/rust-toolchain.toml` and
  `native/Cargo.lock` select the host toolchain and dependency graph. Keep the
  renderer and platform versions paired. Match the desktop, core and helper
  release versions.
- For delayed reads, check the current view, selection and authorization at
  publication. Use `native/src/publication.rs` for superseded requests and
  lock transitions. Test a late completion after a lock and immediate unlock.
- Update every affected catalog in `native/locales/`. Exercise Dashboard day
  boundaries with `just native-timezones` from the repository root.
- Use disposable roots and synthetic data. Keep update fixtures out of release
  builds. A successful build or test does not qualify an installed desktop,
  authorize an update or establish that the archived fallback works.

Run `just native-ci` from the repository root. For changes to shared contracts
or the standalone export, also follow the root verification table.
