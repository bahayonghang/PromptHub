---
status: accepted
---

# In-Table Soft Delete (`deleted_at`) for Prompt Trash

We add a nullable `deleted_at` epoch-millisecond timestamp column on `prompts` in SQLite Schema v9 to represent **Trash** rather than moving rows into a separate archive table, keep incoming **Reference** edges intact while a target is trashed, and retain trashed **Prompts** until manually **Restored** or **Permanently Deleted**. This keeps foreign-key ownership (`prompt_versions`, `prompt_labels`, `prompt_runs`, `prompt_usage_events`, `prompt_references`, and `folder_id ON DELETE SET NULL`) lossless across **Move to Trash** and **Restore** while honoring PromptHub's local-first data-safety guarantees.

## Considered Options

- **Separate `trashed_prompts` archive table**: Avoided duplicating the `prompts` schema and re-parenting or detaching cascading tables (`prompt_versions`, `prompt_labels`, `prompt_runs`, `prompt_usage_events`, `prompt_references`) on every delete and restore.
- **Immediate `mark_incoming_missing` on Move to Trash**: Rejected because nulling `target_prompt_id` on soft delete would make **Restore** lose incoming `@@Title` links even when the user immediately clicks Undo.
- **Automatic 30-day Trash expiration on startup**: Rejected because silent deletion after an idle period violates local-first explicitness; users should never lose saved prompt history without explicit confirmation.
- **Skipping locked private Prompts during Empty Trash**: Rejected in favor of requiring unlock before **Empty Trash** whenever **Trash** contains any private **Prompt**, preventing silent partial clears or unauthorized deletion.

## Consequences

- Every **Active Library** read, count, FTS5 trigger, offline helper preflight check, Dashboard query, tag operation, and portable bundle export must explicitly exclude rows where `deleted_at IS NOT NULL`.
- Portable bundle import with conflict policy `Replace` must clear `deleted_at` when replacing an existing trashed **Prompt** ID so the replaced record returns to the **Active Library** with an appended **Revision**.
- Incoming `@@Title` **References** pointing at a trashed target are treated as missing/unavailable during expansion and listing, automatically resume working on **Restore**, and are marked permanently missing only on **Permanent Delete** or **Empty Trash**.
- Schema v9 requires the standard startup safety backup, fresh-schema parity, transactional v8-to-v9 migration, and upgrade test coverage.
