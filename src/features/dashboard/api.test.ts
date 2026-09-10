import { describe, expect, it, vi } from "vitest";
import { createDashboardApi } from "./api";
import type { RuntimeBridge } from "../../runtime";

/** A bridge whose invoke records the command + args and echoes a value. */
function makeBridge(returnValue: unknown = null) {
  const invoke = vi.fn(async () => returnValue);
  const bridge: RuntimeBridge = {
    capabilities: () => ({
      appUpdate: true,
      dataRecovery: true,
      desktopWindowControls: true,
    }),
    invoke: invoke as RuntimeBridge["invoke"],
    on: vi.fn(() => () => {}),
  };
  return { bridge, invoke };
}

describe("createDashboardApi command contract (Req 3.1)", () => {
  it("routes dashboard.stats through the bridge with no arguments", async () => {
    const { bridge, invoke } = makeBridge(null);
    const api = createDashboardApi(bridge);

    await api.getStats();

    expect(invoke).toHaveBeenCalledTimes(1);
    expect(invoke).toHaveBeenCalledWith("dashboard.stats");
  });

  it("resolves with the payload the bridge returns", async () => {
    const stats = {
      totals: { prompts: 2, favorites: 1, versions: 5, totalUsage: 9 },
      typeDistribution: [{ promptType: "text", count: 2 }],
      folderDistribution: [],
      tagDistribution: [{ tag: "other", count: 1, aggregated: true }],
      usageTop: [
        {
          promptId: "p1",
          title: "T",
          promptType: "text",
          usageCount: 9,
          recentDaily: [0, 0, 1, 2, 0, 3, 3],
        },
      ],
      usageTrend: [],
      recentEdits: [],
    };
    const { bridge } = makeBridge(stats);
    const api = createDashboardApi(bridge);

    await expect(api.getStats()).resolves.toEqual(stats);
  });
});
