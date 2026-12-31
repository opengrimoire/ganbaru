import { describe, expect, it } from "vitest";

import {
  RELEASE_CONFIRMATION_MS,
  blockedView,
  releaseStep,
} from "../../../../extensions/chromium/blocked-view.js";
import { messagesFor } from "../../../../extensions/chromium/messages.js";
import categories from "../../src/lib/distractions/categories.json";
import { distractions as appEnglish } from "../../src/lib/i18n/messages/en/settings/distractions.ts";
import { distractions as appSpanish } from "../../src/lib/i18n/messages/es/settings/distractions.ts";

const en = messagesFor("en-US");
const es = messagesFor("es-MX");

function blockedBy(matchedRuleName, state = {}) {
  return { host: "www.x.com", matchedRuleName, phase: "focus", remainingSeconds: 1_701, ...state };
}

describe("blocked page text", () => {
  it("names the site and the time left, with a started minute counted whole", () => {
    expect(blockedView(blockedBy("X"), en)).toEqual({
      title: "x.com is blocked",
      copy: "Stay strong and keep moving forward.",
      detail: "29 min left in focus",
    });
    expect(blockedView(blockedBy("X"), es).title).toBe("x.com está bloqueado");
  });

  it("names the phase that blocks the site", () => {
    expect(blockedView(blockedBy("X", { phase: "short_break", remainingSeconds: 300 }), en).detail)
      .toBe("5 min left in this break");
    expect(blockedView(blockedBy("X", { remainingSeconds: 5_400 }), en).detail)
      .toBe("1 h 30 min left in focus");
    expect(blockedView(blockedBy("X", { paused: true }), en).detail).toBe("Session paused");
  });

  it("says that the app waits when the phase ended", () => {
    const waiting = blockedBy("X", { phase: "short_break", remainingSeconds: 0, ended: true });
    expect(blockedView(waiting, en).detail).toBe("Ganbaru is waiting for you to continue");
    expect(blockedView(waiting, es).detail).toBe("Ganbaru espera a que continúes");
  });

  it("leaves the time out when it is unknown", () => {
    expect(blockedView(blockedBy("X", { remainingSeconds: null }), en).detail).toBe("");
    expect(blockedView(blockedBy("X", { remainingSeconds: 0 }), en).detail).toBe("");
    expect(blockedView(blockedBy("X", { phase: "inactive" }), en).detail).toBe("");
    expect(blockedView(blockedBy("X", { phase: undefined }), en).detail).toBe("");
  });

  it("says when a limit resets instead of the session time", () => {
    expect(blockedView(blockedBy("daily limit: Social"), en)).toEqual({
      title: "x.com reached today's limit",
      copy: "Come back tomorrow.",
      detail: null,
    });
    expect(blockedView(blockedBy("weekly limit: Social"), en)).toMatchObject({
      title: "x.com reached this week's limit",
      copy: "Come back next week.",
    });
  });

  it("names the limit that ran out, the time it allows, and the day a week returns", () => {
    const limit = (source) => blockedBy("daily limit: Videos", {
      blockSource: { kind: "limit", name: "Videos", category: null, period: "day", ...source },
    });
    const day = limit({ limitSeconds: 5_400, windowEndLocalDate: "2026-05-28" });
    expect(blockedView(day, en)).toEqual({
      title: "x.com reached today's Videos limit",
      copy: "The limit is 1 h 30 min a day, come back tomorrow.",
      detail: null,
    });
    expect(blockedView(day, es)).toMatchObject({
      title: "x.com alcanzó el límite de Videos de hoy",
      copy: "El límite es de 1 h 30 min al día, vuelve mañana.",
    });
    // 2026-05-31 is a Sunday.
    const week = limit({ period: "week", limitSeconds: 25_200, windowEndLocalDate: "2026-05-31" });
    expect(blockedView(week, en)).toMatchObject({
      title: "x.com reached this week's Videos limit",
      copy: "The limit is 7 h a week, come back on Monday.",
    });
    expect(blockedView(week, es)).toMatchObject({
      title: "x.com alcanzó el límite de Videos de esta semana",
      copy: "El límite es de 7 h a la semana, vuelve el lunes.",
    });
    const undated = limit({ period: "week", limitSeconds: 0, windowEndLocalDate: "soon" });
    expect(blockedView(undated, en).copy).toBe("Come back next week.");
    expect(blockedView(limit({ period: "week", windowEndLocalDate: "2026-05-31" }), es).copy)
      .toBe("Vuelve el lunes.");
    expect(blockedView(limit({ period: "week", limitSeconds: 25_200 }), es).copy)
      .toBe("El límite es de 7 h a la semana, vuelve la próxima semana.");
    expect(blockedView(limit({ name: " " }), en).title).toBe("x.com reached today's limit");
  });

  it("names the limit of a built-in category in the language of the browser", () => {
    const owned = (category) => blockedBy("daily limit: Social media", {
      blockSource: { kind: "limit", name: "Social media", category, period: "day" },
    });
    expect(blockedView(owned("social-media"), es).title)
      .toBe("x.com alcanzó el límite de Redes sociales de hoy");
    expect(blockedView(owned("social-media"), en).title)
      .toBe("x.com reached today's Social media limit");
    // A custom category has no name here, so the limit keeps the stored one.
    expect(blockedView(owned("forums"), es).title)
      .toBe("x.com alcanzó el límite de Social media de hoy");
    expect(blockedView(owned("toString"), es).title)
      .toBe("x.com alcanzó el límite de Social media de hoy");
  });

  it("names the category that blocks a site during a session", () => {
    const by = (rule, blockSource, messages = es) =>
      blockedView(blockedBy(rule, { blockSource }), messages).title;
    expect(by("category: Gaming", { kind: "category", id: "gaming" }))
      .toBe("x.com está bloqueado como Videojuegos");
    expect(by("category: Gaming", { kind: "category", id: "gaming" }, en))
      .toBe("x.com is blocked as Gaming");
    expect(by("category: Podcasts", { kind: "category", id: "podcasts" }))
      .toBe("x.com está bloqueado como Podcasts");
    expect(by("custom stack: Foros", { kind: "custom_category", name: "Foros" }))
      .toBe("x.com está bloqueado como Foros");
    expect(by("custom stack: Foros", { kind: "custom_category", name: 7 }))
      .toBe("x.com está bloqueado");
    // A site of the blocked websites needs no more than its name.
    expect(by("blocked host: x.com", { kind: "website" })).toBe("x.com está bloqueado");
    expect(by("not in whitelist", { kind: "not_allowed" }))
      .toBe("x.com no está en la lista permitida");
    expect(by("not in whitelist", { kind: "not_allowed" }, en))
      .toBe("x.com is not in the whitelist");
    expect(by("blocked host: x.com", { kind: "later" })).toBe("x.com está bloqueado");
    expect(by("category: Gaming", "category")).toBe("x.com está bloqueado");
    // A session rule keeps the line of the session.
    expect(blockedView(blockedBy("X", { blockSource: { kind: "category", id: "news" } }), en).detail)
      .toBe("29 min left in focus");
  });

  it("names every built-in category as the app does", () => {
    const appKey = (id) => id.replace(/-(.)/g, (_, letter) => letter.toUpperCase());
    for (const [messages, app] of [[en, appEnglish], [es, appSpanish]]) {
      expect(Object.keys(messages.categories).sort())
        .toEqual(categories.map((category) => category.id).sort());
      for (const { id } of categories) {
        expect(messages.categories[id]).toBe(app.browser.categoryLabel[appKey(id)]);
      }
    }
  });

  it("stays readable without a stored state", () => {
    expect(blockedView(null, en)).toMatchObject({ title: "This site is blocked", detail: "" });
  });
});

describe("blocked page return to its site", () => {
  const url = "https://www.youtube.com/watch?v=1";

  function unblocked(unblockedStableMs, state = {}) {
    return { ok: true, blocked: false, originalUrl: url, unblockedStableMs, ...state };
  }

  it("stays while the site is blocked or the answer is missing", () => {
    expect(releaseStep({ ok: true, blocked: true, originalUrl: url }, false)).toEqual({ kind: "stay" });
    expect(releaseStep({ ok: false, blocked: false }, false)).toEqual({ kind: "stay" });
    expect(releaseStep(null, false)).toEqual({ kind: "stay" });
    expect(releaseStep(unblocked(RELEASE_CONFIRMATION_MS, { originalUrl: "" }), false))
      .toEqual({ kind: "stay" });
  });

  it("waits until the site stayed unblocked long enough", () => {
    expect(releaseStep(unblocked(0), false))
      .toEqual({ kind: "confirm", waitMs: RELEASE_CONFIRMATION_MS });
    expect(releaseStep(unblocked(RELEASE_CONFIRMATION_MS - 1), true))
      .toEqual({ kind: "confirm", waitMs: 1 });
    expect(releaseStep(unblocked(undefined), false))
      .toEqual({ kind: "confirm", waitMs: RELEASE_CONFIRMATION_MS });
  });

  it("returns in a tab the user looks at and waits in a hidden one", () => {
    expect(releaseStep(unblocked(RELEASE_CONFIRMATION_MS), false)).toEqual({ kind: "return", url });
    expect(releaseStep(unblocked(60_000), true)).toEqual({ kind: "await_view" });
  });
});
