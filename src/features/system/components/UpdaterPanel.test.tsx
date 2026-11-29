// @vitest-environment jsdom
import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, it } from "vitest";
import i18n, { ensureBundle } from "../../../runtime/i18n";
import { useSystemStore } from "../systemStore";
import { UpdaterPanel } from "./UpdaterPanel";

beforeEach(async () => {
  await ensureBundle("en");
  await i18n.changeLanguage("en");
});

afterEach(() => {
  cleanup();
  useSystemStore.setState(useSystemStore.getInitialState(), true);
});

it.each([
  { total: 200, percent: "25", status: "25%" },
  { total: null, percent: null, status: "50 B" },
])("exposes download progress and a status when the total is $total", ({ total, percent, status }) => {
  useSystemStore.setState({ updaterPhase: "downloading", downloaded: 50, total });
  render(<UpdaterPanel />);
  const progress = screen.getByRole("progressbar", { name: i18n.t("systemView.updater.downloading") });
  expect(progress.getAttribute("aria-valuenow")).toBe(percent);
  expect(screen.getByRole("status").textContent).toContain(status);
});
