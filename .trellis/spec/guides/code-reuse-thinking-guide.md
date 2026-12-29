# Code Reuse Thinking Guide

Before adding a helper, locate the existing owner in [the code map](../../../code_map.md).
Compare callers' inputs, outputs, lifetimes and errors. Share a rule when it
must stay identical; keep different policies explicit even when their code
looks similar.

## Choose the owner

- [ ] Desktop and helper both mutate the same records: use a core service
      and the existing transactions. Keep the helper's non-private scope and
      versioned receipts distinct from desktop presentation.
- [ ] Two readers parse the same payload: decode once at its boundary and
      pass typed projections. Use exhaustive Rust `match` arms for actions,
      phases and outcomes. Preserve identity and revision fields from the
      authoritative writer, not a second local counter.
- [ ] Another operation needs a database handle or file: reuse admission in
      `crates/core/src/commands/`, not a direct pool checkout from the UI.
- [ ] A view starts a delayed read: use `LibraryView::request` and
      `Read::publish` in `native/src/publication.rs`. Only swap UI state in
      the publication callback; re-entering core can lock the same mutex.
- [ ] List and grid need the same interaction: share actions and focus return
      by prompt ID, not a copied row index. Use `native/src/controls.rs` and
      `native/src/design.rs` for common controls and appearance.
- [ ] A surface gains a label, status or accessible name: declare it with
      `catalog!` and supply all seven catalogs under `native/locales/`.
      Unsupported language tags can resolve to English; missing, duplicate
      or empty keys in a supported language must fail its contract test.
- [ ] Another network client needs outbound access: reuse the shared DNS and
      SSRF policy. Preserve each client's stricter credential and redirect
      rules. Do not infer authorization for a new origin from a prior hop.

## Check for drift

Trace every consumer of a changed constant, schema field or path. Compare
fresh and upgraded data, saved and reloaded state, and direct and packaged
entry points where relevant. Keep one source for release versions and one
owner for each transition. If two paths intentionally differ, test the
observable difference rather than making them share a permissive default.
