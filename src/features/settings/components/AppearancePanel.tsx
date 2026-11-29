import { useEffect, useMemo, type CSSProperties, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import {
  ChevronDownIcon,
  ChevronUpIcon,
  DropletIcon,
  MonitorIcon,
  MoonIcon,
  PaletteIcon,
  PlusIcon,
  RowsIcon,
  SunIcon,
  TypeIcon,
  XIcon,
  ZoomInIcon,
  type LucideIcon,
} from "lucide-react";
import {
  ACCENT_COLORS,
  ACCENT_PALETTE,
  DENSITIES,
  FLAVOR_OVERRIDES,
  FONT_CATALOG,
  FONT_SCALES,
} from "../../../appearance";
import {
  CATPPUCCIN_DARK_VARIANTS,
  COLOR_MODES,
  MAX_INTERFACE_FONT_FAMILIES,
  THEME_FAMILIES,
  normalizeAppearancePreferences,
} from "../../../appearance/preferences";
import { useSettingsStore, type PreferenceKey, type PreferenceValue } from "../settingsStore";
import { PreferenceStatus } from "./PreferenceStatus";
import { SpecimenCard } from "./SpecimenCard";

import { Button, EmptyHint, IconButton, Select, Skeleton } from "../../../components/ui";
import { cn } from "../../../components/ui/cn";
import "./appearance.css";

const labelClass = "text-body font-medium text-foreground";
const selectClass =
  "w-full rounded-md border border-input bg-background px-3 py-2 text-body text-foreground outline-none disabled:cursor-not-allowed disabled:opacity-50";
const optionClass =
  "airy-choice rounded-md border px-3 py-2 text-body transition-colors duration-fast ease-out disabled:cursor-not-allowed disabled:opacity-50";

function Section({
  icon: Icon,
  label,
  hint,
  children,
}: {
  icon: LucideIcon;
  label: string;
  hint?: string;
  children: ReactNode;
}) {
  return (
    <section className="settings-group airy-well flex flex-col gap-2.5">
      <div className="flex flex-col gap-0.5">
        <h3 className={`flex items-center gap-2 ${labelClass}`}>
          <Icon className="h-4 w-4 shrink-0 text-muted-foreground" aria-hidden="true" />
          {label}
        </h3>
        {hint && <p className="pl-6 text-label text-muted-foreground">{hint}</p>}
      </div>
      {children}
    </section>
  );
}

const legacySwatches = {
  prompthub: ["PromptHub Light", "PromptHub Dark"],
  catppuccin: ["Latte", "Mocha"],
  claude: ["Claude Light", "Claude Dark"],
} as const;

export function AppearancePanel() {
  const { t } = useTranslation();
  const settings = useSettingsStore((state) => state.settings);
  const preferenceStatus = useSettingsStore((state) => state.preferenceStatus);
  const preferenceErrors = useSettingsStore((state) => state.preferenceErrors);
  const setPreference = useSettingsStore((state) => state.setPreference);
  const retryPreference = useSettingsStore((state) => state.retryPreference);
  const systemFonts = useSettingsStore((state) => state.systemFonts);
  const systemFontsStatus = useSettingsStore((state) => state.systemFontsStatus);
  const loadSystemFonts = useSettingsStore((state) => state.loadSystemFonts);
  const retrySystemFonts = useSettingsStore((state) => state.retrySystemFonts);
  const applied = normalizeAppearancePreferences(settings ?? {});
  const airyGlass = applied.themeFamily === "airy-glass";
  const fontStack = applied.interfaceFontStack;
  const availableFonts = useMemo(
    () => [...new Set([...FONT_CATALOG, ...systemFonts])],
    [systemFonts],
  );

  useEffect(() => {
    void loadSystemFonts();
  }, [loadSystemFonts]);

  const save = (key: PreferenceKey, value: PreferenceValue) => {
    void setPreference(key, value);
  };
  const status = (key: PreferenceKey) => (
    <PreferenceStatus
      status={preferenceStatus[key]}
      errorKey={preferenceErrors[key]}
      onRetry={() => void retryPreference(key)}
    />
  );
  const saving = (key: PreferenceKey) => preferenceStatus[key] === "saving";
  const updateFont = (index: number, family: string) => {
    const next = [...fontStack];
    next[index] = family;
    save("interfaceFontStack", next);
  };
  const moveFont = (index: number, direction: -1 | 1) => {
    const target = index + direction;
    if (target < 0 || target >= fontStack.length) return;
    const next = [...fontStack];
    [next[index], next[target]] = [next[target], next[index]];
    save("interfaceFontStack", next);
  };
  const removeFont = (index: number) => {
    if (fontStack.length === 1) return;
    save("interfaceFontStack", fontStack.filter((_, itemIndex) => itemIndex !== index));
  };
  const unusedFonts = availableFonts.filter(
    (family) => !fontStack.some((selected) => selected.toLocaleLowerCase() === family.toLocaleLowerCase()),
  );
  const nextUnusedFont = unusedFonts[0];

  return (
    <div className="flex flex-col gap-7">
      <Section
        icon={PaletteIcon}
        label={t("settingsView.appearance.themeFamily")}
        hint={t("settingsView.appearance.themeFamilyHint")}
      >
        <div
          className="appearance-families grid grid-cols-1 gap-2 sm:grid-cols-2"
          role="group"
          aria-label={t("settingsView.appearance.themeFamily")}
        >
          {THEME_FAMILIES.map((family) => {
            const selected = applied.themeFamily === family;
            return (
              <button
                key={family}
                type="button"
                aria-pressed={selected}
                disabled={saving("themeFamily")}
                onClick={() => save("themeFamily", family)}
                className={`appearance-family airy-choice flex min-h-14 items-center gap-3 rounded-md border px-3 py-2.5 text-left transition-colors duration-fast ease-out ${
                  selected
                    ? "border-primary bg-state-selected text-foreground"
                    : "border-input text-muted-foreground hover:bg-accent hover:text-foreground"
                }`}
              >
                <span className="flex shrink-0 overflow-hidden rounded-sm border border-border" aria-hidden="true">
                  {family === "airy-glass" ? (
                    <>
                      <span data-theme-family="airy-glass" className="sky-mode-swatch h-7 w-5" />
                      <span data-theme-family="airy-glass" className="sky-mode-swatch dark h-7 w-5" />
                    </>
                  ) : legacySwatches[family].map((flavor) => (
                    <span
                      key={flavor}
                      className="h-7 w-5"
                      style={{ backgroundColor: `hsl(${FLAVOR_OVERRIDES[flavor]["--background"]})` }}
                    />
                  ))}
                </span>
                <span className="min-w-0 break-words">
                  <span className="block text-body font-medium">
                    {t(`settingsView.appearance.familyOption.${family}`)}
                  </span>
                  <span className="block text-label text-muted-foreground">
                    {t(`settingsView.appearance.familyDescription.${family}`)}
                  </span>
                </span>
              </button>
            );
          })}
        </div>
        {status("themeFamily")}
      </Section>

      <Section icon={MonitorIcon} label={t("settingsView.appearance.colorMode")}>
        <div
          className="airy-segmented inline-flex w-fit max-w-full rounded-md border border-input bg-muted/40 p-1"
          role="group"
          aria-label={t("settingsView.appearance.colorMode")}
        >
          {COLOR_MODES.map((mode) => {
            const Icon = mode === "light" ? SunIcon : mode === "dark" ? MoonIcon : MonitorIcon;
            const selected = applied.theme === mode;
            return (
              <button
                key={mode}
                type="button"
                aria-pressed={selected}
                disabled={saving("theme")}
                onClick={() => save("theme", mode)}
                className={`inline-flex min-h-9 items-center gap-1.5 rounded-sm px-3 text-body transition-colors duration-fast ease-out ${
                  selected ? "bg-background font-medium text-foreground shadow-sm" : "text-muted-foreground hover:text-foreground"
                }`}
              >
                <Icon className="h-4 w-4" aria-hidden="true" />
                {t(`settingsView.general.themeMode.${mode}`)}
              </button>
            );
          })}
        </div>
        {status("theme")}
      </Section>

      {applied.themeFamily === "catppuccin" && (
        <Section icon={MoonIcon} label={t("settingsView.appearance.catppuccinDarkVariant")}>
          <Select
            value={applied.catppuccinDarkVariant}
            aria-label={t("settingsView.appearance.catppuccinDarkVariant")}
            disabled={saving("catppuccinDarkVariant")}
            onChange={(event) => save("catppuccinDarkVariant", event.target.value)}
            wrapperClassName={`${selectClass} max-w-sm`}
          >
            {CATPPUCCIN_DARK_VARIANTS.map((item) => (
              <option key={item} value={item}>
                {t(`settingsView.appearance.darkVariantOption.${item}`)}
              </option>
            ))}
          </Select>
          {status("catppuccinDarkVariant")}
        </Section>
      )}

      <Section
        icon={DropletIcon}
        label={t("settingsView.appearance.accentColor")}
        hint={airyGlass ? t("settingsView.appearance.skyPaletteHint") : undefined}
      >
        {/*
          The selected swatch is marked with an offset ring rather than a border
          drawn on the swatch itself: a border sits *on* the colour and all but
          disappears when the accent happens to be close to the foreground, while
          a ring separated by a background-coloured gap stays legible on any hue.
        */}
        {!airyGlass && (
          <div
            className="grid w-fit grid-cols-5 gap-2.5"
            role="group"
            aria-label={t("settingsView.appearance.accentColor")}
          >
            {ACCENT_COLORS.map((accent) => {
              const selected = applied.accentColor === accent;
              return (
                <button
                  key={accent}
                  type="button"
                  aria-pressed={selected}
                  aria-label={t(`settingsView.appearance.accentOption.${accent}`)}
                  title={t(`settingsView.appearance.accentOption.${accent}`)}
                  disabled={saving("accentColor")}
                  onClick={() => save("accentColor", accent)}
                  className={cn(
                    "appearance-accent-swatch h-control-md w-control-md rounded-full",
                    "transition-transform duration-base ease-spring",
                    "hover:scale-110",
                    "disabled:cursor-not-allowed disabled:opacity-50",
                    selected && "ring-2 ring-foreground ring-offset-2 ring-offset-background",
                  )}
                  style={{
                    "--swatch-light": `hsl(${ACCENT_PALETTE.light[accent]["--primary"]})`,
                    "--swatch-dark": `hsl(${ACCENT_PALETTE.dark[accent]["--primary"]})`,
                  } as CSSProperties}
                />
              );
            })}
          </div>
        )}
        {status("accentColor")}
      </Section>

      <Section
        icon={TypeIcon}
        label={t("settingsView.appearance.interfaceFonts")}
        hint={t("settingsView.appearance.interfaceFontsHint")}
      >
        <ol className="flex max-w-xl flex-col gap-2">
          {fontStack.map((font, index) => {
            const options = [font, ...unusedFonts];
            return (
              <li key={`${font}-${index}`} className="flex items-center gap-2">
                <label className="min-w-0 flex-1">
                  <span className="mb-1 block text-label text-muted-foreground">
                    {index === 0
                      ? t("settingsView.appearance.primaryFont")
                      : t("settingsView.appearance.fallbackFont", { index })}
                  </span>
                  <Select
                    value={font}
                    disabled={saving("interfaceFontStack")}
                    onChange={(event) => updateFont(index, event.target.value)}
                    wrapperClassName={selectClass}
                  >
                    {options.map((family) => (
                      <option key={family} value={family}>{family}</option>
                    ))}
                  </Select>
                </label>
                <div className="mt-5 flex items-center gap-0.5">
                  <IconButton
                    label={t("settingsView.appearance.moveFontUp")}
                    icon={<ChevronUpIcon className="h-4 w-4" aria-hidden="true" />}
                    disabled={index === 0 || saving("interfaceFontStack")}
                    onClick={() => moveFont(index, -1)}
                  />
                  <IconButton
                    label={t("settingsView.appearance.moveFontDown")}
                    icon={<ChevronDownIcon className="h-4 w-4" aria-hidden="true" />}
                    disabled={index === fontStack.length - 1 || saving("interfaceFontStack")}
                    onClick={() => moveFont(index, 1)}
                  />
                  <IconButton
                    label={t("settingsView.appearance.removeFont")}
                    icon={<XIcon className="h-4 w-4" aria-hidden="true" />}
                    disabled={fontStack.length === 1 || saving("interfaceFontStack")}
                    onClick={() => removeFont(index)}
                  />
                </div>
              </li>
            );
          })}
        </ol>
        <Button
          size="lg"
          disabled={fontStack.length >= MAX_INTERFACE_FONT_FAMILIES || nextUnusedFont == null || saving("interfaceFontStack")}
          onClick={() => nextUnusedFont && save("interfaceFontStack", [...fontStack, nextUnusedFont])}
        >
          <PlusIcon className="h-4 w-4" aria-hidden="true" />
          {t("settingsView.appearance.addFallback")}
        </Button>
        {systemFontsStatus === "loading" && (
          <div role="status" aria-label={t("settingsView.appearance.systemFontsLoading")}>
            <Skeleton className="h-4 w-40" />
          </div>
        )}
        {systemFontsStatus === "empty" && (
          <EmptyHint>{t("settingsView.appearance.systemFontsEmpty")}</EmptyHint>
        )}
        {systemFontsStatus === "error" && (
          <div role="alert" className="flex flex-wrap items-center gap-2 text-label text-destructive">
            <span>{t("settingsView.appearance.systemFontsError")}</span>
            <button type="button" onClick={() => void retrySystemFonts()} className="font-medium underline underline-offset-2">
              {t("settingsView.preferences.retry")}
            </button>
          </div>
        )}
        {status("interfaceFontStack")}
      </Section>

      <Section icon={ZoomInIcon} label={t("settingsView.appearance.fontScale")}>
        <div className="flex flex-wrap gap-2" role="group" aria-label={t("settingsView.appearance.fontScale")}>
          {FONT_SCALES.map((scale) => (
            <button key={scale} type="button" aria-pressed={applied.fontScale === scale} disabled={saving("fontScale")} onClick={() => save("fontScale", scale)} className={`${optionClass} ${applied.fontScale === scale ? "border-primary bg-state-selected text-foreground" : "border-input text-muted-foreground hover:bg-accent hover:text-foreground"}`}>
              {t(`settingsView.appearance.fontScaleOption.${scale}`)}
            </button>
          ))}
        </div>
        {status("fontScale")}
      </Section>

      <Section icon={RowsIcon} label={t("settingsView.appearance.density")}>
        <div className="flex flex-wrap gap-2" role="group" aria-label={t("settingsView.appearance.density")}>
          {DENSITIES.map((density) => (
            <button key={density} type="button" aria-pressed={applied.density === density} disabled={saving("density")} onClick={() => save("density", density)} className={`${optionClass} ${applied.density === density ? "border-primary bg-state-selected text-foreground" : "border-input text-muted-foreground hover:bg-accent hover:text-foreground"}`}>
              {t(`settingsView.appearance.densityOption.${density}`)}
            </button>
          ))}
        </div>
        {status("density")}
      </Section>

      <Section icon={PaletteIcon} label={t("settingsView.appearance.preview")}>
        <SpecimenCard airyGlass={airyGlass} />
      </Section>
    </div>
  );
}
