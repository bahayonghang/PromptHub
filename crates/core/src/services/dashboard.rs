//! Dashboard_Service: read-only library statistics aggregation (task
//! 09-10-dashboard-stats).
//!
//! [`stats`] returns every Dashboard data section in a single call — totals,
//! the folder/tag/type distributions, the usage leaderboard, the 30-day usage
//! trend, and the recent edit list. Like the other services, it is written
//! against a borrowed [`rusqlite::Connection`] rather than global state, so it
//! is directly unit-testable with an in-memory pool
//! (`storage::create_memory_pool` + `storage::init_schema`) and the
//! Command_Layer hands it a pooled connection.
//!
//! Timestamps are stored as epoch milliseconds. Instants (`editedAt`) cross
//! the wire as ISO_8601 strings (Requirement 4.9); the trend's `day` is a
//! local-date label of the form `YYYY-MM-DD`, computed with the host timezone.

use std::collections::BTreeMap;

use chrono::{DateTime, Days, Local, NaiveDate, TimeZone, Utc};
use rusqlite::{params, Connection};

use crate::error::AppError;
use crate::models::{
    DashboardStats, DashboardTotals, FolderDistributionEntry, RecentEdit, TagDistributionEntry,
    TypeDistributionEntry, UsageTopEntry, UsageTrendPoint, OTHER_BUCKET, RECENT_DAILY_DAYS,
};
use crate::storage::time::{millis_to_iso8601, now_millis};

/// Number of leading entries kept before the remainder folds into `other`.
const DISTRIBUTION_TOP: usize = 8;
/// Number of prompts on the usage leaderboard.
const USAGE_TOP_LIMIT: usize = 10;
/// Number of most-recent revisions in the recent-edits list.
const RECENT_EDITS_LIMIT: usize = 8;
/// Number of trailing local days covered by the usage trend.
const TREND_DAYS: u64 = 30;

/// Maps a raw rusqlite error into an `INTERNAL` [`AppError`].
fn db_err(context: &str, e: rusqlite::Error) -> AppError {
    AppError::internal(format!("{context}: {e}"))
}

/// Decodes a stored enum TEXT column through its serde wire spelling.
fn parse_wire_enum<T: serde::de::DeserializeOwned>(
    raw: &str,
    context: &str,
) -> Result<T, AppError> {
    serde_json::from_value::<T>(serde_json::Value::String(raw.to_string()))
        .map_err(|_| AppError::internal(format!("unknown {context} value `{raw}`")))
}

/// Converts a non-negative count into `u64`.
fn as_count(n: i64, context: &str) -> Result<u64, AppError> {
    u64::try_from(n).map_err(|_| AppError::internal(format!("{context} was negative")))
}

/// Splits a count-descending distribution into the leading entries plus a
/// single aggregated [`OTHER_BUCKET`] entry for the remainder. When the
/// distribution fits within [`DISTRIBUTION_TOP`] it is returned unchanged.
fn fold_other<T>(
    entries: Vec<T>,
    count: impl Fn(&T) -> u64,
    make_other: impl FnOnce(u64) -> T,
) -> Vec<T> {
    if entries.len() <= DISTRIBUTION_TOP {
        return entries;
    }
    let rest = entries[DISTRIBUTION_TOP..].iter().map(&count).sum();
    let mut top: Vec<T> = entries.into_iter().take(DISTRIBUTION_TOP).collect();
    top.push(make_other(rest));
    top
}

/// Returns the full Dashboard payload (task 09-10-dashboard-stats, R2/R3).
pub fn stats(conn: &Connection) -> Result<DashboardStats, AppError> {
    // One time basis for the whole payload, so the 30-day trend and the
    // leaderboard sparklines bucket events against the same local days.
    // A helper can commit a copy or deletion while the report is loading.
    // Pin one SQLite snapshot so its event and lifetime total cannot be split.
    let snapshot = conn
        .unchecked_transaction()
        .map_err(|e| db_err("failed to open dashboard snapshot", e))?;
    let now = now_millis();
    let report = DashboardStats {
        totals: totals(&snapshot)?,
        type_distribution: type_distribution(&snapshot)?,
        folder_distribution: folder_distribution(&snapshot)?,
        tag_distribution: tag_distribution(&snapshot)?,
        usage_top: usage_top(&snapshot, now)?,
        usage_trend: usage_trend(&snapshot, now)?,
        recent_edits: recent_edits(&snapshot)?,
    };
    snapshot
        .commit()
        .map_err(|e| db_err("failed to finish dashboard snapshot", e))?;
    Ok(report)
}

fn totals(conn: &Connection) -> Result<DashboardTotals, AppError> {
    let prompts: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM prompts WHERE deleted_at IS NULL",
            [],
            |row| row.get(0),
        )
        .map_err(|e| db_err("failed to count prompts", e))?;
    let favorites: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM prompts WHERE is_favorite = 1 AND deleted_at IS NULL",
            [],
            |row| row.get(0),
        )
        .map_err(|e| db_err("failed to count favorite prompts", e))?;
    let versions: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM prompt_versions v JOIN prompts p ON p.id = v.prompt_id WHERE p.deleted_at IS NULL",
            [],
            |row| row.get(0),
        )
        .map_err(|e| db_err("failed to count prompt versions", e))?;
    let total_usage: i64 = conn
        .query_row(
            "SELECT COALESCE(SUM(usage_count), 0) FROM prompts WHERE deleted_at IS NULL",
            [],
            |row| row.get(0),
        )
        .map_err(|e| db_err("failed to sum prompt usage", e))?;
    Ok(DashboardTotals {
        prompts: as_count(prompts, "prompt count")?,
        favorites: as_count(favorites, "favorite count")?,
        versions: as_count(versions, "version count")?,
        total_usage: as_count(total_usage, "total usage")?,
    })
}

fn type_distribution(conn: &Connection) -> Result<Vec<TypeDistributionEntry>, AppError> {
    let mut stmt = conn
        .prepare(
            "SELECT prompt_type, COUNT(*) FROM prompts \
             WHERE deleted_at IS NULL \
             GROUP BY prompt_type ORDER BY COUNT(*) DESC, prompt_type ASC",
        )
        .map_err(|e| db_err("failed to prepare type distribution", e))?;
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })
        .map_err(|e| db_err("failed to query type distribution", e))?;
    let mut out = Vec::new();
    for row in rows {
        let (prompt_type, n) = row.map_err(|e| db_err("failed to read type distribution", e))?;
        out.push(TypeDistributionEntry {
            prompt_type: parse_wire_enum(&prompt_type, "prompt_type")?,
            count: as_count(n, "type count")?,
        });
    }
    Ok(out)
}

fn folder_distribution(conn: &Connection) -> Result<Vec<FolderDistributionEntry>, AppError> {
    let mut stmt = conn
        .prepare(
            "SELECT folders.id, folders.name, COUNT(*) AS n \
             FROM folders JOIN prompts ON prompts.folder_id = folders.id AND prompts.deleted_at IS NULL \
             GROUP BY folders.id ORDER BY n DESC, folders.id ASC",
        )
        .map_err(|e| db_err("failed to prepare folder distribution", e))?;
    let rows = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })
        .map_err(|e| db_err("failed to query folder distribution", e))?;
    let mut entries = Vec::new();
    for row in rows {
        let (id, name, n) = row.map_err(|e| db_err("failed to read folder distribution", e))?;
        entries.push(FolderDistributionEntry {
            folder_id: Some(id),
            name,
            count: as_count(n, "folder count")?,
        });
    }
    Ok(fold_other(
        entries,
        |entry| entry.count,
        |count| FolderDistributionEntry {
            folder_id: None,
            name: OTHER_BUCKET.to_string(),
            count,
        },
    ))
}

fn tag_distribution(conn: &Connection) -> Result<Vec<TagDistributionEntry>, AppError> {
    // Reuses the Prompt_Service's fault-tolerant tag parsing: a malformed JSON
    // array is treated as an empty tag list and cannot break the aggregation.
    let mut counts: BTreeMap<String, u64> = BTreeMap::new();
    for (_, tags) in crate::services::prompt::tag_rows(conn)? {
        for tag in tags {
            *counts.entry(tag).or_insert(0) += 1;
        }
    }
    let mut entries: Vec<TagDistributionEntry> = counts
        .into_iter()
        .map(|(tag, count)| TagDistributionEntry {
            tag,
            count,
            aggregated: false,
        })
        .collect();
    entries.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.tag.cmp(&b.tag)));
    Ok(fold_other(
        entries,
        |entry| entry.count,
        |count| TagDistributionEntry {
            tag: OTHER_BUCKET.to_string(),
            count,
            aggregated: true,
        },
    ))
}

fn usage_top(conn: &Connection, now: i64) -> Result<Vec<UsageTopEntry>, AppError> {
    let mut stmt = conn
        .prepare(
            "SELECT id, title, prompt_type, usage_count FROM prompts \
             WHERE deleted_at IS NULL \
             ORDER BY usage_count DESC, id ASC LIMIT ?1",
        )
        .map_err(|e| db_err("failed to prepare usage leaderboard", e))?;
    let rows = stmt
        .query_map([USAGE_TOP_LIMIT as i64], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
            ))
        })
        .map_err(|e| db_err("failed to query usage leaderboard", e))?;
    let mut out = Vec::new();
    for row in rows {
        let (id, title, prompt_type, usage_count) =
            row.map_err(|e| db_err("failed to read usage leaderboard", e))?;
        out.push(UsageTopEntry {
            prompt_id: id,
            title,
            prompt_type: parse_wire_enum(&prompt_type, "prompt_type")?,
            usage_count,
            recent_daily: [0; RECENT_DAILY_DAYS],
        });
    }
    // The sparkline window shares the trend's local-day basis (same `now`).
    let window = DayWindow::ending_at(now, RECENT_DAILY_DAYS as u64);
    for entry in &mut out {
        entry.recent_daily = recent_daily(conn, &entry.prompt_id, &window)?;
    }
    Ok(out)
}

/// One prompt's per-day usage event counts over `window` (the leaderboard
/// sparkline). Uses `idx_usage_events_prompt (prompt_id, used_at)`.
fn recent_daily(
    conn: &Connection,
    prompt_id: &str,
    window: &DayWindow,
) -> Result<[u64; RECENT_DAILY_DAYS], AppError> {
    let mut stmt = conn
        .prepare("SELECT used_at FROM prompt_usage_events WHERE prompt_id = ?1 AND used_at >= ?2")
        .map_err(|e| db_err("failed to prepare recent daily usage", e))?;
    let rows = stmt
        .query_map(params![prompt_id, window.start_ms], |row| {
            row.get::<_, i64>(0)
        })
        .map_err(|e| db_err("failed to query recent daily usage", e))?;
    let mut events = Vec::new();
    for row in rows {
        events.push(row.map_err(|e| db_err("failed to read recent daily usage", e))?);
    }
    let counts: Vec<u64> = window
        .bucket(events)
        .into_iter()
        .map(|(_, count)| count)
        .collect();
    counts
        .try_into()
        .map_err(|_| AppError::internal("recent-daily window bucket count mismatch"))
}

/// Calendar labels are already local dates, whereas revision timestamps are instants.
pub fn local_day_label(value: &str) -> String {
    label_in(value, &Local)
}

fn label_in(value: &str, zone: &impl TimeZone) -> String {
    if let Ok(instant) = DateTime::parse_from_rfc3339(value) {
        return instant.with_timezone(zone).date_naive().to_string();
    }
    if let Some(day) = value.get(..10) {
        if day.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        }) {
            return day.to_owned();
        }
    }
    value.to_owned()
}

fn day_in(millis: i64, zone: &impl TimeZone) -> Option<NaiveDate> {
    DateTime::<Utc>::from_timestamp_millis(millis).map(|dt| dt.with_timezone(zone).date_naive())
}

/// A window of trailing host-local calendar days ending at the day containing
/// `now`. The 30-day trend and the leaderboard sparklines are both bucketed
/// through this type so the two series can never drift apart.
struct DayWindow<Zone = Local> {
    zone: Zone,
    first_day: NaiveDate,
    today: NaiveDate,
    /// Epoch milliseconds of local midnight on `first_day`; lower query bound.
    start_ms: i64,
}

impl DayWindow {
    /// Builds the window of the `days` trailing local days ending today.
    fn ending_at(now: i64, days: u64) -> DayWindow {
        Self::in_zone(now, days, Local)
    }
}

impl<Zone: TimeZone> DayWindow<Zone> {
    fn in_zone(now: i64, days: u64, zone: Zone) -> Self {
        let epoch = NaiveDate::from_ymd_opt(1970, 1, 1).expect("UNIX epoch date is valid");
        let today = day_in(now, &zone).unwrap_or(epoch);
        let first_day = today.checked_sub_days(Days::new(days - 1)).unwrap_or(today);
        // Local midnight of the first day; events before it are out of
        // window. Falls open on the (unreachable) unrepresentable edge.
        let start_ms = first_day
            .and_hms_opt(0, 0, 0)
            .and_then(|midnight| zone.from_local_datetime(&midnight).earliest())
            .map(|dt| dt.timestamp_millis())
            .unwrap_or(i64::MIN);
        DayWindow {
            zone,
            first_day,
            today,
            start_ms,
        }
    }

    /// Buckets event timestamps into per-day counts over this window, ordered
    /// oldest to newest and zero-filled; out-of-window events are ignored.
    /// Yields exactly one entry per day in the window.
    fn bucket(&self, events: impl IntoIterator<Item = i64>) -> Vec<(NaiveDate, u64)> {
        let mut counts: BTreeMap<NaiveDate, u64> = BTreeMap::new();
        for used_at in events {
            if let Some(day) = day_in(used_at, &self.zone) {
                if day >= self.first_day && day <= self.today {
                    *counts.entry(day).or_insert(0) += 1;
                }
            }
        }
        let mut series = Vec::new();
        let mut day = self.first_day;
        loop {
            series.push((day, counts.get(&day).copied().unwrap_or(0)));
            if day == self.today {
                break;
            }
            day = day.succ_opt().unwrap_or(self.today);
        }
        series
    }
}

/// Aggregates `prompt_usage_events` into the trailing [`TREND_DAYS`] local
/// days ending at the day containing `now`, zero-filling days without events.
fn usage_trend(conn: &Connection, now: i64) -> Result<Vec<UsageTrendPoint>, AppError> {
    let window = DayWindow::ending_at(now, TREND_DAYS);
    let mut stmt = conn
        .prepare(
            "SELECT e.used_at FROM prompt_usage_events e \
             JOIN prompts p ON p.id = e.prompt_id \
             WHERE p.deleted_at IS NULL AND e.used_at >= ?1",
        )
        .map_err(|e| db_err("failed to prepare usage trend", e))?;
    let rows = stmt
        .query_map([window.start_ms], |row| row.get::<_, i64>(0))
        .map_err(|e| db_err("failed to query usage trend", e))?;
    let mut events = Vec::new();
    for row in rows {
        events.push(row.map_err(|e| db_err("failed to read usage trend", e))?);
    }
    Ok(window
        .bucket(events)
        .into_iter()
        .map(|(day, count)| UsageTrendPoint {
            day: day.format("%Y-%m-%d").to_string(),
            count,
        })
        .collect())
}

fn recent_edits(conn: &Connection) -> Result<Vec<RecentEdit>, AppError> {
    let mut stmt = conn
        .prepare(
            "SELECT v.prompt_id, v.title, v.source_action, v.created_at \
             FROM prompt_versions v JOIN prompts p ON p.id = v.prompt_id \
             WHERE p.deleted_at IS NULL \
             ORDER BY v.created_at DESC, v.id ASC LIMIT ?1",
        )
        .map_err(|e| db_err("failed to prepare recent edits", e))?;
    let rows = stmt
        .query_map([RECENT_EDITS_LIMIT as i64], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
            ))
        })
        .map_err(|e| db_err("failed to query recent edits", e))?;
    let mut out = Vec::new();
    for row in rows {
        let (prompt_id, title, source_action, created_at) =
            row.map_err(|e| db_err("failed to read recent edits", e))?;
        out.push(RecentEdit {
            prompt_id,
            title,
            edited_at: millis_to_iso8601(created_at),
            source_action: parse_wire_enum(&source_action, "source_action")?,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{PromptRevisionSource, PromptType};
    use crate::services::prompt::{self, PromptCreate};
    use crate::storage::{create_memory_pool, init_schema, DbPool};
    use rusqlite::params;

    fn local_day(millis: i64) -> Option<NaiveDate> {
        day_in(millis, &Local)
    }

    #[test]
    fn local_day_labels_in_utc_chicago_and_shanghai() {
        use chrono_tz::{America::Chicago, Asia::Shanghai, UTC};

        // Inject named zones rather than relying on the OS honoring a TZ override.
        let zones: [chrono_tz::Tz; 3] = [UTC, Chicago, Shanghai];
        for zone in zones {
            for (year, month, day, hour, minute, expected) in [
                (2026, 2, 28, 23, 59, "2026-02-28"),
                (2026, 3, 1, 0, 0, "2026-03-01"),
                (2026, 12, 31, 23, 59, "2026-12-31"),
                (2027, 1, 1, 0, 0, "2027-01-01"),
            ] {
                let instant = zone
                    .with_ymd_and_hms(year, month, day, hour, minute, 0)
                    .unwrap()
                    .to_utc()
                    .to_rfc3339();
                assert_eq!(label_in(&instant, &zone), expected, "{zone}: {instant}");
            }
        }

        let check = |input: &str, expected: [&str; 3]| {
            for (zone, day) in zones.into_iter().zip(expected) {
                assert_eq!(label_in(input, &zone), day, "{zone}: {input:?}");
            }
        };
        for label in ["2026-09-09", "2026-01-01", "2024-02-29"] {
            check(label, [label; 3]);
        }
        // Expected local dates are in UTC, Chicago, Shanghai order.
        check(
            "2026-09-10T04:59:59Z",
            ["2026-09-10", "2026-09-09", "2026-09-10"],
        );
        check("2026-09-10T05:00:00Z", ["2026-09-10"; 3]);
        check("2026-09-09T15:59:59Z", ["2026-09-09"; 3]);
        check(
            "2026-09-09T16:00:00Z",
            ["2026-09-09", "2026-09-09", "2026-09-10"],
        );
        check("2026-09-10T00:30:00+09:00", ["2026-09-09"; 3]);
        check("2026-09-09T23:30:00-07:00", ["2026-09-10"; 3]);

        // Both sides of Chicago's spring gap and fall repeat, then the next midnight.
        check("2026-03-08T07:59:59Z", ["2026-03-08"; 3]);
        check("2026-03-08T08:00:00Z", ["2026-03-08"; 3]);
        check(
            "2026-03-09T04:59:59Z",
            ["2026-03-09", "2026-03-08", "2026-03-09"],
        );
        check("2026-03-09T05:00:00Z", ["2026-03-09"; 3]);
        check("2026-11-01T06:59:59Z", ["2026-11-01"; 3]);
        check("2026-11-01T07:00:00Z", ["2026-11-01"; 3]);
        check(
            "2026-11-02T05:59:59Z",
            ["2026-11-02", "2026-11-01", "2026-11-02"],
        );
        check("2026-11-02T06:00:00Z", ["2026-11-02"; 3]);

        check("2026-09-09Tinvalid", ["2026-09-09"; 3]);
        check("2026-13-40Tinvalid", ["2026-13-40"; 3]);
        check("2026-13-40\n", ["2026-13-40"; 3]);
        check("not a date", ["not a date"; 3]);
        check("", [""; 3]);
    }

    #[test]
    fn calendar_labels_and_event_windows_follow_the_same_local_midnights() {
        use chrono_tz::{America::Chicago, Asia::Shanghai, UTC};

        let ms = |iso: &str| {
            DateTime::parse_from_rfc3339(iso)
                .unwrap()
                .timestamp_millis()
        };
        // Each pair straddles local midnight after a US clock change. Using a
        // fixed offset or subtracting 24 hours misclassifies a boundary here.
        for (zone, midnight, previous, today, hours) in [
            (UTC, "2025-03-10T00:00:00Z", "2025-03-09", "2025-03-10", 24),
            (
                Shanghai,
                "2025-03-09T16:00:00Z",
                "2025-03-09",
                "2025-03-10",
                24,
            ),
            (
                Chicago,
                "2025-03-10T05:00:00Z",
                "2025-03-09",
                "2025-03-10",
                23,
            ),
            (
                Chicago,
                "2025-11-03T06:00:00Z",
                "2025-11-02",
                "2025-11-03",
                25,
            ),
        ] {
            let now = ms(midnight);
            let start = now - hours * 3_600_000;
            let window = DayWindow::in_zone(now, 2, zone);
            assert_eq!(window.start_ms, start);
            let pairs = window.bucket([start - 1, start, now - 1, now]);
            assert_eq!(pairs[0], (previous.parse().unwrap(), 2));
            assert_eq!(pairs[1], (today.parse().unwrap(), 1));
            assert_eq!(label_in(today, &zone), today);
            assert_eq!(label_in(midnight, &zone), today);
            let before = DateTime::from_timestamp_millis(now - 1)
                .unwrap()
                .to_rfc3339();
            assert_eq!(label_in(&before, &zone), previous);
        }
        assert_eq!(label_in("2025-02-31junk", &Chicago), "2025-02-31");
        assert_eq!(label_in("invalid", &Shanghai), "invalid");
    }

    /// Builds an in-memory pool with the schema initialized.
    fn schema_pool() -> DbPool {
        let pool = create_memory_pool().expect("memory pool");
        init_schema(&pool.get().expect("conn")).expect("schema");
        pool
    }

    fn create_prompt(
        conn: &Connection,
        title: &str,
        tags: &[&str],
        folder_id: Option<&str>,
        is_favorite: bool,
        usage_count: i64,
    ) -> String {
        prompt::create(
            conn,
            PromptCreate {
                title: title.into(),
                user_prompt: "body".into(),
                tags: Some(tags.iter().map(|t| t.to_string()).collect()),
                folder_id: folder_id.map(str::to_owned),
                is_favorite: Some(is_favorite),
                usage_count: Some(usage_count),
                ..Default::default()
            },
        )
        .expect("create prompt")
        .id
    }

    fn insert_event(conn: &Connection, id: &str, prompt_id: &str, used_at: i64) {
        conn.execute(
            "INSERT INTO prompt_usage_events (id, prompt_id, used_at) VALUES (?1, ?2, ?3)",
            params![id, prompt_id, used_at],
        )
        .expect("insert usage event");
    }

    /// Local noon of the day `days_ago` days before the day containing `now`.
    fn local_noon_days_ago(now: i64, days_ago: u64) -> i64 {
        local_day(now)
            .and_then(|today| today.checked_sub_days(Days::new(days_ago)))
            .and_then(|day| day.and_hms_opt(12, 0, 0))
            .and_then(|noon| noon.and_local_timezone(Local).earliest())
            .expect("local noon is representable")
            .timestamp_millis()
    }

    fn day_label(days_ago: u64) -> String {
        let today = local_day(now_millis()).expect("today");
        let day = today.checked_sub_days(Days::new(days_ago)).unwrap();
        day.format("%Y-%m-%d").to_string()
    }

    #[test]
    fn stats_on_empty_database_returns_zeroed_payload() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();

        let stats = stats(&conn).unwrap();
        assert_eq!(stats.totals.prompts, 0);
        assert_eq!(stats.totals.favorites, 0);
        assert_eq!(stats.totals.versions, 0);
        assert_eq!(stats.totals.total_usage, 0);
        assert!(stats.type_distribution.is_empty());
        assert!(stats.folder_distribution.is_empty());
        assert!(stats.tag_distribution.is_empty());
        assert!(stats.usage_top.is_empty());
        assert!(stats.recent_edits.is_empty());
        assert_eq!(stats.usage_trend.len(), TREND_DAYS as usize);
        assert!(stats.usage_trend.iter().all(|point| point.count == 0));
        assert_eq!(stats.usage_trend.last().unwrap().day, day_label(0));
    }

    #[test]
    fn stats_aggregates_a_single_prompt() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        conn.execute(
            "INSERT INTO folders (id, name, created_at) VALUES ('f1', 'Folder One', 0)",
            [],
        )
        .unwrap();
        let id = create_prompt(&conn, "My Prompt", &["a", "b"], Some("f1"), true, 5);

        let stats = stats(&conn).unwrap();
        assert_eq!(stats.totals.prompts, 1);
        assert_eq!(stats.totals.favorites, 1);
        assert_eq!(stats.totals.versions, 1, "creation records one revision");
        assert_eq!(stats.totals.total_usage, 5);

        assert_eq!(
            stats.type_distribution,
            vec![TypeDistributionEntry {
                prompt_type: PromptType::Text,
                count: 1,
            }]
        );
        assert_eq!(
            stats.folder_distribution,
            vec![FolderDistributionEntry {
                folder_id: Some("f1".to_string()),
                name: "Folder One".to_string(),
                count: 1,
            }]
        );
        let tags: Vec<(&str, u64, bool)> = stats
            .tag_distribution
            .iter()
            .map(|entry| (entry.tag.as_str(), entry.count, entry.aggregated))
            .collect();
        assert_eq!(tags, vec![("a", 1, false), ("b", 1, false)]);

        assert_eq!(
            stats.usage_top,
            vec![UsageTopEntry {
                prompt_id: id.clone(),
                title: "My Prompt".to_string(),
                prompt_type: PromptType::Text,
                usage_count: 5,
                recent_daily: [0; RECENT_DAILY_DAYS],
            }]
        );

        assert_eq!(stats.recent_edits.len(), 1);
        let edit = &stats.recent_edits[0];
        assert_eq!(edit.prompt_id, id);
        assert_eq!(edit.title, "My Prompt");
        assert_eq!(edit.source_action, PromptRevisionSource::Create);
        assert!(
            edit.edited_at.ends_with('Z'),
            "editedAt must be an ISO_8601 instant: {}",
            edit.edited_at
        );
    }

    #[test]
    fn tag_distribution_counts_multiple_tags_and_survives_malformed_json() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let broken = create_prompt(&conn, "Broken", &["good"], None, false, 0);
        create_prompt(&conn, "Fine", &["good", "extra"], None, false, 0);
        // A malformed tags value must not break the aggregation.
        conn.execute(
            "UPDATE prompts SET tags = 'not json' WHERE id = ?1",
            params![broken],
        )
        .unwrap();

        let stats = stats(&conn).unwrap();
        let tags: Vec<(&str, u64, bool)> = stats
            .tag_distribution
            .iter()
            .map(|entry| (entry.tag.as_str(), entry.count, entry.aggregated))
            .collect();
        assert_eq!(tags, vec![("extra", 1, false), ("good", 1, false)]);
    }

    #[test]
    fn distributions_fold_the_remainder_into_other() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        for index in 0..10 {
            let folder = format!("f{index}");
            conn.execute(
                "INSERT INTO folders (id, name, created_at) VALUES (?1, ?1, 0)",
                params![folder],
            )
            .unwrap();
            let tag = format!("tag{index}");
            create_prompt(
                &conn,
                &format!("P{index}"),
                &["common", tag.as_str()],
                Some(&folder),
                false,
                0,
            );
        }

        let stats = stats(&conn).unwrap();
        // 10 folders -> 8 kept + 1 aggregated other bucket of 2.
        assert_eq!(stats.folder_distribution.len(), 9);
        let other = stats.folder_distribution.last().unwrap();
        assert_eq!(other.folder_id, None);
        assert_eq!(other.name, OTHER_BUCKET);
        assert_eq!(other.count, 2);
        assert!(stats
            .folder_distribution
            .iter()
            .take(DISTRIBUTION_TOP)
            .all(|entry| entry.count == 1));

        // 11 tags: `common` x10 plus tag0..tag9 x1 -> top 8 + other of 3.
        assert_eq!(stats.tag_distribution.len(), 9);
        assert_eq!(stats.tag_distribution[0].tag, "common");
        assert_eq!(stats.tag_distribution[0].count, 10);
        assert!(!stats.tag_distribution[0].aggregated);
        let tag_other = stats.tag_distribution.last().unwrap();
        assert_eq!(tag_other.tag, OTHER_BUCKET);
        assert_eq!(tag_other.count, 3);
        assert!(tag_other.aggregated);
    }

    #[test]
    fn real_other_tag_is_distinguished_from_the_remainder_bucket() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        // A real tag literally named `other`, carried by five prompts.
        for index in 0..5 {
            create_prompt(&conn, &format!("O{index}"), &["other"], None, false, 0);
        }
        // Nine more distinct tags, one prompt each: 10 distinct tags total, so
        // the distribution folds into Top 8 plus a remainder bucket.
        for index in 0..9 {
            let tag = format!("tag{index}");
            create_prompt(&conn, &format!("T{index}"), &[tag.as_str()], None, false, 0);
        }

        let stats = stats(&conn).unwrap();
        let real = &stats.tag_distribution[0];
        assert_eq!(real.tag, "other");
        assert_eq!(real.count, 5);
        assert!(
            !real.aggregated,
            "the real `other` tag must not be marked aggregated"
        );
        let remainder = stats.tag_distribution.last().unwrap();
        assert_eq!(remainder.tag, OTHER_BUCKET);
        assert_eq!(remainder.count, 2);
        assert!(remainder.aggregated);
    }

    #[test]
    fn usage_trend_zero_fills_days_without_events() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        create_prompt(&conn, "Idle", &[], None, false, 0);

        let trend = usage_trend(&conn, now_millis()).unwrap();
        assert_eq!(trend.len(), TREND_DAYS as usize);
        assert!(trend.iter().all(|point| point.count == 0));
        assert_eq!(trend.last().unwrap().day, day_label(0));
        assert_eq!(trend.first().unwrap().day, day_label(TREND_DAYS - 1));
    }

    #[test]
    fn usage_trend_buckets_events_by_local_day() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let id = create_prompt(&conn, "Active", &[], None, false, 0);
        let now = now_millis();
        insert_event(&conn, "e1", &id, local_noon_days_ago(now, 1));
        insert_event(&conn, "e2", &id, local_noon_days_ago(now, 1));
        insert_event(&conn, "e3", &id, now);
        // Outside the 30-day window; must not be counted.
        insert_event(&conn, "e4", &id, local_noon_days_ago(now, 40));

        let trend = usage_trend(&conn, now).unwrap();
        assert_eq!(trend.len(), TREND_DAYS as usize);
        let by_day: BTreeMap<&str, u64> = trend
            .iter()
            .map(|point| (point.day.as_str(), point.count))
            .collect();
        let yesterday = local_day(local_noon_days_ago(now, 1))
            .unwrap()
            .format("%Y-%m-%d")
            .to_string();
        let today = local_day(now).unwrap().format("%Y-%m-%d").to_string();
        assert_eq!(by_day.get(yesterday.as_str()), Some(&2));
        assert_eq!(by_day.get(today.as_str()), Some(&1));
        let total: u64 = trend.iter().map(|point| point.count).sum();
        assert_eq!(total, 3, "the out-of-window event must be excluded");
    }

    #[test]
    fn recent_daily_buckets_events_within_the_seven_day_window() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let active = create_prompt(&conn, "Active", &[], None, false, 10);
        let quiet = create_prompt(&conn, "Quiet", &[], None, false, 1);
        let now = now_millis();
        insert_event(&conn, "e1", &active, now);
        insert_event(&conn, "e2", &active, now);
        insert_event(&conn, "e3", &active, local_noon_days_ago(now, 3));
        // One day before the window opens; must not be counted.
        insert_event(&conn, "e4", &active, local_noon_days_ago(now, 8));

        let stats = stats(&conn).unwrap();
        let top = &stats.usage_top[0];
        assert_eq!(top.prompt_id, active);
        // Ordered oldest -> newest, zero-filled; today is the last bucket.
        assert_eq!(top.recent_daily, [0, 0, 0, 1, 0, 0, 2]);
        // A prompt without events gets an all-zero series.
        let quiet_entry = stats
            .usage_top
            .iter()
            .find(|entry| entry.prompt_id == quiet)
            .unwrap();
        assert_eq!(quiet_entry.recent_daily, [0; RECENT_DAILY_DAYS]);
    }

    #[test]
    fn recent_daily_shares_the_trends_day_basis() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let id = create_prompt(&conn, "Active", &[], None, false, 1);
        let now = now_millis();
        insert_event(&conn, "e1", &id, local_noon_days_ago(now, 1));
        insert_event(&conn, "e2", &id, local_noon_days_ago(now, 1));
        insert_event(&conn, "e3", &id, now);

        let stats = stats(&conn).unwrap();
        let entry = &stats.usage_top[0];
        assert_eq!(entry.recent_daily[RECENT_DAILY_DAYS - 1], 1);
        assert_eq!(entry.recent_daily[RECENT_DAILY_DAYS - 2], 2);
        // A same-day event lands in the same bucket in both series.
        let today_point = stats.usage_trend.last().unwrap();
        assert_eq!(today_point.count, entry.recent_daily[RECENT_DAILY_DAYS - 1]);
        let yesterday_point = &stats.usage_trend[stats.usage_trend.len() - 2];
        assert_eq!(
            yesterday_point.count,
            entry.recent_daily[RECENT_DAILY_DAYS - 2]
        );
    }

    #[test]
    fn trashed_prompts_are_excluded_from_every_dashboard_section_until_restored() {
        let pool = schema_pool();
        let conn = pool.get().unwrap();
        let folder = crate::services::folder::create(
            &conn,
            crate::services::folder::CreateFolderInput {
                name: "Ops".into(),
                ..Default::default()
            },
        )
        .unwrap();
        let id = create_prompt(&conn, "Tracked", &["t1"], Some(&folder.id), true, 4);
        insert_event(&conn, "ev-trashed", &id, now_millis());

        let before = stats(&conn).unwrap();
        assert_eq!(before.totals.prompts, 1);
        assert_eq!(before.totals.favorites, 1);
        assert_eq!(before.totals.versions, 1);
        assert_eq!(before.totals.total_usage, 4);

        prompt::move_to_trash(&conn, &id, true).unwrap();
        let trashed = stats(&conn).unwrap();
        assert_eq!(trashed.totals.prompts, 0);
        assert_eq!(trashed.totals.favorites, 0);
        assert_eq!(trashed.totals.versions, 0);
        assert_eq!(trashed.totals.total_usage, 0);
        assert!(trashed.type_distribution.is_empty());
        assert!(trashed.folder_distribution.is_empty());
        assert!(trashed.tag_distribution.is_empty());
        assert!(trashed.usage_top.is_empty());
        assert!(trashed.recent_edits.is_empty());
        assert!(trashed.usage_trend.iter().all(|point| point.count == 0));

        prompt::restore_from_trash(&conn, &id, true).unwrap();
        let restored = stats(&conn).unwrap();
        assert_eq!(restored.totals, before.totals);
        assert_eq!(restored.usage_top.len(), 1);
        assert_eq!(restored.recent_edits.len(), 1);
        assert_eq!(restored.usage_trend.last().unwrap().count, 1);
    }
}
