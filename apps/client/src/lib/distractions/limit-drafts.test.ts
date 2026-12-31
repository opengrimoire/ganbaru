import { describe, expect, it } from "vitest";
import {
  distractionsLimitDraft,
  distractionsLimitEntryApps,
  distractionsLimitEntryName,
  withDistractionsLimitApp,
  withDistractionsLimitWebsites,
  withoutDistractionsLimitWebsite,
} from "./limit-drafts";
import type { DistractionsLimitEntry, DistractionsListedApp, DistractionsUsageLimit } from "./rules";

const INSTAGRAM: DistractionsListedApp = {
  platform: "mobile",
  identity: "com.instagram.android",
  name: "Instagram",
  matchNames: [],
};
const STEAM: DistractionsListedApp = { platform: "desktop", identity: "steam", name: "Steam", matchNames: ["steam"] };

const MIXED_ENTRY: DistractionsLimitEntry = {
  id: "entry-mixed",
  name: null,
  color: null,
  websiteHost: "instagram.com",
  mobileAppName: "Instagram",
  mobileAppPackage: "com.instagram.android",
  desktopAppName: null,
  desktopAppMatchNames: [],
};

const LIMIT: DistractionsUsageLimit = {
  id: "limit-1",
  name: "Instagram",
  enabled: true,
  minutesPerDay: 60,
  minutesPerWeek: 300,
  entries: [MIXED_ENTRY],
  categories: ["gaming"],
};

describe("distractions limit drafts", () => {
  it("keeps the weekly time, the categories, and every source of a stored limit", () => {
    const draft = distractionsLimitDraft(LIMIT);
    expect(draft).toMatchObject({ name: "Instagram", minutesPerDay: 60, minutesPerWeek: 300, categories: ["gaming"] });
    expect(draft.entries[0]).toMatchObject({
      id: "entry-mixed",
      websiteHost: "instagram.com",
      mobileAppPackage: "com.instagram.android",
      desktopAppName: "",
    });
  });

  it("gives each added app its own entry and color, and adds an app once", () => {
    const once = withDistractionsLimitApp(withDistractionsLimitApp([], INSTAGRAM, true), STEAM, true);
    expect(withDistractionsLimitApp(once, STEAM, true)).toEqual(once);
    expect(distractionsLimitEntryApps(once)).toEqual([INSTAGRAM, STEAM]);
    expect(new Set(once.map((entry) => entry.id)).size).toBe(2);
    expect(new Set(once.map((entry) => entry.color)).size).toBe(2);
  });

  it("finds a stored desktop app by its name in any case", () => {
    const stored = withDistractionsLimitApp([], { ...STEAM, name: "STEAM" }, true);
    expect(withDistractionsLimitApp(stored, STEAM, false)).toEqual([]);
  });

  it("keeps the website of an entry that loses its app, and drops the entry with its last source", () => {
    const { entries } = distractionsLimitDraft(LIMIT);
    const website = withDistractionsLimitApp(entries, INSTAGRAM, false);
    expect(website).toHaveLength(1);
    expect(website[0]).toMatchObject({ id: "entry-mixed", websiteHost: "instagram.com", mobileAppPackage: "" });
    expect(withoutDistractionsLimitWebsite(website, "instagram.com")).toEqual([]);
  });

  it("adds only the websites that are not counted yet", () => {
    const { entries } = distractionsLimitDraft(LIMIT);
    const hosts = withDistractionsLimitWebsites(entries, ["instagram.com", "x.com", "x.com"]).map((entry) => entry.websiteHost);
    expect(hosts).toEqual(["instagram.com", "x.com"]);
  });

  it("names a source by its own name, then its app, then its website", () => {
    expect(distractionsLimitEntryName({ ...MIXED_ENTRY, name: "Reels" })).toBe("Reels");
    expect(distractionsLimitEntryName(MIXED_ENTRY)).toBe("Instagram");
    expect(distractionsLimitEntryName({ ...MIXED_ENTRY, mobileAppName: null, websiteHost: "www.reddit.com" })).toBe("Reddit");
    expect(distractionsLimitEntryName({ ...MIXED_ENTRY, mobileAppName: null, websiteHost: null })).toBeNull();
  });
});
