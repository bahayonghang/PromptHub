import { useTranslation } from "react-i18next";
import { EmptyHint, Panel } from "../../../components/ui";
import { localDayLabel } from "../dates";
import type { RecentEdit } from "../types";

export interface RecentEditsProps {
  edits: RecentEdit[];
}

/**
 * Compact activity list for the right rail: the latest prompt revisions with
 * their provenance (`promptsView.history.sources.*` labels) and edit day in
 * mono. Days render host-locally (`localDayLabel`), the same basis as the
 * usage trend buckets. Read-only; the prompt overlay remains the editing
 * surface.
 */
export function RecentEdits({ edits }: RecentEditsProps) {
  const { t } = useTranslation();

  return (
    <Panel title={t("dashboardView.recentEdits.title")}>
      {edits.length === 0 ? (
        <EmptyHint>{t("dashboardView.recentEdits.empty")}</EmptyHint>
      ) : (
        <ul className="flex flex-col">
          {edits.map((edit) => (
            <li
              key={`${edit.promptId}:${edit.editedAt}`}
              className="flex items-center gap-2 border-b border-border py-1.5 last:border-0"
            >
              <span className="min-w-0 flex-1 truncate text-body text-foreground">
                {edit.title.trim() || t("promptsView.untitled")}
              </span>
              <span className="shrink-0 text-meta text-muted-foreground">
                {t(`promptsView.history.sources.${edit.sourceAction}`)}
              </span>
              <span className="shrink-0 font-mono text-meta tabular-nums text-muted-foreground-subtle">
                {localDayLabel(edit.editedAt)}
              </span>
            </li>
          ))}
        </ul>
      )}
    </Panel>
  );
}
