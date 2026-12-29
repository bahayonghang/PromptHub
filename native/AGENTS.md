# Native desktop

Use the root rules and `crates/AGENTS.md` for shared operations. Build the
desktop with NSH on GPUI Fast. Call typed core operations directly. Keep window
handles, system integration and rendering out of core.

- Use the locked root workspace. Keep the renderer and platform versions
  paired and the approved platform features in `native/release_graph.py`.
- For delayed reads, check the current view, selection and authorization at
  publication. Use `native/src/publication.rs` for superseded requests and
  lock transitions. Test a late completion after a lock and immediate unlock.
- Update every affected catalog in `native/locales/`. Exercise Dashboard day
  boundaries with `python scripts/test-native-timezones.py` from the root.
- Keep `just dev` on the release `prompthub-native --existing-library` path.
  Reject an inherited `PROMPTHUB_TEST_APP_DATA_ROOT`, remove
  `PROMPTHUB_TEST_INSTALL_ROOT` from the child environment and warn before
  opening the library. Exit code 73 means the running owner was activated.
- Keep update fixtures out of release builds. `just ci` does not qualify an
  installed desktop or authorize an update.
