/**
 * Thin command wrapper for the Dashboard view (task 09-10-dashboard-stats).
 * Every call is routed through the Runtime_Bridge (Req 3.1); none touches
 * `@tauri-apps/api` directly. The wire name follows the `domain.action`
 * convention and the payload uses the camelCase DTO shape the backend returns.
 */
import { runtime, type RuntimeBridge } from "../../runtime";
import type { DashboardStats } from "./types";

/** The backend command surface the Dashboard view depends on. */
export interface DashboardApi {
  getStats(): Promise<DashboardStats>;
}

/**
 * Builds the {@link DashboardApi} bound to a Runtime_Bridge (the live `runtime`
 * by default). Tests inject a fake bridge to drive the view without a backend.
 */
export function createDashboardApi(bridge: RuntimeBridge = runtime): DashboardApi {
  return {
    getStats: () => bridge.invoke<DashboardStats>("dashboard.stats"),
  };
}

/** The production dashboard API bound to the live Runtime_Bridge. */
export const dashboardApi: DashboardApi = createDashboardApi();
