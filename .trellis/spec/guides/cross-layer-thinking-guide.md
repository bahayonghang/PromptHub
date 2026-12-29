# Cross-Layer Thinking Guide

## Trace both directions

- [ ] Start at the user action. Which GPUI view or helper action owns it?
      Follow the typed operation through the service to SQLite, a file or an
      OS adapter. Trace the returned value, failure and cancellation back.
- [ ] Which layer owns the durable representation? Distinguish Rust fields
      from persisted JSON and the helper protocol. Check missing, null,
      empty, invalid and unknown values, dates, ordering and round trips.
- [ ] Which operation admits the work? Check startup readiness separately
      from authorization and [handoff](../cross-layer/data-path-startup.md).
      Who holds the lease through the last write and cleanup? Does exit
      account for queued work before admission?
- [ ] Can the library, selection, request or authorization change before the
      result arrives? Exercise supersession, disposal, cancellation and a
      lock followed by immediate unlock. A committed mutation and permission
      to display the returned content are different facts.
- [ ] If a helper can touch this data, compare online and offline behavior,
      privacy scope and receipts. A lost acknowledgement is not permission
      to retry a write. See [helper dispatch](../cross-layer/data-path-startup.md#local-desktop-helper).

## Check the affected boundary

- [ ] Schema or archive: compare fresh creation with ordered upgrades, safety
      backup, previous formats, rejected input, rollback and retained evidence.
      Use [library foundations](../cross-layer/prompt-library-foundations.md).
- [ ] Evaluation: check stream ordering and cancellation, private result
      commit, redirect policy, immutable evidence and cache identity against
      [the evaluation contract](../cross-layer/prompt-evaluation-loop.md).
- [ ] Usage: check the clipboard outcome independently from the counter and
      event transaction. Check [Dashboard](../cross-layer/dashboard-stats.md)
      snapshots and calendar boundaries.
- [ ] Storage settings: a saved WebDAV or S3 configuration is not a successful
      connection test. `native/src/transfer/provider.rs` keeps stored passwords
      out of drafts. Saving with an omitted password can retain it only for
      the same provider, HTTP origin and username. Test only explicitly entered
      credentials. Check blocked, redirected, denied and timed-out requests.
- [ ] Platform: distinguish stored preferences from OS registration and
      successful dispatch from observed delivery. Exercise [tray and window
      transitions](../cross-layer/window-close-tray.md) with the owner running.
- [ ] Release: keep desktop, helper and skill launcher versions matched. Check
      package inputs under `native/package/`, isolated fixtures under
      `native/fixtures/`, window tooling under `native/capture/` and update
      tooling under `native/update/`. These are separate from the runtime
      updater in `native/src/update/`.

## Report only what was exercised

Use the [workspace checks](../cross-layer/index.md#quality-check) for the
changed paths. State the host, test scope and skipped checks. A unit test,
process fixture, interactive window, installed package and production update
are distinct evidence; none implies the next.
