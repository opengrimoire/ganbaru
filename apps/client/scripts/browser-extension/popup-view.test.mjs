import { describe, expect, it } from "vitest";

import { messagesFor } from "../../../../extensions/chromium/messages.js";
import {
  formatCountdown,
  popupView,
  remainingMsAt,
  ringFraction,
} from "../../../../extensions/chromium/popup-view.js";

const en = messagesFor("en-US");
const es = messagesFor("es-MX");
const NOW = 1_000_000;

function answer(popupState) {
  return { popupState: { app: "idle", session: null, ...popupState } };
}

function running(remainingMs, phase = "focus") {
  return answer({
    app: "session",
    session: { phase, paused: false, remainingMs, totalMs: 1_500_000 },
  });
}

describe("Chromium extension popup view", () => {
  it("reports no connection without an answer or with the answer of an older host", () => {
    expect(popupView(null, null, NOW)).toEqual({ kind: "disconnected" });
    expect(popupView({ connected: true, phase: "focus" }, null, NOW))
      .toEqual({ kind: "disconnected" });
  });

  it("separates a closed app from an open one without a session", () => {
    expect(popupView(answer({ app: "closed" }), null, NOW)).toEqual({ kind: "closed" });
    expect(popupView(answer({}), null, NOW))
      .toEqual({ kind: "open", session: { kind: "idle" } });
  });

  it("keeps the countdown steady between answers and follows a real change", () => {
    const first = popupView(running(60_000), null, NOW);
    expect(first.session.endsAtMs).toBe(NOW + 60_000);
    const jitter = popupView(running(56_200), first, NOW + 3_000);
    expect(jitter.session.endsAtMs).toBe(NOW + 60_000);
    const extended = popupView(running(357_000), first, NOW + 3_000);
    expect(extended.session.endsAtMs).toBe(NOW + 360_000);
    const nextPhase = popupView(running(57_500, "short_break"), first, NOW + 3_000);
    expect(nextPhase.session).toMatchObject({ phase: "short_break", endsAtMs: NOW + 60_500 });
  });

  it("holds the ended phase until the app publishes the next one", () => {
    const ended = popupView(running(1_000), null, NOW);
    const changing = popupView(answer({ app: "changing" }), ended, NOW + 2_000);
    expect(changing.session).toEqual(ended.session);
    expect(remainingMsAt(changing.session, NOW + 2_000)).toBe(0);
    expect(popupView(answer({ app: "changing" }), null, NOW).session).toEqual({ kind: "idle" });
  });

  it("freezes the time of a paused session", () => {
    const view = popupView(
      answer({
        app: "session",
        session: { phase: "focus", paused: true, remainingMs: 90_000, totalMs: 1_500_000 },
      }),
      null,
      NOW,
    );
    expect(remainingMsAt(view.session, NOW + 60_000)).toBe(90_000);
  });

  it("formats times and clamps the ring", () => {
    expect(formatCountdown(0)).toBe("0:00");
    expect(formatCountdown(59_001)).toBe("1:00");
    expect(formatCountdown(1_499_000)).toBe("24:59");
    expect(formatCountdown(3_725_000)).toBe("1:02:05");
    expect(ringFraction(2_000, 1_000)).toBe(1);
    expect(ringFraction(2_000, 0)).toBe(0);
  });

  it("uses Spanish for every Spanish tag and English for the rest", () => {
    expect(messagesFor("es")).toBe(es);
    expect(messagesFor("fr-FR")).toBe(en);
    expect(messagesFor(undefined)).toBe(en);
  });
});
