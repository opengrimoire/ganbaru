import { describe, expect, it } from "vitest";

import { blockedView } from "../../../../extensions/chromium/blocked-view.js";
import { messagesFor } from "../../../../extensions/chromium/messages.js";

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
      detail: "",
    });
    expect(blockedView(blockedBy("weekly limit: Social"), en).copy).toBe("Come back next week.");
  });

  it("stays readable without a stored state", () => {
    expect(blockedView(null, en)).toMatchObject({ title: "This site is blocked", detail: "" });
  });
});
