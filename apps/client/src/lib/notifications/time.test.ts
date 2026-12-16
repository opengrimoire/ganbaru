import { describe, expect, it } from "vitest";
import { translateFromPartialCatalog, type Translate } from "$lib/i18n/translator.svelte";
import { formatNotificationTime } from "./time";

const t: Translate = ((key, ...args) => translateFromPartialCatalog({}, key, ...args)) as Translate;
const now = new Date(2026, 5, 15, 18, 0).getTime();
const format = (at: Date, clock: "12h" | "24h" = "24h") => formatNotificationTime(t, "en", clock, at.getTime(), now);

describe("formatNotificationTime", () => {
  it("counts minutes within the last hour and never points at the future", () => {
    expect(format(new Date(2026, 5, 15, 17, 55))).toBe("5m");
    expect(format(new Date(2026, 5, 15, 18, 20))).toBe("Now");
    expect(formatNotificationTime(t, "es", "24h", new Date(2026, 5, 15, 17, 55).getTime(), now)).toBe("5min");
  });

  it("shows the time earlier today in the chosen clock", () => {
    expect(format(new Date(2026, 5, 15, 15, 5))).toBe("15:05");
    expect(format(new Date(2026, 5, 15, 15, 5), "12h")).toMatch(/^3:05\sPM$/);
  });

  it("counts calendar days within the last week", () => {
    expect(format(new Date(2026, 5, 14, 23, 0))).toBe("1d");
    expect(format(new Date(2026, 5, 8, 9, 0))).toBe("7d");
  });

  it("shows the date after the last week, with the year only when it differs", () => {
    expect(format(new Date(2026, 5, 7, 23, 0))).toBe("Jun 7");
    expect(format(new Date(2025, 11, 31, 9, 0))).toBe("Dec 31, 2025");
  });
});
