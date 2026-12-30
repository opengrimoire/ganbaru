import { describe, expect, it } from "vitest";
import {
  capitalizeLabel,
  formatDateLabel,
  formatDateTime,
  formatList,
  formatListParts,
  formatByteSize,
  formatNumber,
  formatRelativeDays,
  formatRelativeMinutes,
  isolateText,
  pluralCategory,
} from "./formatters";
import { translateFromPartialCatalog, type Translate } from "./translator.svelte";

describe("locale-aware formatters", () => {
  it("formats dates with the requested locale", () => {
    const date = new Date(Date.UTC(2026, 5, 5, 15, 30));
    expect(
      formatDateTime("en", date, {
        month: "long",
        day: "numeric",
        timeZone: "UTC",
      }),
    ).toBe("June 5");
    expect(
      formatDateTime("es", date, {
        month: "long",
        day: "numeric",
        timeZone: "UTC",
      }),
    ).toBe("5 de junio");
  });

  it("formats numbers with the requested locale", () => {
    expect(formatNumber("en", 1234.5)).toBe("1,234.5");
    expect(formatNumber("es", 1234.5)).toBe("1234,5");
  });

  it("formats sizes in the largest unit that fits", () => {
    expect(formatByteSize("en", 0)).toBe("0 B");
    expect(formatByteSize("en", 900)).toBe("900 B");
    expect(formatByteSize("es", 1.5 * 1024 ** 3)).toBe("1,5 GB");
    expect(formatByteSize("en", 380 * 1024 ** 2)).toBe("380 MB");
  });

  it("formats lists with Intl.ListFormat", () => {
    expect(formatList("en", ["Calendar", "Pomodoro", "Music"])).toBe(
      "Calendar, Pomodoro, and Music",
    );
    expect(formatList("es", ["Calendario", "Pomodoro", "Música"])).toBe(
      "Calendario, Pomodoro y Música",
    );
  });

  it("splits a list into value indexes and the locale's separators", () => {
    expect(formatListParts("en", ["phone", "computer", "server"], { type: "disjunction" })).toEqual([
      { type: "value", index: 0 },
      { type: "separator", text: ", " },
      { type: "value", index: 1 },
      { type: "separator", text: ", or " },
      { type: "value", index: 2 },
    ]);
    expect(formatListParts("es", ["siete", "ocho"], { type: "disjunction" })).toEqual([
      { type: "value", index: 0 },
      { type: "separator", text: " u " },
      { type: "value", index: 1 },
    ]);
  });

  it("returns locale plural categories", () => {
    expect(pluralCategory("en", 1)).toBe("one");
    expect(pluralCategory("en", 2)).toBe("other");
    expect(pluralCategory("es", 1)).toBe("one");
  });

  it("formats relative minute labels through the translator", () => {
    const spanishCatalog = {
      format: {
        relativeMinutesFuture: (count: number) => `en ${count} min`,
      },
    };
    const t: Translate = ((key, ...args) =>
      translateFromPartialCatalog(spanishCatalog, key, ...args)) as Translate;

    expect(formatRelativeMinutes(t, 5)).toBe("en 5 min");
    expect(formatRelativeMinutes(t, 0)).toBe("Now");
    expect(formatRelativeMinutes(t, -3)).toBe("3 min ago");
  });

  it("formats relative day labels with singular and plural forms", () => {
    const t: Translate = ((key, ...args) =>
      translateFromPartialCatalog({}, key, ...args)) as Translate;

    expect(formatRelativeDays(t, 0)).toBe("Today");
    expect(formatRelativeDays(t, 1)).toBe("in 1 day");
    expect(formatRelativeDays(t, 7)).toBe("in 7 days");
    expect(formatRelativeDays(t, -2)).toBe("2 days ago");
  });
});

describe("isolateText", () => {
  it("wraps peer text in first-strong isolate marks so it cannot reorder the sentence", () => {
    expect(isolateText("Maryam")).toBe("\u{2068}Maryam\u{2069}");
    expect(`Remove ${isolateText("\u{0645}\u{0631}\u{064A}\u{0645}")}?`).toBe("Remove \u{2068}\u{0645}\u{0631}\u{064A}\u{0645}\u{2069}?");
  });
});

describe("capitalized date labels", () => {
  it("capitalizes Spanish day and month names that the locale writes in lowercase", () => {
    const saturday = new Date(2026, 10, 7);
    expect(formatDateLabel("es", saturday, { weekday: "short", month: "short", day: "numeric" })).toBe("Sáb, 7 nov");
    expect(formatDateLabel("es", saturday, { month: "long", year: "numeric" })).toBe("Noviembre de 2026");
    expect(formatDateLabel("en", saturday, { weekday: "short", month: "short", day: "numeric" })).toBe("Sat, Nov 7");
  });

  it("changes only the first letter and leaves empty or non-letter starts alone", () => {
    expect(capitalizeLabel("domingo 7", "es")).toBe("Domingo 7");
    expect(capitalizeLabel("7 de noviembre", "es")).toBe("7 de noviembre");
    expect(capitalizeLabel("", "es")).toBe("");
    expect(capitalizeLabel("ícaro", ["es"])).toBe("Ícaro");
  });
});
