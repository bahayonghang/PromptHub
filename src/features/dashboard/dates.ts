/**
 * Host-local day labels for the Dashboard (task 09-10-dashboard-stats).
 *
 * The backend buckets `usageTrend` and `recentDaily` by host-local calendar
 * day, so any surface that prints a day next to them must use the same basis:
 * slicing an ISO_8601 instant (`editedAt.slice(0, 10)`) yields the UTC day,
 * which disagrees with the trend near local midnight.
 */
const DAY_LABEL = /^(\d{4})-(\d{2})-(\d{2})$/;

/**
 * Formats an ISO_8601 instant as the host-local `YYYY-MM-DD` day label.
 * Calendar labels already identify a day and remain unchanged.
 * Unparseable input falls back to its leading date-shaped slice, matching the
 * `libraryItem.updatedLabel` tolerance for partial values.
 */
export function localDayLabel(iso: string): string {
  if (iso.length === 10 && DAY_LABEL.test(iso)) return iso;

  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) {
    const slice = iso.slice(0, 10);
    return DAY_LABEL.test(slice) ? slice : iso;
  }
  const year = date.getFullYear();
  const month = String(date.getMonth() + 1).padStart(2, "0");
  const day = String(date.getDate()).padStart(2, "0");
  return `${year}-${month}-${day}`;
}
