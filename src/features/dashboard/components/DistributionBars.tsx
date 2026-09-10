import { useTranslation } from "react-i18next";
import { EmptyHint, Panel, UsageBar } from "../../../components/ui";

/** One normalized distribution row: a label, a count, and an optional hue dot. */
export interface DistributionRow {
  key: string;
  label: string;
  count: number;
  /** Literal Tailwind dot class (e.g. a `bg-tag-*` slot); absent when neutral. */
  dotClass?: string;
}

export interface DistributionBarsProps {
  title: string;
  rows: DistributionRow[];
}

/**
 * Top-N distribution as horizontal magnitude bars (Direction contract, right
 * rail): label, the shared `UsageBar` recipe, and its tabular count. One
 * component serves both the folder and the tag breakdowns; callers normalize
 * the wire entries into {@link DistributionRow}s.
 */
export function DistributionBars({ title, rows }: DistributionBarsProps) {
  const { t } = useTranslation();
  const max = rows.reduce((top, row) => Math.max(top, row.count), 0);

  return (
    <Panel title={title}>
      {rows.length === 0 ? (
        <EmptyHint>{t("dashboardView.distribution.empty")}</EmptyHint>
      ) : (
        <ul className="flex flex-col gap-1.5">
          {rows.map((row) => (
            <li key={row.key} className="flex items-center gap-2">
              {row.dotClass != null && (
                <span
                  aria-hidden="true"
                  className={`h-1.5 w-1.5 shrink-0 rounded-full ${row.dotClass}`}
                />
              )}
              <span className="w-24 min-w-0 shrink-0 truncate text-label text-muted-foreground">
                {row.label}
              </span>
              <UsageBar
                value={row.count}
                max={max}
                label={`${row.label}: ${row.count}`}
                className="min-w-0 flex-1"
              />
            </li>
          ))}
        </ul>
      )}
    </Panel>
  );
}
