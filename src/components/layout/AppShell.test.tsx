// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import i18n, { ensureBundle } from "../../runtime/i18n";
import { AppShell } from "./AppShell";
import App from "../../App";
import { useAppStore } from "../../store/appStore";
import { useSystemStore } from "../../features/system/systemStore";
import { DEFAULT_FILTERS, usePromptStore } from "../../features/prompts/promptStore";
import { useDashboardStore } from "../../features/dashboard/dashboardStore";
// @ts-expect-error - Node file APIs are available in Vitest.
import { readFileSync } from "node:fs";

const initialApp = useAppStore.getState();
const initialPrompts = usePromptStore.getState();
const initialDashboard = useDashboardStore.getState();
const initializeSystem = useSystemStore.getState().initialize;

beforeEach(async () => {
  await ensureBundle("en");
  await i18n.changeLanguage("en");
  useSystemStore.setState({ initialize: () => () => {} });
  usePromptStore.setState({ load: vi.fn(async () => {}) });
  useDashboardStore.setState({ fetchStats: vi.fn(async () => {}) });
});

afterEach(() => {
  cleanup();
  useAppStore.setState(initialApp, true);
  usePromptStore.setState(initialPrompts, true);
  useDashboardStore.setState(initialDashboard, true);
  useSystemStore.setState({ initialize: initializeSystem });
});

describe("AppShell view composition (task 09-10-dashboard-stats)", () => {
  it("allows press motion for pointer input and clears it before a keyboard activation", () => {
    useAppStore.setState({ initialize: async () => () => {} });
    render(<App />);
    const nav = screen.getByRole("navigation", { name: "Primary navigation" });
    const button = within(nav).getByRole("button", { name: "Prompts" });
    fireEvent.pointerDown(button);
    expect(document.documentElement.hasAttribute("data-pointer-input")).toBe(true);
    fireEvent.keyDown(button, { key: " " });
    expect(document.documentElement.hasAttribute("data-pointer-input")).toBe(false);
  });

  it("mounts the prompt library rail only on the prompts view", () => {
    useAppStore.setState({ activeView: "prompts" });
    render(<AppShell />);
    expect(screen.getByRole("navigation", { name: "Prompt library" })).toBeTruthy();

    cleanup();
    useAppStore.setState({ activeView: "dashboard" });
    render(<AppShell />);
    // The rail's saved-view highlight must not stay lit on the Dashboard.
    expect(screen.queryByRole("navigation", { name: "Prompt library" })).toBeNull();
  });

  it("marks the active primary-nav entry and switches views", () => {
    useAppStore.setState({ activeView: "prompts" });
    render(<AppShell />);
    const primaryNav = screen.getByRole("navigation", { name: "Primary navigation" });

    fireEvent.click(within(primaryNav).getByRole("button", { name: "Dashboard" }));

    expect(useAppStore.getState().activeView).toBe("dashboard");
    expect(
      within(primaryNav).getByRole("button", { name: "Dashboard" }).getAttribute("aria-current"),
    ).toBe("page");
    expect(
      within(primaryNav).getByRole("button", { name: "Prompts" }).getAttribute("aria-current"),
    ).toBeNull();
  });

  it("keeps the prompt selection state when leaving prompts and returning", () => {
    useAppStore.setState({ activeView: "prompts" });
    usePromptStore.setState({
      activeView: "favorites",
      filters: { ...DEFAULT_FILTERS, folderId: "f1", tags: ["writing"] },
    });
    render(<AppShell />);
    const primaryNav = screen.getByRole("navigation", { name: "Primary navigation" });

    fireEvent.click(within(primaryNav).getByRole("button", { name: "Dashboard" }));
    expect(screen.queryByRole("navigation", { name: "Prompt library" })).toBeNull();

    fireEvent.click(within(primaryNav).getByRole("button", { name: "Prompts" }));
    expect(screen.getByRole("navigation", { name: "Prompt library" })).toBeTruthy();

    const state = usePromptStore.getState();
    expect(state.activeView).toBe("favorites");
    expect(state.filters.folderId).toBe("f1");
    expect(state.filters.tags).toEqual(["writing"]);
  });
});

describe("Airy Glass shell", () => {
  let style: HTMLStyleElement;
  beforeEach(() => {
    style = document.createElement("style");
    style.textContent = readFileSync("src/components/layout/shell.css", "utf8")
      + readFileSync("src/styles/airy-controls.css", "utf8");
    document.head.append(style);
    document.documentElement.dataset.themeFamily = "airy-glass";
  });

  afterEach(() => {
    style.remove();
    delete document.documentElement.dataset.themeFamily;
  });

  it("floats the navigation and workspace on the field and restores edge-to-edge legacy layout", () => {
    const { container } = render(<AppShell />);
    const sidebar = screen.getByRole("complementary");
    const main = screen.getByRole("main");
    const sheets = container.querySelectorAll(".airy-field .airy-sheet");
    expect(sheets).toHaveLength(2);
    expect(sheets[0]).toBe(sidebar);
    expect(main.closest(".airy-sheet")).toBe(sheets[1]);
    expect(sheets[1].parentElement).toBe(sidebar.parentElement);

    const row = sidebar.parentElement!;
    expect(getComputedStyle(row).gap).toBe("16px");
    expect(getComputedStyle(row).paddingLeft).toBe("16px");
    expect(getComputedStyle(row).paddingRight).toBe("16px");
    expect(getComputedStyle(row).paddingBottom).toBe("16px");
    for (const family of ["prompthub", "catppuccin", "claude"]) {
      document.documentElement.dataset.themeFamily = family;
      expect(getComputedStyle(row).gap).not.toBe("16px");
      expect(getComputedStyle(row).paddingLeft).not.toBe("16px");
      expect(screen.getByRole("main")).toBe(main);
    }
  });

  it("keeps current navigation in blue pills in both the sidebar and the collapsed rail", () => {
    useAppStore.setState({ activeView: "prompts", sidebarCollapsed: false });
    usePromptStore.setState({ activeView: "favorites" });
    render(<AppShell />);
    const sidebar = within(screen.getByRole("complementary"));
    const primary = sidebar.getByRole("button", { name: "Prompts" });
    const favorites = () => sidebar.getByRole("button", { name: /Favorites/ });
    for (const current of [primary, favorites()]) {
      expect(getComputedStyle(current).backgroundColor).toContain("--airy-input-wash");
      expect(getComputedStyle(current).color).toBe("var(--airy-input)");
    }
    expect(getComputedStyle(sidebar.getByRole("button", { name: "Dashboard" })).color)
      .not.toBe("var(--airy-input)");

    fireEvent.click(sidebar.getByRole("button", { name: "Collapse sidebar" }));
    const railSelection = sidebar.getByRole("button", { name: "Favorites" });
    expect(railSelection.getAttribute("aria-current")).toBe("true");
    expect(getComputedStyle(railSelection).backgroundColor).toContain("--airy-input-wash");
    fireEvent.click(sidebar.getByRole("button", { name: "Expand sidebar" }));
    expect(getComputedStyle(favorites()).color).toBe("var(--airy-input)");

    document.documentElement.dataset.themeFamily = "prompthub";
    expect(getComputedStyle(primary).backgroundColor).not.toContain("--airy-input-wash");
  });

  it("uses foreground for the title on the field and Sky for selected tag labels and counts", () => {
    useAppStore.setState({ activeView: "prompts", sidebarCollapsed: false });
    usePromptStore.setState({
      tags: ["writing", "coding"],
      filters: { ...DEFAULT_FILTERS, tags: ["writing"] },
      libraryCounts: { views: {}, folders: {}, tags: { writing: 3, coding: 1 } },
    });
    const { container } = render(<AppShell />);
    const title = container.querySelector("span[data-tauri-drag-region]")!;
    expect(getComputedStyle(title).color).toBe("hsl(var(--foreground))");
    const toolbar = within(screen.getByRole("toolbar", { name: "Tags" }));
    for (const [name, count, selected] of [["writing", "3", true], ["coding", "1", false]] as const) {
      const chip = toolbar.getByRole("button", { name: new RegExp(name) });
      const expected = selected ? "var(--airy-input)" : "hsl(var(--foreground))";
      expect(getComputedStyle(within(chip).getByText(name)).color).toBe(expected);
      expect(getComputedStyle(within(chip).getByText(count)).color).toBe(expected);
    }
  });
});
