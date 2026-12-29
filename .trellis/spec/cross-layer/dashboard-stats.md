# Dashboard Stats

## 1. Scope / Trigger

Use this contract when changing library statistics, copy usage, local date
handling or the Dashboard in `native/src/dashboard.rs`.

## 2. Signatures

`commands::dashboard::dashboard_stats(&AppState) -> Result<DashboardStats, AppError>`
uses `read_conn` and `services::dashboard::stats(&Connection)`. The typed
report is defined in `crates/core/src/models/dashboard.rs`.

Schema v8 (`crates/core/src/storage/mod.rs`):

```sql
CREATE TABLE IF NOT EXISTS prompt_usage_events (
  id TEXT PRIMARY KEY,
  prompt_id TEXT NOT NULL REFERENCES prompts(id) ON DELETE CASCADE,
  used_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_usage_events_used_at ON prompt_usage_events(used_at);
CREATE INDEX IF NOT EXISTS idx_usage_events_prompt ON prompt_usage_events(prompt_id, used_at);
```

`services::prompt::increment_usage` commits the counter update and a UUID
usage event with an epoch-millisecond `used_at` together after [clipboard
transfer](./prompt-library-foundations.md#scenario-recording-a-clipboard-copy-as-usage).
Historical `usage_count` is not backfilled into events.

## 3. Contracts

- `totals`: prompts, favorites, versions and `total_usage` (sum of all
  `usage_count`, including history before events).
- `type_distribution`: prompt counts by base `prompt_type`.
- `folder_distribution`: top eight folders with prompts; only the remainder
  has `folder_id: None`. `tag_distribution`: top eight tags; only the
  remainder has `aggregated: true`. A real name can be `other`.
- `usage_top`: ten highest lifetime counts with prompt ID, title, base kind
  and `recent_daily`, seven zero-filled counts oldest first.
- `usage_trend`: 30 zero-filled `{day, count}` entries oldest first. `day`
  is a host-local `YYYY-MM-DD` label. The view shows newest first.
- `recent_edits`: latest eight revisions with prompt ID, title, ISO-8601
  `edited_at` instant and `source_action`.

Read every section in one SQLite transaction and capture `now_millis()` once.
Both day series use `DayWindow` calendar boundaries, not fixed 24-hour steps.
A copy committed between sections appears in both series and the total on
the next refresh, never in just one section. Load on a worker and publish only
to the current authorized view.

Display trend labels as supplied. `services::dashboard::local_day_label`
converts RFC 3339 instants to the host-local date. For unparseable input,
return the first ten bytes if they have the ASCII `YYYY-MM-DD` shape, without
calendar validation; otherwise preserve the input.

## 4. Validation & Error Matrix

| Condition | Behavior |
| --- | --- |
| Empty library | Zero totals, empty distributions, 30 zero days; show the empty library state |
| Prompts but no events in the window | Show coverage information without zero-height bars |
| Malformed tags JSON | Skip that row in tag aggregation |
| Prompt deleted | Cascade-delete its events; the report reflects surviving prompts |
| Missing ID at increment | `NOT_FOUND`; no event |
| Report load failed | Show the error code and allow retry, not fabricated zero counts |

## 5. Good / Base / Bad Cases

- Good: two copies today and one three days ago give `[0,0,0,1,0,0,2]`
  for that prompt; its contributions agree with the corresponding trend days.
- Base: importing lifetime usage of 30 without events leaves daily counts zero.
- Bad: distributing the imported total over the last month invents history.

## 6. Tests Required

- Storage: v7 → v8 preserves prompts and counts; fresh creation and repeated
  initialization create no synthetic events.
- Core: successful and missing-ID increments, empty data, malformed tags,
  top-eight folding, literal `other`, zero fill and matching day windows.
- Run `cargo test --locked -p prompthub-core --lib services::dashboard::tests`
  from the root. Include `local_day_labels_in_utc_chicago_and_shanghai` and
  `calendar_labels_and_event_windows_follow_the_same_local_midnights`.
  Use explicit UTC, America/Chicago and Asia/Shanghai zones, including offset
  instants, DST changes, subsequent midnight and malformed input. Do not
  change the machine timezone.
- `native/tests/dashboard.rs`: race a copy against a report, then delete the
  prompt. Verify the snapshot, subsequent refresh and cascade. Check empty
  versus zero-event views, localized remainder labels, keyboard navigation
  and seven catalogs separately. Use `just ci` for the workspace gate.

## 7. Wrong vs Correct

Wrong: take the date prefix of a valid UTC instant, sample the clock twice,
or translate every tag named `other`.

Correct: convert edit instants with `local_day_label`, share one captured
clock value and use `entry.aggregated` to localize only the remainder.
