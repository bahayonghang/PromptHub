import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { BridgeError } from "../../runtime";
import { useDashboardStore } from "./dashboardStore";
import type { DashboardApi } from "./api";
import type { DashboardStats } from "./types";

function makeStats(partial: Partial<DashboardStats> = {}): DashboardStats {
  return {
    totals: { prompts: 2, favorites: 1, versions: 5, totalUsage: 9 },
    typeDistribution: [{ promptType: "text", count: 2 }],
    folderDistribution: [],
    tagDistribution: [],
    usageTop: [],
    usageTrend: [],
    recentEdits: [],
    ...partial,
  };
}

/** A controllable fake DashboardApi. Each method is a vi mock with a default. */
function makeApi(overrides: Partial<DashboardApi> = {}): DashboardApi {
  return {
    getStats: vi.fn(async () => makeStats()),
    ...overrides,
  };
}

function resetStore(api: DashboardApi) {
  useDashboardStore.setState({
    api,
    stats: null,
    loading: false,
    error: null,
  });
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((done, fail) => {
    resolve = done;
    reject = fail;
  });
  return { promise, resolve, reject };
}

afterEach(() => vi.restoreAllMocks());

describe("dashboard store (Req 3.1)", () => {
  beforeEach(() => resetStore(makeApi()));

  it("fetchStats() stores the payload and clears loading and error", async () => {
    const stats = makeStats();
    resetStore(makeApi({ getStats: vi.fn(async () => stats) }));

    await useDashboardStore.getState().fetchStats();

    const state = useDashboardStore.getState();
    expect(state.stats).toEqual(stats);
    expect(state.loading).toBe(false);
    expect(state.error).toBeNull();
  });

  it("surfaces a BridgeError message on failure (Req 3.5)", async () => {
    resetStore(
      makeApi({
        getStats: vi.fn(async () => {
          throw new BridgeError("INTERNAL", "aggregation failed");
        }),
      }),
    );

    await useDashboardStore.getState().fetchStats();

    const state = useDashboardStore.getState();
    expect(state.stats).toBeNull();
    expect(state.loading).toBe(false);
    expect(state.error).toBe("aggregation failed");
  });

  it("sets loading only while nothing has loaded yet", async () => {
    const first = deferred<DashboardStats>();
    resetStore(makeApi({ getStats: vi.fn(() => first.promise) }));

    const initial = useDashboardStore.getState().fetchStats();
    expect(useDashboardStore.getState().loading).toBe(true);
    first.resolve(makeStats());
    await initial;
    expect(useDashboardStore.getState().loading).toBe(false);

    // A refresh over existing data keeps the old readouts on screen.
    const second = deferred<DashboardStats>();
    resetStore(makeApi({ getStats: vi.fn(() => second.promise) }));
    useDashboardStore.setState({ stats: makeStats() });
    const refresh = useDashboardStore.getState().fetchStats();
    expect(useDashboardStore.getState().loading).toBe(false);
    second.resolve(makeStats({ totals: { prompts: 3, favorites: 1, versions: 6, totalUsage: 10 } }));
    await refresh;
    expect(useDashboardStore.getState().stats?.totals.prompts).toBe(3);
  });

  it("keeps the prior stats when a refresh fails", async () => {
    const stats = makeStats();
    resetStore(
      makeApi({
        getStats: vi.fn(async () => {
          throw new Error("unavailable");
        }),
      }),
    );
    useDashboardStore.setState({ stats });

    await useDashboardStore.getState().fetchStats();

    expect(useDashboardStore.getState().stats).toEqual(stats);
    expect(useDashboardStore.getState().error).toBe("unavailable");
  });

  it("discards an older fetch that resolves after a newer one", async () => {
    const first = deferred<DashboardStats>();
    const second = deferred<DashboardStats>();
    let calls = 0;
    const getStats = vi.fn(() => {
      calls += 1;
      return calls === 1 ? first.promise : second.promise;
    });
    resetStore(makeApi({ getStats }));

    const stale = useDashboardStore.getState().fetchStats();
    const fresh = useDashboardStore.getState().fetchStats();
    second.resolve(makeStats({ totals: { prompts: 7, favorites: 0, versions: 0, totalUsage: 0 } }));
    await fresh;
    first.resolve(makeStats());
    await stale;

    expect(useDashboardStore.getState().stats?.totals.prompts).toBe(7);
  });

  it("discards an older failure that arrives after a newer success", async () => {
    const first = deferred<DashboardStats>();
    const second = deferred<DashboardStats>();
    let calls = 0;
    const getStats = vi.fn(() => {
      calls += 1;
      return calls === 1 ? first.promise : second.promise;
    });
    resetStore(makeApi({ getStats }));

    const stale = useDashboardStore.getState().fetchStats();
    const fresh = useDashboardStore.getState().fetchStats();
    second.resolve(makeStats());
    await fresh;
    first.reject(new Error("stale failure"));
    await stale;

    expect(useDashboardStore.getState().error).toBeNull();
    expect(useDashboardStore.getState().stats).not.toBeNull();
  });
});
