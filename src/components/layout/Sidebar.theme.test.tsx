// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { applyAppearancePreferences, getPreferenceAppearanceController } from "../../appearance/preferences";
import { DEFAULT_BOOTSTRAP_SETTINGS } from "../../bootstrap";
import { useSettingsStore } from "../../features/settings/settingsStore";
import type { Settings } from "../../features/settings/types";
import i18n, { ensureBundle } from "../../runtime/i18n";
import { Sidebar } from "./Sidebar";

const initial = useSettingsStore.getState();

beforeEach(async () => {
  await ensureBundle("en");
  await i18n.changeLanguage("en");
});

afterEach(() => {
  cleanup();
  getPreferenceAppearanceController().dispose();
  useSettingsStore.setState(initial, true);
  vi.unstubAllGlobals();
});

function openSidebar(settings: Settings, initiallyDark: boolean) {
  const media = Object.assign(new EventTarget(), { matches: initiallyDark });
  vi.stubGlobal("matchMedia", () => media);
  applyAppearancePreferences(settings, "en");
  useSettingsStore.setState({
    settings,
    api: { ...initial.api, updateSettings: async (patch) => ({ ...settings, ...patch }) },
  });
  render(<Sidebar />);
  return (dark: boolean) => act(() => {
    media.matches = dark;
    media.dispatchEvent(Object.assign(new Event("change"), { matches: dark }));
  });
}

it("offers the opposite mode after a live OS change and keeps the explicit choice", async () => {
  const changeSystemMode = openSidebar(DEFAULT_BOOTSTRAP_SETTINGS, false);
  expect(screen.getByRole("button", { name: "Switch to dark mode" })).toBeTruthy();
  changeSystemMode(true);
  expect(document.documentElement.classList.contains("dark")).toBe(true);
  fireEvent.click(screen.getByRole("button", { name: "Switch to light mode" }));
  await waitFor(() => expect(useSettingsStore.getState().preferenceStatus.theme).toBe("saved"));
  changeSystemMode(false);
  changeSystemMode(true);
  expect(document.documentElement.classList.contains("dark")).toBe(false);
  expect(screen.getByRole("button", { name: "Switch to dark mode" })).toBeTruthy();
});

it("uses the painted legacy flavor when its saved mode differs", async () => {
  openSidebar({ ...DEFAULT_BOOTSTRAP_SETTINGS, theme: "dark", flavor: "Latte" }, true);
  expect(document.documentElement.classList.contains("dark")).toBe(false);
  fireEvent.click(screen.getByRole("button", { name: "Switch to dark mode" }));
  await waitFor(() => expect(document.documentElement.dataset.themeVariant).toBe("Mocha"));
});
