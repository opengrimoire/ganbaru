import { describe, expect, it } from "vitest";

import { messagesFor } from "../../../../extensions/chromium/popup-messages.js";
import {
  formatCountdown,
  formatMinutes,
  popupView,
  remainingMsAt,
  ringFraction,
} from "../../../../extensions/chromium/popup-view.js";

const en = messagesFor("en-US");
const es = messagesFor("es-MX");
const NOW = 1_000_000;

function answer(pageState) {
  return { pageState: { app: "idle", blockingEnabled: true, session: null, site: null, ...pageState } };
}

function running(remainingMs, phase = "focus") {
  return answer({
    app: "session",
    session: { phase, paused: false, remainingMs, totalMs: 1_500_000 },
  });
}

function siteOf(site, { messages = en, blockingEnabled = true } = {}) {
  const view = popupView(
    answer({
      blockingEnabled,
      site: { host: "www.reddit.com", blockedBy: null, blockedPhases: [], limit: null, ...site },
    }),
    null,
    messages,
    NOW,
  );
  return view.site;
}

describe("Chromium extension popup view", () => {
  it("reports no connection without an answer or with the answer of an older host", () => {
    expect(popupView(null, null, en, NOW)).toEqual({ kind: "disconnected" });
    expect(popupView({ connected: true, phase: "focus" }, null, en, NOW))
      .toEqual({ kind: "disconnected" });
  });

  it("separates a closed app from an open one without a session", () => {
    expect(popupView(answer({ app: "closed" }), null, en, NOW)).toEqual({ kind: "closed" });
    expect(popupView(answer({}), null, en, NOW))
      .toEqual({ kind: "open", session: { kind: "idle" }, site: null });
  });

  it("keeps the countdown steady between answers and follows a real change", () => {
    const first = popupView(running(60_000), null, en, NOW);
    expect(first.session.endsAtMs).toBe(NOW + 60_000);
    const jitter = popupView(running(56_200), first, en, NOW + 3_000);
    expect(jitter.session.endsAtMs).toBe(NOW + 60_000);
    const extended = popupView(running(357_000), first, en, NOW + 3_000);
    expect(extended.session.endsAtMs).toBe(NOW + 360_000);
    const nextPhase = popupView(running(57_500, "short_break"), first, en, NOW + 3_000);
    expect(nextPhase.session).toMatchObject({ phase: "short_break", endsAtMs: NOW + 60_500 });
  });

  it("holds the ended phase until the app publishes the next one", () => {
    const ended = popupView(running(1_000), null, en, NOW);
    const changing = popupView(answer({ app: "changing" }), ended, en, NOW + 2_000);
    expect(changing.session).toEqual(ended.session);
    expect(remainingMsAt(changing.session, NOW + 2_000)).toBe(0);
    expect(popupView(answer({ app: "changing" }), null, en, NOW).session).toEqual({ kind: "idle" });
  });

  it("freezes the time of a paused session", () => {
    const view = popupView(
      answer({
        app: "session",
        session: { phase: "focus", paused: true, remainingMs: 90_000, totalMs: 1_500_000 },
      }),
      null,
      en,
      NOW,
    );
    expect(remainingMsAt(view.session, NOW + 60_000)).toBe(90_000);
  });

  it("names what the rules do with the site", () => {
    const all = ["focus", "short_break", "long_break"];
    expect(siteOf({})).toMatchObject({ host: "reddit.com", status: "Not blocked", blocked: false });
    expect(siteOf({ blockedBy: "rules", blockedPhases: all }))
      .toMatchObject({ status: "Blocked now", blocked: true });
    expect(siteOf({ blockedPhases: ["focus"] }).status).toBe("Blocked during focus");
    expect(siteOf({ blockedPhases: all }).status).toBe("Blocked during focus and breaks");
    expect(siteOf({ blockedPhases: ["focus", "long_break"] }).status)
      .toBe("Blocked during focus and long breaks");
    expect(siteOf({ blockedPhases: all }, { messages: es }).status)
      .toBe("Bloqueado en enfoque y descansos");
    expect(siteOf({}, { blockingEnabled: false }).status).toBe("Blocking is off");
  });

  it("shows the limit of the site, also while blocking is off", () => {
    const limit = { period: "day", usedSeconds: 750, limitSeconds: 1800 };
    expect(siteOf({ limit }, { blockingEnabled: false }).limit)
      .toEqual({ text: "12 min of 30 min today", usedFraction: 750 / 1800 });
    expect(siteOf({
      blockedBy: "limit",
      limit: { period: "week", usedSeconds: 5400, limitSeconds: 3600 },
    })).toMatchObject({
      status: "Weekly limit reached",
      limit: { text: "1 h of 1 h this week", usedFraction: 1 },
    });
  });

  it("formats times and clamps the ring", () => {
    expect(formatCountdown(0)).toBe("0:00");
    expect(formatCountdown(59_001)).toBe("1:00");
    expect(formatCountdown(1_499_000)).toBe("24:59");
    expect(formatCountdown(3_725_000)).toBe("1:02:05");
    expect(formatMinutes(5400, "en")).toBe("1 h 30 min");
    expect(ringFraction(2_000, 1_000)).toBe(1);
    expect(ringFraction(2_000, 0)).toBe(0);
  });

  it("uses Spanish for every Spanish tag and English for the rest", () => {
    expect(messagesFor("es")).toBe(es);
    expect(messagesFor("fr-FR")).toBe(en);
    expect(messagesFor(undefined)).toBe(en);
  });
});
