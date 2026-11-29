// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import i18n, { ensureBundle } from "../../runtime/i18n";
import { useAppStore } from "../../store/appStore";
import { useDashboardStore } from "./dashboardStore";
import { localDayLabel } from "./dates";
import type { DashboardStats } from "./types";
import { DashboardView } from "./DashboardView";

const initialDashboard = useDashboardStore.getState();
const initialApp = useAppStore.getState();

function makeStats(partial: Partial<DashboardStats> = {}): DashboardStats {
  return {
    totals: { prompts: 12, favorites: 3, versions: 40, totalUsage: 128 },
    typeDistribution: [
      { promptType: "text", count: 9 },
      { promptType: "image", count: 3 },
    ],
    folderDistribution: [
      { folderId: "f1", name: "Shipping", count: 5 },
      { folderId: null, name: "other", count: 7 },
    ],
    tagDistribution: [
      { tag: "writing", count: 8, aggregated: false },
      { tag: "other", count: 4, aggregated: true },
    ],
    usageTop: [
      {
        promptId: "p1",
        title: "Release notes",
        promptType: "text",
        usageCount: 42,
        recentDaily: [0, 1, 0, 2, 0, 3, 5],
      },
      {
        promptId: "p2",
        title: "Hero image",
        promptType: "image",
        usageCount: 9,
        recentDaily: [0, 0, 0, 0, 0, 0, 0],
      },
    ],
    usageTrend: Array.from({ length: 30 }, (_, index) => ({
      day: `2026-08-${String(index + 1).padStart(2, "0")}`,
      count: index === 29 ? 5 : 0,
    })),
    recentEdits: [
      {
        promptId: "p1",
        title: "Release notes draft",
        editedAt: "2026-09-09T23:30:00.000Z",
        sourceAction: "save",
      },
    ],
    ...partial,
  };
}

/** Mounts the view with the store preloaded and a mocked fetch action. */
function renderWithStats(stats: DashboardStats | null) {
  const fetchStats = vi.fn(async () => {});
  useDashboardStore.setState({ stats, loading: false, error: null, fetchStats });
  const utils = render(<DashboardView />);
  return { fetchStats, ...utils };
}

beforeEach(async () => {
  await ensureBundle("en");
  await i18n.changeLanguage("en");
});

afterEach(() => {
  cleanup();
  useDashboardStore.setState(initialDashboard, true);
  useAppStore.setState(initialApp, true);
});

describe("DashboardView", () => {
  it("fetches statistics on activation (mount)", () => {
    const { fetchStats } = renderWithStats(makeStats());
    expect(fetchStats).toHaveBeenCalledTimes(1);
  });

  it("renders the stat strip totals with mono readouts", () => {
    renderWithStats(makeStats());
    expect(screen.getByText("Prompts")).toBeTruthy();
    expect(screen.getByText("Favorites")).toBeTruthy();
    expect(screen.getByText("Versions")).toBeTruthy();
    expect(screen.getByText("Total uses")).toBeTruthy();
    expect(screen.getByText("128")).toBeTruthy();
  });

  it("exposes a named keyboard scroll region for the statistics", () => {
    renderWithStats(makeStats());
    const region = screen.getByRole("region", { name: "Dashboard" });
    expect(region.tabIndex).toBe(0);
    expect(region.contains(screen.getByText("Most used"))).toBe(true);
  });

  it("renders the usage leaderboard with rank, title, type chip, and count", () => {
    renderWithStats(makeStats());
    expect(screen.getByText("Most used")).toBeTruthy();
    expect(screen.getByText("Release notes")).toBeTruthy();
    expect(screen.getByText("Hero image")).toBeTruthy();
    expect(screen.getByText("42")).toBeTruthy();
    // Type labels resolve through the shared prompt editor keys.
    expect(screen.getAllByText("Text").length).toBeGreaterThan(0);
    expect(screen.getAllByText("Image").length).toBeGreaterThan(0);
  });

  it("renders the three distributions and localizes the other bucket", () => {
    renderWithStats(makeStats());
    expect(screen.getByText("Shipping")).toBeTruthy();
    expect(screen.getByText("writing")).toBeTruthy();
    // Both the folder and the tag remainder buckets read "Other".
    expect(screen.getAllByText("Other")).toHaveLength(2);
  });

  it("renders the 30-day trend as an SVG bar chart with a baseline", () => {
    const { container } = renderWithStats(makeStats());
    const chart = container.querySelector('svg[aria-label="Usage per day over the last 30 days"]');
    expect(chart).toBeTruthy();
    // Scoped to the chart: lucide icons elsewhere in the view use <rect> too.
    expect(chart!.querySelectorAll("rect")).toHaveLength(30);
    expect(chart!.querySelectorAll("line")).toHaveLength(1);
  });

  it("shows the cold-start hint instead of a chart when no events exist yet", () => {
    const { container } = renderWithStats(
      makeStats({
        usageTrend: Array.from({ length: 30 }, (_, index) => ({
          day: `2026-08-${String(index + 1).padStart(2, "0")}`,
          count: 0,
        })),
      }),
    );
    expect(
      screen.getByText(/counted starting with this version/),
    ).toBeTruthy();
    expect(
      container.querySelector('svg[aria-label="Usage per day over the last 30 days"]'),
    ).toBeNull();
  });

  it("renders recent edits with source labels and host-local dates", () => {
    renderWithStats(makeStats());
    expect(screen.getByText("Recent edits")).toBeTruthy();
    expect(screen.getByText("Saved")).toBeTruthy();
    // The day cell shares the trend's host-local basis (localDayLabel), not
    // the UTC date slice of the ISO instant.
    expect(
      screen.getByText(localDayLabel("2026-09-09T23:30:00.000Z")),
    ).toBeTruthy();
  });

  it("renders a 7-day sparkline per leaderboard row", () => {
    const { container } = renderWithStats(makeStats());
    expect(screen.getByText("7 days")).toBeTruthy();

    const svg = container.querySelector(
      'svg[aria-label="Release notes: 11 uses in the last 7 days"]',
    );
    expect(svg).toBeTruthy();
    const points = svg!.querySelector("polyline")!.getAttribute("points")!;
    const ys = points.split(" ").map((pair) => Number(pair.split(",")[1]));
    expect(ys).toHaveLength(7);
    // A real series rises above the baseline.
    expect(Math.min(...ys)).toBeLessThan(11);
  });

  it("renders an all-zero week as a flat baseline, never a fabricated shape", () => {
    const { container } = renderWithStats(makeStats());
    const svg = container.querySelector(
      'svg[aria-label="Hero image: 0 uses in the last 7 days"]',
    );
    expect(svg).toBeTruthy();
    const points = svg!.querySelector("polyline")!.getAttribute("points")!;
    const ys = points.split(" ").map((pair) => Number(pair.split(",")[1]));
    expect(ys).toEqual([11, 11, 11, 11, 11, 11, 11]);
  });

  it("keeps a real tag named other literal while localizing the aggregated bucket", () => {
    renderWithStats(
      makeStats({
        folderDistribution: [{ folderId: "f1", name: "Shipping", count: 5 }],
        tagDistribution: [
          { tag: "other", count: 6, aggregated: false },
          { tag: "writing", count: 8, aggregated: false },
          { tag: "other", count: 4, aggregated: true },
        ],
      }),
    );

    // The real tag keeps its literal label and its hue dot.
    const literalRow = screen.getByText("other").closest("li")!;
    expect(literalRow.querySelector('[class*="bg-tag-"]')).not.toBeNull();

    // The synthesized remainder renders the localized label without a hue dot.
    const aggregateRow = screen.getByText("Other").closest("li")!;
    expect(aggregateRow.querySelector('[class*="bg-tag-"]')).toBeNull();
  });

  it("shows the whole-view empty state for an empty library", () => {
    renderWithStats(makeStats({ totals: { prompts: 0, favorites: 0, versions: 0, totalUsage: 0 } }));
    expect(screen.getByText("No prompts yet")).toBeTruthy();
    expect(screen.queryByText("Most used")).toBeNull();
  });

  it("returns to the prompts view from the empty-state action", () => {
    useAppStore.setState({ activeView: "dashboard" });
    renderWithStats(makeStats({ totals: { prompts: 0, favorites: 0, versions: 0, totalUsage: 0 } }));

    fireEvent.click(screen.getByRole("button", { name: "Open the library" }));

    expect(useAppStore.getState().activeView).toBe("prompts");
  });

  it("shows a loading skeleton while the first fetch is in flight", () => {
    useDashboardStore.setState({ stats: null, loading: true, error: null, fetchStats: vi.fn(async () => {}) });
    render(<DashboardView />);
    expect(screen.getByRole("status", { name: "Loading statistics..." })).toBeTruthy();
  });

  it("surfaces a fetch failure with a retry action", () => {
    const fetchStats = vi.fn(async () => {});
    useDashboardStore.setState({ stats: null, loading: false, error: "aggregation failed", fetchStats });
    render(<DashboardView />);

    expect(screen.getByRole("alert")).toBeTruthy();
    expect(screen.getByText("aggregation failed")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Retry" }));
    expect(fetchStats).toHaveBeenCalled();
  });

  it("refreshes from the header button", () => {
    const { fetchStats } = renderWithStats(makeStats());
    fetchStats.mockClear();

    fireEvent.click(screen.getByRole("button", { name: "Refresh statistics" }));

    expect(fetchStats).toHaveBeenCalledTimes(1);
  });
});
