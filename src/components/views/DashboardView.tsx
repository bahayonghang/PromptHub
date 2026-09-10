/**
 * Dashboard view (Req 22.3, task 09-10-dashboard-stats). The real
 * implementation — stat strip, usage leaderboard, distributions, trend, and
 * recent edits — lives under `src/features/dashboard`. This module re-exports
 * it so the application shell's view registry resolves to the full view.
 */
export { DashboardView } from "../../features/dashboard/DashboardView";
