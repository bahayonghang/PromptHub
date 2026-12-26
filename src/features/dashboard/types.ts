/**
 * Frontend mirrors of the `dashboard.stats` DTOs (task 09-10-dashboard-stats).
 *
 * Field names match the backend's serde camelCase wire shape
 * (`crates/core/src/models/dashboard.rs`). Enum-valued fields reuse the prompt
 * feature's literal unions; instants cross the wire as ISO_8601 strings, while
 * the trend's `day` is a local-date label of the form `YYYY-MM-DD`.
 */
import type { PromptRevisionSource, PromptType } from "../prompts/types";

/**
 * Marker `name`/`tag` value carried by the aggregated remainder bucket of the
 * folder and tag distributions (Top-N + other). Render a localized label for
 * it; never show the raw marker. Tag buckets must additionally be
 * discriminated by `TagDistributionEntry.aggregated` — a real user tag may
 * itself be named `other`.
 */
export const OTHER_BUCKET = "other";

/** Library-wide totals for the metric strip. */
export interface DashboardTotals {
  /** Number of prompts in the library. */
  prompts: number;
  /** Number of favorite prompts. */
  favorites: number;
  /** Number of stored prompt revisions. */
  versions: number;
  /** Sum of `usageCount` across all prompts. */
  totalUsage: number;
}

/** One base-type bucket of the prompt-type distribution. */
export interface TypeDistributionEntry {
  promptType: PromptType;
  count: number;
}

/**
 * One folder bucket of the folder distribution, ordered by count descending.
 * The aggregated remainder carries `folderId: null` and {@link OTHER_BUCKET}
 * as `name`.
 */
export interface FolderDistributionEntry {
  folderId: string | null;
  name: string;
  count: number;
}

/**
 * One tag bucket of the tag distribution, ordered by count descending. The
 * synthesized remainder bucket carries {@link OTHER_BUCKET} as `tag` with
 * `aggregated: true`; a real user tag may itself be named `other`, so
 * consumers must discriminate on `aggregated`, never on the tag string.
 */
export interface TagDistributionEntry {
  tag: string;
  count: number;
  /** True only on the synthesized remainder bucket. */
  aggregated: boolean;
}

/** One row of the usage leaderboard (top prompts by `usageCount`). */
export interface UsageTopEntry {
  promptId: string;
  title: string;
  promptType: PromptType;
  usageCount: number;
  /**
   * Uses per host-local day for the last 7 days, oldest first, zero-filled.
   * Shares the trend's host-local day basis.
   */
  recentDaily: number[];
}

/** One day of the usage trend; `day` is a local `YYYY-MM-DD` label. */
export interface UsageTrendPoint {
  day: string;
  count: number;
}

/** One recent edit entry, taken from the prompt revision history. */
export interface RecentEdit {
  promptId: string;
  title: string;
  /** Edit time as an ISO_8601 string. */
  editedAt: string;
  sourceAction: PromptRevisionSource;
}

/** Full payload returned by `dashboard.stats`. */
export interface DashboardStats {
  totals: DashboardTotals;
  typeDistribution: TypeDistributionEntry[];
  folderDistribution: FolderDistributionEntry[];
  tagDistribution: TagDistributionEntry[];
  usageTop: UsageTopEntry[];
  usageTrend: UsageTrendPoint[];
  recentEdits: RecentEdit[];
}
