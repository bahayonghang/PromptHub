# Dashboard Stats

## Scenario: Library statistics and usage trend

### 1. Scope / Trigger

Use this contract when changing the Dashboard view, the `prompt_usage_events`
table, or the `dashboard.stats` aggregation. This feature introduced a new
command signature, a schema migration (v8), and a cross-layer
request/response contract, so code-spec depth is mandatory.

### 2. Signatures

```text
dashboard.stats() -> DashboardStats
```

Schema v8 (`crates/core/src/storage/mod.rs`):

```sql
CREATE TABLE prompt_usage_events (
  id TEXT PRIMARY KEY,
  prompt_id TEXT NOT NULL REFERENCES prompts(id) ON DELETE CASCADE,
  used_at INTEGER NOT NULL  -- epoch ms
);
CREATE INDEX idx_usage_events_used_at ON prompt_usage_events(used_at);
CREATE INDEX idx_usage_events_prompt ON prompt_usage_events(prompt_id, used_at);
```

`prompt.incrementUsage` dual-writes in one `unchecked_transaction`
(`services/prompt.rs`): the `usage_count` `UPDATE ... RETURNING` plus one
event row (UUID id, `now_millis()`). Historical `usage_count` is NOT
backfilled; the trend starts at the version that shipped the table.

### 3. Contracts

`DashboardStats` (camelCase on the wire, `crates/core/src/models/dashboard.rs`):

- `totals`: `{ prompts, favorites, versions, totalUsage }`; `totalUsage` is
  `SUM(usage_count)` and includes pre-events history.
- `typeDistribution`: `{ promptType, count }[]` — `GROUP BY prompt_type`.
- `folderDistribution`: `{ folderId, name, count }[]` — Top 8; the remainder
  bucket is discriminated by `folderId: null` with name `"other"`.
- `tagDistribution`: `{ tag, count, aggregated }[]` — Top 8; the remainder
  bucket carries `aggregated: true` (and `tag: "other"`). NEVER discriminate
  by name: a real user tag can be named `other`.
- `usageTop`: `{ promptId, title, promptType, usageCount, recentDaily }[]` —
  Top 10 by `usage_count`; `recentDaily` is 7 counts ordered oldest→newest.
- `usageTrend`: exactly 30 `{ day, count }` entries, ascending, zero-filled;
  `day` is a host-local `YYYY-MM-DD` label.
- `recentEdits`: latest 8 `{ promptId, title, editedAt, sourceAction }` from
  `prompt_versions`; `editedAt` is ISO-8601.

Day-basis rule: ALL day series in one payload share ONE captured `now` and
the host-local `DayWindow` bucketing in `services/dashboard.rs`. The frontend
renders day labels host-locally as well (`src/features/dashboard/dates.ts`
`localDayLabel`); slicing an ISO string (`slice(0, 10)`) prints the UTC day
and drifts near local midnight.

`localDayLabel` preserves an exact ten-character `YYYY-MM-DD` calendar label.
The label has no timezone conversion. ISO timestamp instants use host-local
conversion. Unparseable input retains the existing fallback: return its first
ten characters if they match the date-label shape; otherwise return the input.
Shape recognition does not add calendar-validity checks. These rules apply to
Claude Code, Codex, Grok Build, Kimi Code, and OMP.

The native Dashboard reads the same typed command on a worker. A single
SQLite read transaction covers every section. A copy committed mid-read
appears in both the lifetime total and the event series on the next refresh,
never in just one section. Use `local_day_label` for edit instants and
display trend dates as supplied. Only publish to the live, authorized view.

### 4. Validation & Error Matrix

| Condition | Behavior |
|-----------|----------|
| Empty library | Zero totals, empty distributions, 30 zero-filled days. Show the empty library state, not the zero-event hint. |
| All-zero trend | Frontend shows the "counted since this version" hint, not an empty chart |
| Malformed `tags` JSON row | Row skipped in tag aggregation (`tag_rows`); never breaks stats |
| Prompt deleted | Its events cascade-delete; the trend reflects the surviving library |
| `incrementUsage` on missing id | `NOT_FOUND`; no event row written |

### 5. Good / Base / Bad Cases

- Good: two copies today and one 3 days ago → `recentDaily` `[0,0,0,1,0,0,2]`
  (oldest→newest) and the same-day bucket in `usageTrend` agrees.
- Base: fresh v8 install with zero events → all-zero trend, hint strip shown.
- Bad: backfilling historical `usage_count` into events — fabricates a trend
  shape that never happened.

### 6. Tests Required

- Migration: v7→v8 upgrade preserves data and `usage_count`; fresh install
  creates the table; double-run idempotent.
- Service: `increment_usage_writes_a_usage_event_row`,
  `increment_usage_missing_id_writes_no_event`; dashboard stats: empty DB,
  multi-tag + malformed JSON, Top-8 folding, zero-filled trend, cross-day
  bucketing, `recent_daily_shares_the_trends_day_basis`,
  `real_other_tag_is_distinguished_from_the_remainder_bucket`.
- Bridge: wire name `dashboard.stats` (`src/features/dashboard/api.test.ts`).
- Frontend: flat-baseline sparkline on a zero series, literal-`other` tag
  keeps its label and hue dot, host-local date rendering
  (`dates.test.ts`), 7-bundle i18n parity (`i18nKeys.test.ts`).

Run `src/features/dashboard/dates.test.ts` in separate processes with `TZ=UTC`,
`TZ=America/Chicago`, and `TZ=Asia/Shanghai`. Assert unchanged calendar labels,
fixed expected dates around midnight and ISO offsets, Chicago DST transitions
and subsequent midnight, and malformed-input fallback including a newline
suffix. Set timezone only in the child process. Run `just frontend-build` and
`just frontend-test` after the focused matrix.

### 7. Wrong vs Correct

#### Wrong

```rust
// Two separate `now` calls: trend and per-row series can disagree at midnight.
let trend = usage_trend(conn, now_millis())?;
let top = usage_top(conn, now_millis())?;
```

```tsx
// UTC day label + name-based bucket detection.
<span>{edit.editedAt.slice(0, 10)}</span>
const isOther = entry.tag === "other";
```

#### Correct

```rust
// One captured `now`; every day series buckets through DayWindow.
let now = now_millis();
let trend = usage_trend(conn, now)?;
let top = usage_top(conn, now)?;
```

```tsx
<span>{localDayLabel(edit.editedAt)}</span>
const isOther = entry.aggregated === true;
```
