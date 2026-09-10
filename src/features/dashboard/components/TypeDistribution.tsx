import { useTranslation } from "react-i18next";
import { cn } from "../../../components/ui/cn";
import { EmptyHint, Panel } from "../../../components/ui";
import type { TypeDistributionEntry } from "../types";
import type { PromptType } from "../../prompts/types";

export interface TypeDistributionProps {
  entries: TypeDistributionEntry[];
}

/** One fill per base type, reused by the legend dots. Token classes only. */
const SEGMENT_FILLS: Record<PromptType, string> = {
  text: "bg-primary/70",
  image: "bg-accent-alt/70",
  video: "bg-warning/70",
};

const LEGEND_DOTS: Record<PromptType, string> = {
  text: "bg-primary",
  image: "bg-accent-alt",
  video: "bg-warning",
};

function typeLabel(kind: PromptType, t: (key: string) => string): string {
  if (kind === "image") return t("promptsView.editor.typeImage");
  if (kind === "video") return t("promptsView.editor.typeVideo");
  return t("promptsView.editor.typeText");
}

/**
 * Prompt-type share as a single segmented bar with a legend (Direction
 * contract, right rail). The bar is decorative; the legend carries the same
 * values as text, so color is never the only signal.
 */
export function TypeDistribution({ entries }: TypeDistributionProps) {
  const { t } = useTranslation();
  const total = entries.reduce((sum, entry) => sum + entry.count, 0);

  return (
    <Panel title={t("dashboardView.distribution.types")}>
      {entries.length === 0 || total === 0 ? (
        <EmptyHint>{t("dashboardView.distribution.empty")}</EmptyHint>
      ) : (
        <>
          <div
            aria-hidden="true"
            className="flex h-1.5 w-full overflow-hidden rounded-full bg-surface-inset"
          >
            {entries.map((entry) => (
              <div
                key={entry.promptType}
                className={cn("h-full", SEGMENT_FILLS[entry.promptType])}
                style={{ width: `${(entry.count / total) * 100}%` }}
              />
            ))}
          </div>
          <ul className="mt-2 flex flex-col gap-1">
            {entries.map((entry) => (
              <li key={entry.promptType} className="flex items-center gap-2">
                <span
                  aria-hidden="true"
                  className={cn("h-1.5 w-1.5 shrink-0 rounded-full", LEGEND_DOTS[entry.promptType])}
                />
                <span className="min-w-0 flex-1 truncate text-label text-muted-foreground">
                  {typeLabel(entry.promptType, t)}
                </span>
                <span className="shrink-0 font-mono text-meta tabular-nums text-muted-foreground-subtle">
                  {entry.count}
                </span>
              </li>
            ))}
          </ul>
        </>
      )}
    </Panel>
  );
}
