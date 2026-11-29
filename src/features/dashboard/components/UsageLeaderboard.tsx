import { useTranslation } from "react-i18next";
import { FileTextIcon, ImageIcon, VideoIcon, type LucideIcon } from "lucide-react";
import { EmptyHint, Panel, Tag } from "../../../components/ui";
import type { UsageTopEntry } from "../types";
import type { PromptType } from "../../prompts/types";

export interface UsageLeaderboardProps {
  entries: UsageTopEntry[];
}

const TYPE_ICONS: Record<PromptType, LucideIcon> = {
  text: FileTextIcon,
  image: ImageIcon,
  video: VideoIcon,
};

/** Localized base-type label; same mapping as `libraryItem.typeLabel`. */
function typeLabel(kind: PromptType, t: (key: string) => string): string {
  if (kind === "image") return t("promptsView.editor.typeImage");
  if (kind === "video") return t("promptsView.editor.typeVideo");
  return t("promptsView.editor.typeText");
}

// Micro-sparkline geometry (hand-rolled, no chart library). Seven day slots,
// one 1px baseline; strokes use `vectorEffect="non-scaling-stroke"` like the
// TrendChart so the non-uniform viewBox stretch cannot thicken them.
const SPARK_W = 28;
const SPARK_H = 12;
const SPARK_BASE = SPARK_H - 1;
const SPARK_DAYS = 7;

function sparkPoints(daily: number[]): string {
  const max = daily.reduce((top, count) => Math.max(top, count), 0);
  const slot = SPARK_W / SPARK_DAYS;
  return daily
    .map((count, index) => {
      const x = index * slot + slot / 2;
      // An all-zero series flattens onto the baseline: no uses this week is
      // real data, never a fabricated shape.
      const y = max > 0 ? SPARK_BASE - (count / max) * (SPARK_BASE - 2) : SPARK_BASE;
      return `${x},${y}`;
    })
    .join(" ");
}

/** Per-row 7-day usage shape (Direction contract, FIRST VIEWPORT). */
function WeekSparkline({ title, daily }: { title: string; daily: number[] }) {
  const { t } = useTranslation();
  const total = daily.reduce((sum, count) => sum + count, 0);

  return (
    <svg
      role="img"
      aria-label={t("dashboardView.leaderboard.weekAria", { title, count: total })}
      viewBox={`0 0 ${SPARK_W} ${SPARK_H}`}
      preserveAspectRatio="none"
      className="dashboard-spark h-4 w-16 text-primary/70"
    >
      <line
        x1={0}
        x2={SPARK_W}
        y1={SPARK_BASE + 0.5}
        y2={SPARK_BASE + 0.5}
        stroke="currentColor"
        strokeWidth={1}
        vectorEffect="non-scaling-stroke"
        className="text-border"
      />
      <polyline
        points={sparkPoints(daily)}
        fill="none"
        stroke="currentColor"
        strokeWidth={1}
        strokeLinejoin="round"
        strokeLinecap="round"
        vectorEffect="non-scaling-stroke"
      />
    </svg>
  );
}

/**
 * The Dashboard's main table (Direction contract, THESIS): the usage
 * leaderboard answers "which prompts are actually being used" at first glance.
 * Each row pairs the 7-day sparkline and an inline CSS magnitude bar (the
 * `UsageBar` recipe, widened for a mono count readout) with the prompt's
 * title and type chip.
 */
export function UsageLeaderboard({ entries }: UsageLeaderboardProps) {
  const { t } = useTranslation();
  const max = entries.reduce((top, entry) => Math.max(top, entry.usageCount), 0);

  return (
    <Panel title={t("dashboardView.leaderboard.title")} flush className="dashboard-leaderboard min-w-0">
      {entries.length === 0 ? (
        <EmptyHint className="p-3">{t("dashboardView.leaderboard.empty")}</EmptyHint>
      ) : (
        <table className="w-full table-fixed">
          <thead>
            <tr className="border-b border-border text-left">
              <th scope="col" className="w-10 px-3 py-1.5 text-meta font-medium text-muted-foreground-subtle">
                {t("dashboardView.leaderboard.rank")}
              </th>
              <th scope="col" className="px-2 py-1.5 text-meta font-medium text-muted-foreground-subtle">
                {t("dashboardView.leaderboard.prompt")}
              </th>
              <th scope="col" className="w-24 px-2 py-1.5 text-meta font-medium text-muted-foreground-subtle">
                {t("dashboardView.leaderboard.type")}
              </th>
              <th scope="col" className="w-20 px-2 py-1.5 text-meta font-medium text-muted-foreground-subtle">
                {t("dashboardView.leaderboard.week")}
              </th>
              <th scope="col" className="dashboard-usage-column w-2/5 px-3 py-1.5 text-meta font-medium text-muted-foreground-subtle">
                {t("dashboardView.leaderboard.usage")}
              </th>
            </tr>
          </thead>
          <tbody>
            {entries.map((entry, index) => {
              const pct =
                max > 0 ? Math.max(0, Math.min(100, Math.round((entry.usageCount / max) * 100))) : 0;
              const TypeIcon = TYPE_ICONS[entry.promptType];
              const title = entry.title.trim() || t("promptsView.untitled");
              return (
                <tr key={entry.promptId} className="border-b border-border last:border-0">
                  <td className="px-3 py-2 font-mono text-meta tabular-nums text-muted-foreground-subtle">
                    {index + 1}
                  </td>
                  <td title={title} className="max-w-0 truncate px-2 py-2 text-body text-foreground">
                    {title}
                  </td>
                  <td className="px-2 py-2">
                    <Tag
                      plain
                      name={typeLabel(entry.promptType, t)}
                      icon={<TypeIcon className="h-3 w-3 shrink-0" aria-hidden="true" />}
                    />
                  </td>
                  <td className="px-2 py-2">
                    <WeekSparkline title={title} daily={entry.recentDaily} />
                  </td>
                  <td className="px-3 py-2">
                    <div className="flex items-center gap-2">
                      <div
                        aria-hidden="true"
                        className="h-1 min-w-[1.75rem] flex-1 overflow-hidden rounded-full bg-surface-inset"
                      >
                        <div
                          className="h-full rounded-full bg-primary/70"
                          style={{ width: `${pct}%` }}
                        />
                      </div>
                      <span className="w-10 shrink-0 text-right font-mono text-body tabular-nums text-foreground">
                        {entry.usageCount}
                      </span>
                    </div>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      )}
    </Panel>
  );
}
