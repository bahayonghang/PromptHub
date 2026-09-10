import { describe, expect, it } from "vitest";
import { localDayLabel } from "./dates";

describe("localDayLabel", () => {
  it("formats an ISO instant on the host-local day, not the UTC day", () => {
    const iso = "2026-09-09T23:30:00.000Z";
    const date = new Date(iso);
    const expected = `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, "0")}-${String(
      date.getDate(),
    ).padStart(2, "0")}`;
    expect(localDayLabel(iso)).toBe(expected);
  });

  it("keeps the YYYY-MM-DD shape across the local day boundary", () => {
    // One minute before and after UTC midnight: both labels must come from
    // local getters, so both keep the zero-padded shape in any host timezone.
    for (const iso of ["2026-03-01T23:59:00.000Z", "2026-03-02T00:01:00.000Z"]) {
      expect(localDayLabel(iso)).toMatch(/^\d{4}-\d{2}-\d{2}$/);
    }
  });

  it("falls back to the leading date slice for unparseable input", () => {
    expect(localDayLabel("2026-09-09")).toBe("2026-09-09");
    expect(localDayLabel("not a date")).toBe("not a date");
  });
});
