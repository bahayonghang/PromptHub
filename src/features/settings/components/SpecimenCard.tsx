import { useTranslation } from "react-i18next";
import { SparklesIcon } from "lucide-react";
import { Button } from "../../../components/ui";
import { cn } from "../../../components/ui/cn";
import "./appearance.css";

/** The specimen inherits the live document palette, fonts and density (Req 8). */
export function SpecimenCard({ airyGlass }: { airyGlass: boolean }) {
  const { t } = useTranslation();

  return (
    <div
      data-testid="specimen-card"
      className={cn(
        "density-gap flex flex-col text-card-foreground",
        airyGlass ? "sky-specimen" : "density-p rounded-md border border-border bg-card",
      )}
    >
      <p data-testid="specimen-display" className="text-lg font-semibold text-foreground">
        {t("settingsView.appearance.specimenDisplay")}
      </p>
      <div className={airyGlass ? "airy-well density-p flex flex-col gap-1" : "contents"}>
        <p data-testid="specimen-body" className="text-body text-muted-foreground">
          {t("settingsView.appearance.specimenBody")}
        </p>
        <p className="text-body text-muted-foreground">
          {t("settingsView.appearance.specimenMultilingual")}
        </p>
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <Button
          variant="primary"
          size="lg"
          data-testid="specimen-action"
          leadingIcon={<SparklesIcon className="h-4 w-4" aria-hidden="true" />}
        >
          {t("settingsView.appearance.specimenAction")}
        </Button>
        {airyGlass && (
          <p className="airy-well airy-well--output px-3 py-2 text-body font-medium text-accent-alt">
            {t("settingsView.appearance.specimenOutput")}
          </p>
        )}
      </div>
    </div>
  );
}
