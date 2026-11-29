import { useEffect } from "react";
import { useTranslation } from "react-i18next";
import { ChartColumnIcon, RefreshCwIcon } from "lucide-react";
import { useAppStore } from "../../store/appStore";
import { useDashboardStore } from "./dashboardStore";
import { OTHER_BUCKET } from "./types";
import { StatStrip } from "./components/StatStrip";
import { UsageLeaderboard } from "./components/UsageLeaderboard";
import { TypeDistribution } from "./components/TypeDistribution";
import { DistributionBars, type DistributionRow } from "./components/DistributionBars";
import { TrendChart } from "./components/TrendChart";
import { RecentEdits } from "./components/RecentEdits";
import {
  Banner,
  Button,
  EmptyState,
  IconButton,
  Skeleton,
  tagSlot,
  type TagSlot,
} from "../../components/ui";

/**
 * Tag hue dots for the tag distribution. Written as complete literal class
 * names so Tailwind's scanner emits them (see `components/ui/tagColor.ts`).
 */
const TAG_DOTS: Record<TagSlot, string> = {
  1: "bg-tag-1",
  2: "bg-tag-2",
  3: "bg-tag-3",
  4: "bg-tag-4",
  5: "bg-tag-5",
  6: "bg-tag-6",
  7: "bg-tag-7",
  8: "bg-tag-8",
};

/**
 * Dashboard view (task 09-10-dashboard-stats; Direction contract
 * `leaderboard-desk`): the stat strip on top, the usage leaderboard as the
 * main table on the left, type/folder/tag distributions plus recent edits in
 * the right rail, and the 30-day usage trend along the bottom.
 *
 * Data is fetched on view activation — the shell mounts only the active view,
 * so mount is activation — and via the header refresh button. This is the
 * explicit-refresh pattern (`promptStore.refreshCounts`); there is no
 * data-change event bus.
 */
export function DashboardView() {
  const { t } = useTranslation();
  const stats = useDashboardStore((s) => s.stats);
  const loading = useDashboardStore((s) => s.loading);
  const error = useDashboardStore((s) => s.error);
  const fetchStats = useDashboardStore((s) => s.fetchStats);
  const setActiveView = useAppStore((s) => s.setActiveView);

  useEffect(() => {
    void fetchStats();
  }, [fetchStats]);

  const folderRows: DistributionRow[] = (stats?.folderDistribution ?? []).map(
    (entry, index) => ({
      key: entry.folderId ?? `other-${index}`,
      label:
        entry.folderId == null && entry.name === OTHER_BUCKET
          ? t("dashboardView.distribution.other")
          : entry.name,
      count: entry.count,
    }),
  );
  const tagRows: DistributionRow[] = (stats?.tagDistribution ?? []).map((entry, index) => {
    // Discriminate the synthesized remainder bucket on `aggregated`: a real
    // user tag may itself be named "other" and keeps its literal label + hue.
    const isOther = entry.aggregated;
    return {
      key: isOther ? `other-${index}` : entry.tag,
      label: isOther ? t("dashboardView.distribution.other") : entry.tag,
      count: entry.count,
      dotClass: isOther ? undefined : TAG_DOTS[tagSlot(entry.tag)],
    };
  });

  return (
    <div className="dashboard-workspace flex h-full min-h-0 w-full flex-col overflow-hidden">
      <header className="flex h-control-lg shrink-0 items-center justify-between gap-2 border-b border-border px-4">
        <h1 id="dashboard-heading" className="truncate text-title">{t("dashboardView.title")}</h1>
        <IconButton
          label={t("dashboardView.refresh")}
          icon={<RefreshCwIcon className="h-4 w-4" aria-hidden="true" />}
          disabled={loading}
          onClick={() => void fetchStats()}
        />
      </header>
      {error != null && (
        <Banner
          tone="danger"
          action={
            <Button size="sm" variant="secondary" onClick={() => void fetchStats()}>
              {t("dashboardView.retry")}
            </Button>
          }
        >
          {error}
        </Banner>
      )}
      {stats == null ? (
        loading ? (
          <DashboardSkeleton />
        ) : null
      ) : stats.totals.prompts === 0 ? (
        <EmptyState
          icon={<ChartColumnIcon className="h-5 w-5" aria-hidden="true" />}
          title={t("dashboardView.empty.title")}
          description={t("dashboardView.empty.description")}
          action={
            <Button size="sm" onClick={() => setActiveView("prompts")}>
              {t("dashboardView.empty.action")}
            </Button>
          }
        />
      ) : (
        <div
          role="region"
          aria-labelledby="dashboard-heading"
          tabIndex={0}
          className="dashboard-scroll min-h-0 flex-1 overflow-y-auto"
        >
          <StatStrip totals={stats.totals} />
          <div className="dashboard-workspace__grid grid grid-cols-1 gap-3 p-3">
            <UsageLeaderboard entries={stats.usageTop} />
            <div className="flex min-w-0 flex-col gap-3">
              <TypeDistribution entries={stats.typeDistribution} />
              <DistributionBars
                title={t("dashboardView.distribution.folders")}
                rows={folderRows}
              />
              <DistributionBars title={t("dashboardView.distribution.tags")} rows={tagRows} />
              <RecentEdits edits={stats.recentEdits} />
            </div>
          </div>
          <div className="px-3 pb-3">
            <TrendChart points={stats.usageTrend} />
          </div>
        </div>
      )}
    </div>
  );
}

/** First-load placeholder mirroring the loaded layout, region for region. */
function DashboardSkeleton() {
  const { t } = useTranslation();
  return (
    <div
      role="status"
      aria-label={t("dashboardView.loading")}
      className="flex min-h-0 flex-1 flex-col"
    >
      <div className="flex h-[38px] shrink-0 items-center gap-8 border-b border-border px-4">
        <Skeleton className="h-3 w-24" />
        <Skeleton className="h-3 w-20" />
        <Skeleton className="h-3 w-20" />
        <Skeleton className="h-3 w-24" />
      </div>
      <div className="dashboard-workspace__grid grid grid-cols-1 gap-3 p-3">
        <Skeleton className="h-72 w-full" />
        <div className="flex min-w-0 flex-col gap-3">
          <Skeleton className="h-24 w-full" />
          <Skeleton className="h-40 w-full" />
          <Skeleton className="h-40 w-full" />
          <Skeleton className="h-48 w-full" />
        </div>
      </div>
      <div className="px-3 pb-3">
        <Skeleton className="h-32 w-full" />
      </div>
    </div>
  );
}
