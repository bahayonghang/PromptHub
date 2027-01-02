---
status: accepted
---

# Dedicated Classification Columns (`agents`, `models`) with Within-Dimension OR Filtering

We store **Target Agents** and **Target Models** as dedicated public JSON-array columns (`agents`, `models`) on `prompts` and `prompt_versions` in SQLite Schema v10 (with FTS5 indexing and trim plus case-insensitive deduplication) rather than overloading free-form `tags` or introducing managed foreign-key lookup tables, evaluate multiple selections within `agents` or `models` as disjunctive OR while keeping cross-dimension filtering conjunctive AND, and expose additive defaulted fields on portable bundle format v2 and local helper protocol v1. This keeps **Classification** first-class across desktop filtering, **Revision** history, batch edits, and helper automation without imposing brittle catalog management or breaking existing libraries and bundles.

## Considered Options

- **Prefixed `tags` (`agent:*`, `model:*`) without a schema change**: Rejected because mixing structured **Classification** into free-form tags pollutes tag counts, complicates independent `Unassigned` queries, and entangles case-sensitive conjunctive tag semantics with agent/model filtering.
- **Managed foreign-key catalog tables (`agent_definitions`, `model_definitions`)**: Rejected because AI agents and models evolve rapidly; requiring upfront catalog creation before classifying a **Prompt** adds unnecessary friction compared to curated picker presets plus free-form entry with case-insensitive deduplication and live library aggregation.
- **Conjunctive AND within `agents` or `models` filters**: Rejected because selecting multiple **Target Agents** or **Target Models** (for example `Claude Code` and `Codex`) represents "usable with either" rather than requiring simultaneous assignment on one **Prompt**, unlike free-form `tags`.
- **Encrypting `agents` / `models` on private Prompts or bumping portable/helper protocol versions**: Rejected because **Classification** is public organizational metadata like `tags` (required for locked-state filtering and **Classification Badge** rendering), and additive defaulted fields keep existing v1/v2 portable bundles and helper protocol v1 clients fully compatible.

## Consequences

- Schema v10 requires the standard startup safety backup, fresh-schema parity, ordered transactional v9-to-v10 migration (defaulting existing rows to `[]` without altering existing `tags` or titles), FTS5 virtual table and sync-trigger rebuild (`prompts_fts`, `prompts_ai`, `prompts_ad`, `prompts_au`), and upgrade test coverage.
- `PromptCounts`, `SearchQuery`, `PromptListItem`, `Prompt`, `PromptVersion`, **Trash** substring search, **Revision** diffs, atomic batch mutations, and local helper `protocolVersion: 1` (`create`, `search`, `get`, `classification.add`, `classification.set`) share one case-insensitive normalization helper so desktop and helper counts, filters, and writes never drift.
- Built-in agent and model presets serve as quick-pick suggestions in editor and batch selectors only and never inject zero-count entries into the **Library Filter Bar**.
