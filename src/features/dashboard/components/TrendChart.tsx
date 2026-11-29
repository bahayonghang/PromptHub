import { useTranslation } from "react-i18next";
import { InfoIcon } from "lucide-react";
import { Panel } from "../../../components/ui";
import type { UsageTrendPoint } from "../types";

export interface TrendChartProps {
  points: UsageTrendPoint[];
}

// Hand-rolled SVG geometry (no chart library, per the Direction contract).
const VIEW_W = 600;
const VIEW_H = 96;
const BASE_Y = 90;
const TOP = 4;

/**
 * 30-day usage trend as a mini bar chart (Direction contract, bottom strip):
 * hand-drawn SVG bars over a 1px baseline, with the peak readout in the panel
 * header and the first/last day labels under the axis.
 *
 * Cold start: the event table only counts from the current app version, so an
 * all-zero series renders a hint strip instead of a misleadingly empty chart.
 */
export function TrendChart({ points }: TrendChartProps) {
  const { t } = useTranslation();
  const max = points.reduce((top, point) => Math.max(top, point.count), 0);

  return (
    <Panel
      title={t("dashboardView.trend.title")}
      actions={
        max > 0 ? (
          <span className="font-mono text-meta tabular-nums text-muted-foreground-subtle">
            {t("dashboardView.trend.peak", { count: max })}
          </span>
        ) : undefined
      }
    >
      {max === 0 ? (
        <p className="flex items-center gap-2 rounded-md border border-dashed border-border px-3 py-2 text-label text-muted-foreground">
          <InfoIcon className="h-3.5 w-3.5 shrink-0" aria-hidden="true" />
          {t("dashboardView.trend.coldStart")}
        </p>
      ) : (
        <div>
          <svg
            role="img"
            aria-label={t("dashboardView.trend.ariaLabel")}
            viewBox={`0 0 ${VIEW_W} ${VIEW_H}`}
            preserveAspectRatio="none"
            className="dashboard-trend h-24 w-full text-primary/70"
          >
            <line
              x1={0}
              x2={VIEW_W}
              y1={BASE_Y + 0.5}
              y2={BASE_Y + 0.5}
              stroke="currentColor"
              strokeWidth={1}
              vectorEffect="non-scaling-stroke"
              className="text-border"
            />
            {points.map((point, index) => {
              const slot = VIEW_W / points.length;
              const barW = Math.max(2, Math.floor(slot * 0.6));
              const x = index * slot + (slot - barW) / 2;
              const h =
                point.count > 0
                  ? Math.max(2, Math.round((point.count / max) * (BASE_Y - TOP)))
                  : 0;
              return (
                <rect
                  key={point.day}
                  x={x}
                  y={BASE_Y - h}
                  width={barW}
                  height={h}
                  fill="currentColor"
                />
              );
            })}
          </svg>
          <div className="mt-1 flex justify-between font-mono text-micro text-muted-foreground-subtle">
            <span>{points[0]?.day.slice(5)}</span>
            <span>{points[points.length - 1]?.day.slice(5)}</span>
          </div>
        </div>
      )}
    </Panel>
  );
}
