//! Dashboard statistics use ISO 8601 timestamps for instants. A trend's `day`
//! is a local calendar date (`YYYY-MM-DD`), not an instant.

use serde::{Deserialize, Serialize};

use super::enums::{PromptRevisionSource, PromptType};

/// Marker name carried by the aggregated remainder bucket of the folder and
/// tag distributions (Top-N + other). The desktop localizes this bucket.
pub const OTHER_BUCKET: &str = "other";

/// Library-wide totals for the dashboard metric strip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardTotals {
    /// Number of prompts in the library.
    pub prompts: u64,
    /// Number of favorite prompts.
    pub favorites: u64,
    /// Number of stored prompt revisions.
    pub versions: u64,
    /// Sum of `usage_count` across all prompts.
    pub total_usage: u64,
}

/// One base-type bucket of the prompt-type distribution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TypeDistributionEntry {
    pub prompt_type: PromptType,
    pub count: u64,
}

/// One folder bucket of the folder distribution, ordered by count descending.
///
/// The aggregated remainder carries `folder_id: None` and the
/// [`OTHER_BUCKET`] marker as `name`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderDistributionEntry {
    pub folder_id: Option<String>,
    pub name: String,
    pub count: u64,
}

/// One tag bucket of the tag distribution, ordered by count descending.
///
/// The aggregated remainder carries the [`OTHER_BUCKET`] marker as `tag` and
/// `aggregated: true`. A real user tag may itself be named `other`, so
/// consumers must discriminate on `aggregated`, never on the tag string.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagDistributionEntry {
    pub tag: String,
    pub count: u64,
    /// `true` only on the synthesized remainder bucket.
    pub aggregated: bool,
}

/// Number of trailing host-local days in a leaderboard row's sparkline series.
pub const RECENT_DAILY_DAYS: usize = 7;

/// One row of the usage leaderboard (top prompts by `usage_count`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageTopEntry {
    pub prompt_id: String,
    pub title: String,
    pub prompt_type: PromptType,
    pub usage_count: i64,
    /// Per-day usage event counts over the trailing [`RECENT_DAILY_DAYS`]
    /// host-local days, ordered oldest to newest and zero-filled on days
    /// without events. Bucketed on the same local-day basis as
    /// [`UsageTrendPoint`]'s `day`.
    pub recent_daily: [u64; RECENT_DAILY_DAYS],
}

/// One day of the usage trend.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageTrendPoint {
    /// Local date label, `YYYY-MM-DD`.
    pub day: String,
    /// Number of usage events recorded on that day.
    pub count: u64,
}

/// One recent edit entry, taken from the prompt revision history.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentEdit {
    pub prompt_id: String,
    pub title: String,
    /// Edit time as an ISO_8601 string.
    pub edited_at: String,
    pub source_action: PromptRevisionSource,
}

/// Full payload returned by `dashboard.stats`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardStats {
    pub totals: DashboardTotals,
    pub type_distribution: Vec<TypeDistributionEntry>,
    pub folder_distribution: Vec<FolderDistributionEntry>,
    pub tag_distribution: Vec<TagDistributionEntry>,
    pub usage_top: Vec<UsageTopEntry>,
    pub usage_trend: Vec<UsageTrendPoint>,
    pub recent_edits: Vec<RecentEdit>,
}
