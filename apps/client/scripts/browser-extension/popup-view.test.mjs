import { describe, expect, it } from "vitest";

import { messagesFor } from "../../../../extensions/chromium/messages.js";
import {
  formatCountdown,
  popupView,
  remainingMsAt,
  ringFraction,
  sessionLabel,
} from "../../../../extensions/chromium/popup-view.js";

const en = messagesFor("en-US");
const es = messagesFor("es-MX");
const NOW = 1_000_000;

function answer(popupState) {
  return { popupState: { app: "idle", session: null, ...popupState } };
}

function running(endsAtMs, phase = "focus") {
  return answer({
    app: "session",
    session: { phase, clock: { status: "running", endsAtMs }, totalMs: 1_500_000 },
  });
}

describe("Chromium extension popup view", () => {
  it("reports no connection without an answer or with the answer of an older host", () => {
    expect(popupView(null, null)).toEqual({ kind: "disconnected" });
    expect(popupView({ connected: true, phase: "focus" }, null))
      .toEqual({ kind: "disconnected" });
  });

  it("separates a closed app from an open one without a session", () => {
    expect(popupView(answer({ app: "closed" }), null)).toEqual({ kind: "closed" });
    expect(popupView(answer({}), null))
      .toEqual({ kind: "open", session: { kind: "idle" } });
  });

  it("counts down to the end that the app fixed and follows a real change", () => {
    const first = popupView(running(NOW + 60_000), null);
    expect(remainingMsAt(first.session, NOW)).toBe(60_000);
    expect(remainingMsAt(first.session, NOW + 3_000)).toBe(57_000);
    const extended = popupView(running(NOW + 360_000), first);
    expect(remainingMsAt(extended.session, NOW + 3_000)).toBe(357_000);
    const nextPhase = popupView(running(NOW + 60_500, "short_break"), first);
    expect(nextPhase.session).toMatchObject({ phase: "short_break", endsAtMs: NOW + 60_500 });
  });

  it("holds the ended phase until the app publishes the next one", () => {
    const ended = popupView(running(NOW + 1_000), null);
    const changing = popupView(answer({ app: "changing" }), ended);
    expect(changing.session).toEqual(ended.session);
    expect(remainingMsAt(changing.session, NOW + 2_000)).toBe(0);
    expect(popupView(answer({ app: "changing" }), null).session).toEqual({ kind: "idle" });
  });

  it("freezes the time of a paused session", () => {
    const view = popupView(
      answer({
        app: "session",
        session: {
          phase: "focus",
          clock: { status: "paused", reason: "manual", remainingMs: 90_000 },
          totalMs: 1_500_000,
        },
      }),
      null,
    );
    expect(remainingMsAt(view.session, NOW + 60_000)).toBe(90_000);
  });

  it("shows a phase that ended and waits for the user without a countdown", () => {
    const view = popupView(
      answer({
        app: "session",
        session: { phase: "short_break", clock: { status: "ended" }, totalMs: 300_000 },
      }),
      null,
    );
    expect(view.session).toEqual({ kind: "ended", phase: "short_break" });
    expect(remainingMsAt(view.session, NOW)).toBe(0);
    expect(sessionLabel(view.session, en)).toBe("Break ended");
    expect(sessionLabel({ kind: "ended", phase: "focus" }, es)).toBe("Enfoque terminado");
  });

  it("names the phase, the pause, or the missing session", () => {
    expect(sessionLabel({ kind: "idle" }, en)).toBe("No session");
    expect(sessionLabel(popupView(running(NOW + 1_000, "long_break"), null).session, en))
      .toBe("Long break");
    expect(sessionLabel({ kind: "paused", phase: "focus", remainingMs: 1, totalMs: 2 }, es))
      .toBe("En pausa");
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
