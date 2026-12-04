import { describe, expect, it } from "vitest";
import type { ScopeCode } from "$lib/api/collaboration";
import {
  defaultCodeExpiry,
  defaultCodeLifetimeMs,
  expiryAfterLevelChange,
  expiryFollowsLevel,
  isAllowedCodeExpiry,
  keptCodeExpiry,
  MAX_CODE_LIFETIME_MS,
  presetExpiry,
} from "./code-expiry";

const DAY = 86_400_000;
const NOW = Date.parse("2026-12-04T10:00:00.000Z");

function code(lifetimeMs: number, id = "a".repeat(32)): ScopeCode {
  return {
    id,
    state: "issued",
    issuedAt: "2026-12-01T10:00:00.000Z",
    expiresAt: new Date(Date.parse("2026-12-01T10:00:00.000Z") + lifetimeMs).toISOString(),
    redeemerName: null,
    capabilities: ["comment"],
    text: "GANBC-x",
  };
}

describe("code expiry defaults", () => {
  it("gives a Full access code one day and every other level a week", () => {
    expect(defaultCodeLifetimeMs("full_access")).toBe(DAY);
    expect(defaultCodeLifetimeMs("can_edit")).toBe(MAX_CODE_LIFETIME_MS);
    expect(defaultCodeLifetimeMs("can_view")).toBe(MAX_CODE_LIFETIME_MS);
  });

  it("asks for the longest lifetime as null and a day as a time", () => {
    expect(defaultCodeExpiry("can_comment", NOW)).toBeNull();
    expect(defaultCodeExpiry("full_access", NOW)).toBe("2026-12-05T10:00:00.000Z");
    expect(presetExpiry("hour", NOW)).toBe("2026-12-04T11:00:00.000Z");
    expect(presetExpiry("week", NOW)).toBeNull();
  });

  it("allows a picked time only within the next week", () => {
    expect(isAllowedCodeExpiry(NOW, NOW)).toBe(false);
    expect(isAllowedCodeExpiry(NOW + 1, NOW)).toBe(true);
    expect(isAllowedCodeExpiry(NOW + MAX_CODE_LIFETIME_MS, NOW)).toBe(true);
    expect(isAllowedCodeExpiry(NOW + MAX_CODE_LIFETIME_MS + 1, NOW)).toBe(false);
  });
});

describe("expiry after a level change", () => {
  it("follows the level while the code keeps its default lifetime", () => {
    expect(expiryFollowsLevel(code(MAX_CODE_LIFETIME_MS), "can_edit", new Set())).toBe(true);
    expect(expiryFollowsLevel(code(DAY - 40), "full_access", new Set())).toBe(true);
    expect(expiryFollowsLevel(code(3 * DAY), "can_edit", new Set())).toBe(false);
    expect(expiryFollowsLevel(code(MAX_CODE_LIFETIME_MS), "can_edit", new Set(["a".repeat(32)]))).toBe(false);
  });

  it("shortens a default expiry to a day from the code's issue when the code moves to Full access", () => {
    expect(expiryAfterLevelChange(code(MAX_CODE_LIFETIME_MS), "can_edit", "full_access", new Set())).toEqual({
      kind: "set",
      expiresAt: "2026-12-02T10:00:00.000Z",
    });
  });

  it("gives a default Full access code back the week it was signed for when the level drops", () => {
    expect(expiryAfterLevelChange(code(DAY), "full_access", "can_view", new Set())).toEqual({ kind: "set", expiresAt: "2026-12-08T10:00:00.000Z" });
  });

  it("keeps the expiry between levels that share a default", () => {
    expect(expiryAfterLevelChange(code(MAX_CODE_LIFETIME_MS), "can_view", "can_edit", new Set())).toEqual({ kind: "keep" });
  });

  it("keeps an expiry the person picked", () => {
    expect(expiryAfterLevelChange(code(3 * DAY), "can_edit", "full_access", new Set())).toEqual({ kind: "keep" });
    const picked = new Set(["a".repeat(32)]);
    expect(expiryAfterLevelChange(code(MAX_CODE_LIFETIME_MS), "can_edit", "full_access", picked)).toEqual({ kind: "keep" });
  });
});

describe("kept code expiry", () => {
  it("keeps an earlier expiry and holds a later one to the week the code was signed for", () => {
    expect(keptCodeExpiry(code(DAY), "2026-12-01T11:00:00.000Z")).toBe("2026-12-01T11:00:00.000Z");
    expect(keptCodeExpiry(code(DAY), "2026-12-10T10:00:00.000Z")).toBe("2026-12-08T10:00:00.000Z");
    expect(keptCodeExpiry(code(DAY), null)).toBe("2026-12-08T10:00:00.000Z");
  });
});
