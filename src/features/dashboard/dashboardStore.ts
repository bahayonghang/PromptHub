/**
 * View-state store for the Dashboard view (task 09-10-dashboard-stats). Holds
 * the single aggregated statistics payload; all backend access goes through an
 * injectable {@link DashboardApi} (default: the live bridge-bound API) so the
 * store can be driven in tests without a backend (Req 3.1).
 *
 * There is no data-change event bus, so the view re-fetches explicitly when it
 * is activated — the same explicit-refresh pattern as
 * `promptStore.refreshCounts`.
 */
import { create } from "zustand";
import { dashboardApi, type DashboardApi } from "./api";
import type { DashboardStats } from "./types";

/** A `BridgeError`-shaped failure surfaced to the view (Req 3.5). */
function errorMessage(err: unknown): string {
  if (err && typeof err === "object" && "message" in err) {
    return String((err as { message: unknown }).message);
  }
  return String(err);
}

let fetchGeneration = 0;

interface DashboardStoreState {
  /** Backend command surface; injectable so tests can supply a fake. */
  api: DashboardApi;

  /** The loaded statistics payload, or `null` before the first success. */
  stats: DashboardStats | null;
  loading: boolean;
  error: string | null;

  /**
   * Loads (or refreshes) the statistics payload. A refresh over existing data
   * keeps the old readouts on screen: `loading` is only set when nothing has
   * loaded yet, and a failed refresh keeps the prior stats alongside `error`.
   */
  fetchStats: () => Promise<void>;
}

export const useDashboardStore = create<DashboardStoreState>((set, get) => ({
  api: dashboardApi,

  stats: null,
  loading: false,
  error: null,

  fetchStats: async () => {
    const { api, stats } = get();
    const generation = ++fetchGeneration;
    set({ loading: stats == null, error: null });
    try {
      const next = await api.getStats();
      if (generation !== fetchGeneration) return;
      set({ stats: next, loading: false, error: null });
    } catch (err) {
      if (generation !== fetchGeneration) return;
      set({ error: errorMessage(err), loading: false });
    }
  },
}));
