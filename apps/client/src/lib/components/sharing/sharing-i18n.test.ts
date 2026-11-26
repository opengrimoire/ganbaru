import { describe, expect, it } from "vitest";
import { ACCESS_LEVELS, COLLABORATION_ERROR_CODES } from "$lib/api/collaboration";
import { en } from "$lib/i18n/messages/en";
import { es } from "$lib/i18n/messages/es";

const catalogs = [
  ["English", en.collaboration.share],
  ["Spanish", es.collaboration.share],
] as const;

describe("share dialog text", () => {
  it.each(catalogs)("names and describes every access level in %s", (_language, share) => {
    for (const level of ACCESS_LEVELS) {
      expect(share.level[level].length).toBeGreaterThan(0);
      expect(share.level.summary[level].length).toBeGreaterThan(0);
    }
  });

  it.each(catalogs)("words every collaboration error code in %s", (_language, share) => {
    for (const code of COLLABORATION_ERROR_CODES) {
      expect(share.error[code].length).toBeGreaterThan(0);
    }
  });

  it.each(catalogs)("keeps each level description to one sentence in %s", (_language, share) => {
    for (const level of ACCESS_LEVELS) {
      const summary = share.level.summary[level];
      expect(summary.endsWith(".")).toBe(true);
      expect(summary.slice(0, -1)).not.toContain(". ");
    }
  });
});

describe("share dialog summary text", () => {
  it.each(catalogs)("words the first-share summary and the ownership offer in %s", (_language, share) => {
    for (const text of [share.summary.includes, share.summary.empty, share.summary.personal, share.transfer.description]) {
      expect(text.endsWith(".")).toBe(true);
      expect(text.slice(0, -1)).not.toContain(". ");
    }
    expect(share.summary.size("1 MB")).toContain("1 MB");
    expect(share.status.inheritedFrom("Garden")).toContain("Garden");
    expect(share.generalAccess.inheritNamed("Garden")).toContain("Garden");
    for (const text of [share.generalAccess.foundingRestrictedSummary, share.generalAccess.fixed, share.generalAccess.foundingBlocked, share.generalAccess.foundingClosed, share.error.child_spaces_closed]) {
      expect(text.endsWith(".")).toBe(true);
      expect(text.slice(0, -1)).not.toContain(". ");
    }
    expect(share.transfer.sent("Ana")).toContain("Ana");
  });
});
