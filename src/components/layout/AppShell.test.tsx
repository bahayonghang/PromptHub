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
