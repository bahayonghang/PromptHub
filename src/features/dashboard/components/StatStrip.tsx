import { useTranslation } from "react-i18next";
import { cn } from "../../../components/ui/cn";
import type { DashboardTotals } from "../types";

export interface StatStripProps {
  totals: DashboardTotals;
}

/**
 * The compact readout strip at the top of the Dashboard (Direction contract,
 * FIRST VIEWPORT): prompts, favorites, versions, and total usage as hairline-
 * separated label/value pairs with tabular mono figures. A readout, not a
 * metric card wall — no cards, no deltas, no decoration.
 */
export function StatStrip({ totals }: StatStripProps) {
  const { t } = useTranslation();

  const items: { key: string; label: string; value: number }[] = [
    { key: "prompts", label: t("dashboardView.stats.prompts"), value: totals.prompts },
    { key: "favorites", label: t("dashboardView.stats.favorites"), value: totals.favorites },
    { key: "versions", label: t("dashboardView.stats.versions"), value: totals.versions },
    { key: "totalUsage", label: t("dashboardView.stats.totalUsage"), value: totals.totalUsage },
  ];

  return (
    <section
      aria-label={t("dashboardView.title")}
      className="flex h-[38px] shrink-0 items-stretch overflow-x-auto border-b border-border"
    >
      {items.map((item, index) => (
        <div
          key={item.key}
          className={cn(
            "flex items-center gap-2 px-4",
            index > 0 && "border-l border-border",
          )}
        >
          <span className="whitespace-nowrap text-meta text-muted-foreground-subtle">
            {item.label}
          </span>
          <span className="font-mono text-body tabular-nums text-foreground">
            {item.value}
          </span>
        </div>
      ))}
    </section>
  );
}
