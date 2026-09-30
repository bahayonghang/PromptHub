import { describe, expect, it } from "vitest";
import { localDayLabel } from "./dates";

const timeZone = Intl.DateTimeFormat().resolvedOptions().timeZone;
const timeZoneIndex = ["UTC", "America/Chicago", "Asia/Shanghai"].indexOf(timeZone);

describe("localDayLabel", () => {
  it.each(["2026-09-09", "2026-01-01", "2024-02-29"])(
    "preserves the calendar label %s",
    (label) => {
      expect(localDayLabel(label)).toBe(label);
    },
  );

  it.each([
    [2026, 1, 28, 23, 59, "2026-02-28"],
    [2026, 2, 1, 0, 0, "2026-03-01"],
    [2026, 11, 31, 23, 59, "2026-12-31"],
    [2027, 0, 1, 0, 0, "2027-01-01"],
  ] as const)(
    "formats local components %i/%i/%i %i:%i as %s",
    (year, month, day, hour, minute, expected) => {
      const iso = new Date(year, month, day, hour, minute).toISOString();
      expect(localDayLabel(iso)).toBe(expected);
    },
  );

  // Run in separate processes with TZ=UTC, America/Chicago, and Asia/Shanghai.
  // Expected labels are fixed calendar values in that order.
  it.skipIf(timeZoneIndex < 0).each([
    {
      name: "before Chicago midnight",
      iso: "2026-09-10T04:59:59Z",
      expected: ["2026-09-10", "2026-09-09", "2026-09-10"],
    },
    {
      name: "at Chicago midnight",
      iso: "2026-09-10T05:00:00Z",
      expected: ["2026-09-10", "2026-09-10", "2026-09-10"],
    },
    {
      name: "before Shanghai midnight",
      iso: "2026-09-09T15:59:59Z",
      expected: ["2026-09-09", "2026-09-09", "2026-09-09"],
    },
    {
      name: "at Shanghai midnight",
      iso: "2026-09-09T16:00:00Z",
      expected: ["2026-09-09", "2026-09-09", "2026-09-10"],
    },
    {
      name: "with a positive ISO offset",
      iso: "2026-09-10T00:30:00+09:00",
      expected: ["2026-09-09", "2026-09-09", "2026-09-09"],
    },
    {
      name: "with a negative ISO offset",
      iso: "2026-09-09T23:30:00-07:00",
      expected: ["2026-09-10", "2026-09-10", "2026-09-10"],
    },
    {
      name: "before the Chicago DST gap",
      iso: "2026-03-08T07:59:59Z",
      expected: ["2026-03-08", "2026-03-08", "2026-03-08"],
    },
    {
      name: "after the Chicago DST gap",
      iso: "2026-03-08T08:00:00Z",
      expected: ["2026-03-08", "2026-03-08", "2026-03-08"],
    },
    {
      name: "before Chicago midnight after the DST gap",
      iso: "2026-03-09T04:59:59Z",
      expected: ["2026-03-09", "2026-03-08", "2026-03-09"],
    },
    {
      name: "at Chicago midnight after the DST gap",
      iso: "2026-03-09T05:00:00Z",
      expected: ["2026-03-09", "2026-03-09", "2026-03-09"],
    },
    {
      name: "before the repeated Chicago DST hour",
      iso: "2026-11-01T06:59:59Z",
      expected: ["2026-11-01", "2026-11-01", "2026-11-01"],
    },
    {
      name: "after the repeated Chicago DST hour",
      iso: "2026-11-01T07:00:00Z",
      expected: ["2026-11-01", "2026-11-01", "2026-11-01"],
    },
    {
      name: "before Chicago midnight after the repeated DST hour",
      iso: "2026-11-02T05:59:59Z",
      expected: ["2026-11-02", "2026-11-01", "2026-11-02"],
    },
    {
      name: "at Chicago midnight after the repeated DST hour",
      iso: "2026-11-02T06:00:00Z",
      expected: ["2026-11-02", "2026-11-02", "2026-11-02"],
    },
  ])(`formats $name in ${timeZone}`, ({ iso, expected }) => {
    expect(localDayLabel(iso)).toBe(expected[timeZoneIndex]);
  });

  it.each([
    ["2026-09-09Tinvalid", "2026-09-09"],
    ["2026-13-40Tinvalid", "2026-13-40"],
    ["2026-13-40\n", "2026-13-40"],
    ["not a date", "not a date"],
    ["", ""],
  ])("preserves the malformed-input fallback for %j", (input, expected) => {
    expect(localDayLabel(input)).toBe(expected);
  });
});
