# Domain Retirement

## 1. Scope / Trigger

Use this contract when retiring a managed application domain across the
workbench, typed operations, storage and filesystem. The historical example
is the retired in-app Skill library. It is unrelated to the installed
[PromptHub agent skill](../../../skills/prompthub/SKILL.md) and its
[six-action helper](./data-path-startup.md#local-desktop-helper), which remain active.

## 2. Signatures

- `native/src/routes.rs`: only mounted destinations belong in `DESTINATIONS`.
- `ExportScope`: `data`, `media`, `rule`.
- `RuntimePaths`: `data`, `media`, `rule`, `backup`, `log`. The runtime
  path report also includes `database`.
- `crates/core/src/storage/mod.rs`: fresh `SCHEMA_SQL` omits managed Skill
  tables and indexes. Existing `skills` and `skill_versions` may remain.

## 3. Contracts

- Remove active routes, search and keyboard actions, state, localized claims,
  operations, services, models and dependencies unique to the retired domain.
- Stop creating and reporting its directory and offering it in selective
  export. Do not implicitly delete an existing directory or alter old rows.
- Preserve shared behavior in its neutral owner. Media URL checks still use
  `network_safety`; retiring the managed Skill domain did not remove SSRF
  protection or authorize broader network access.

## 4. Validation & Error Matrix

| Condition | Required behavior |
| --- | --- |
| Fresh database | No retired tables or indexes |
| Existing database with old tables | Startup and normal prompt writes preserve old rows |
| Existing retired directory | No implicit scan, mutation or deletion |
| Selective export | No retired-domain option or emitted scope |
| Untrusted media URL resolves locally | `SSRF_BLOCKED` |

## 5. Good / Base / Bad Cases

- Good: open a fixture with old rows, create a prompt, compare the old rows.
- Base: initialize a fresh database and inspect active tables and indexes.
- Bad: drop old tables, recursively remove old data or remove the separate
  agent skill because it shares the domain name.

## 6. Tests Required

Cover mounted routes and keyboard targets, export scope and runtime paths,
fresh-schema absence and old-row preservation after a real write. Exercise
public and blocked IPv4, IPv6 and hostname cases through the network policy
and media service. Keep agent skill and helper protocol coverage independent.

## 7. Wrong vs Correct

Wrong: treat removal of a UI path as permission to erase user data.

Correct: remove active readers, writers and creation paths while preserving
existing data. Check both fresh and previously initialized libraries.
