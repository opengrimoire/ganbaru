import { describe, expect, it } from "vitest";
import {
  DEFAULT_DISTRACTIONS_CONFIG,
  DISTRACTIONS_RULE_REFUSALS,
  isProtectedDistractionsDesktopAppName,
  parseDistractionsConfig,
  parseDistractionsRulesEditOutcome,
  type DistractionsHostRule,
} from "./rules";
import nativeStoreSource from "../../../../../crates/ganbaru-distractions/src/config/store.rs?raw";

function hostRule(host: string, enabled = true): DistractionsHostRule {
  return { host, enabled };
}

describe("DEFAULT_DISTRACTIONS_CONFIG", () => {
  it("disables news and enables every other built-in category", () => {
    const disabled = DEFAULT_DISTRACTIONS_CONFIG.blockedCategories.filter((rule) => !rule.enabled);
    expect(disabled.map((rule) => rule.id)).toEqual(["news"]);
    expect(DEFAULT_DISTRACTIONS_CONFIG.blockedCategories.length).toBeGreaterThan(1);
  });

  it("enables every built-in category of apps", () => {
    expect(DEFAULT_DISTRACTIONS_CONFIG.blockedAppCategories.map((rule) => rule.id))
      .toEqual(DEFAULT_DISTRACTIONS_CONFIG.blockedCategories.map((rule) => rule.id));
    expect(DEFAULT_DISTRACTIONS_CONFIG.blockedAppCategories.every((rule) => rule.enabled)).toBe(true);
  });
});

describe("isProtectedDistractionsDesktopAppName", () => {
  it("recognizes protected Ganbaru app names", () => {
    expect(isProtectedDistractionsDesktopAppName("Ganbaru")).toBe(true);
    expect(isProtectedDistractionsDesktopAppName("ganbaru")).toBe(true);
    expect(isProtectedDistractionsDesktopAppName("org.opengrimoire.ganbaru")).toBe(true);
    expect(isProtectedDistractionsDesktopAppName("org.opengrimoire.ganbaru.dev")).toBe(true);
    expect(isProtectedDistractionsDesktopAppName("Steam")).toBe(false);
  });

  it("recognizes protected system app and runtime names", () => {
    expect(isProtectedDistractionsDesktopAppName("Terminal")).toBe(true);
    expect(isProtectedDistractionsDesktopAppName("System Monitor")).toBe(true);
    expect(isProtectedDistractionsDesktopAppName("gnome-shell")).toBe(true);
    expect(isProtectedDistractionsDesktopAppName("python3.12")).toBe(true);
    expect(isProtectedDistractionsDesktopAppName("explorer.exe")).toBe(true);
    expect(isProtectedDistractionsDesktopAppName("tmux")).toBe(true);
    expect(isProtectedDistractionsDesktopAppName("  system   monitor ")).toBe(true);
    expect(isProtectedDistractionsDesktopAppName("Discord")).toBe(false);
  });
});

describe("parseDistractionsConfig", () => {
  function nativeRules(): Record<string, unknown> {
    return JSON.parse(JSON.stringify({
      ...DEFAULT_DISTRACTIONS_CONFIG,
      mode: "whitelist",
      allowedHosts: [hostRule("docs.rs"), hostRule("example.com", false)],
      desktop: { ...DEFAULT_DISTRACTIONS_CONFIG.desktop, blockedApps: [{ identity: "steam", name: "Steam", enabled: true, matchNames: ["Steam", "steamwebhelper"] }] },
      limits: {
        enabled: false,
        items: [{
          id: "video", name: "Video", enabled: true, minutesPerDay: null, minutesPerWeek: 120, categories: ["streaming"], ownerCategory: null,
          entries: [{
            id: "tube", name: null, color: 3, websiteHost: "youtube.com", mobileAppName: null,
            mobileAppPackage: null, desktopAppName: null, desktopAppMatchNames: [],
          }],
        }],
      },
    })) as Record<string, unknown>;
  }

  it("keeps every section of the assembled native rules", () => {
    const parsed = parseDistractionsConfig(nativeRules());
    expect(parsed.mode).toBe("whitelist");
    expect(parsed.allowedHosts).toEqual([hostRule("docs.rs"), hostRule("example.com", false)]);
    expect(parsed.desktop.blockedApps).toEqual([{ identity: "steam", name: "Steam", enabled: true, matchNames: ["Steam", "steamwebhelper"] }]);
    expect(parsed.limits.enabled).toBe(false);
    expect(parsed.limits.items[0]).toMatchObject({ id: "video", minutesPerDay: null, minutesPerWeek: 120 });
    expect(parsed.limits.items[0]?.entries[0]).toMatchObject({ id: "tube", color: 3, websiteHost: "youtube.com" });
    expect(parsed.blockedCategories).toEqual(DEFAULT_DISTRACTIONS_CONFIG.blockedCategories);
  });

  it("keeps allowed hosts, exceptions, and disabled rows as the native rules list them", () => {
    const parsed = parseDistractionsConfig({
      ...nativeRules(),
      exceptionHosts: [hostRule("music.youtube.com", false)],
      allowedHosts: [hostRule("github.com")],
    });
    expect(parsed.exceptionHosts).toEqual([hostRule("music.youtube.com", false)]);
    expect(parsed.allowedHosts).toEqual([hostRule("github.com")]);
  });

  it("keeps desktop rows that share a name apart by their stored identity and skips only empty identities", () => {
    const byteOrderMark = String.fromCodePoint(0xfeff);
    const row = (identity: string, name: string) => ({ identity, name, enabled: true, matchNames: [name] });
    const { desktop } = parseDistractionsConfig({
      ...nativeRules(),
      desktop: {
        ...DEFAULT_DISTRACTIONS_CONFIG.desktop,
        blockedApps: [
          row("first", "Steam"),
          row("Second  Row", "steam"),
          row(byteOrderMark, "Discord"),
          row("", "Spotify"),
        ],
      },
    });
    expect(desktop.blockedApps.map((rule) => rule.identity)).toEqual(["first", "Second  Row", byteOrderMark]);
  });

  it("keeps the apps of custom categories and exceptions, and the categories of a limit", () => {
    const phone = { platform: "mobile", identity: "com.example.game", name: "Game", matchNames: [] };
    const desktop = { platform: "desktop", identity: "steam", name: "Steam", matchNames: ["steam"] };
    const parsed = parseDistractionsConfig({
      ...nativeRules(),
      blockedAppCategories: [{ id: "gaming", enabled: false }],
      customCategoryStacks: [{ id: "mine", name: "Mine", enabled: true, hosts: [], apps: [phone, desktop, { ...phone, identity: "" }] }],
      exceptionApps: [phone],
    });
    expect(parsed.blockedAppCategories).toEqual([{ id: "gaming", enabled: false }]);
    expect(parsed.customCategoryStacks[0]?.apps).toEqual([phone, desktop]);
    expect(parsed.exceptionApps).toEqual([phone]);
    expect(parsed.limits.items[0]?.categories).toEqual(["streaming"]);
  });

  it("shows a color outside the palette as no color", () => {
    const rules = nativeRules();
    const limits = rules.limits as { items: { entries: { color: number }[] }[] };
    limits.items[0]!.entries[0]!.color = 9_999;
    expect(parseDistractionsConfig(rules).limits.items[0]?.entries[0]?.color).toBeNull();
  });

  it("refuses rows with a wrong type instead of dropping them", () => {
    for (const broken of [
      { blockedHosts: ["reddit.com"] },
      { exceptionHosts: [{ host: "reddit.com" }] },
      { blockedCategories: [{ id: "unknown", enabled: true }] },
      { customCategoryStacks: [{ id: "a", name: "A", enabled: true, apps: [] }] },
      { customCategoryStacks: [{ id: "a", name: "A", enabled: true, hosts: [] }] },
      { blockedAppCategories: undefined },
      { exceptionApps: [{ platform: "tv", identity: "a", name: "A", matchNames: [] }] },
      { desktop: { ...DEFAULT_DISTRACTIONS_CONFIG.desktop, blockedApps: [{ name: "Steam", enabled: true, matchNames: [] }] } },
      { mobile: { ...DEFAULT_DISTRACTIONS_CONFIG.mobile, blockedApps: [{ name: "YouTube", enabled: true }] } },
      { limits: { enabled: true, items: [{ id: "a", name: "A", enabled: true, minutesPerDay: 1.5, minutesPerWeek: null, entries: [], categories: [], ownerCategory: null }] } },
      { limits: { enabled: true, items: [{ id: "a", name: "A", enabled: true, minutesPerDay: 60, minutesPerWeek: null, entries: [], categories: [] }] } },
    ]) {
      expect(() => parseDistractionsConfig({ ...nativeRules(), ...broken })).toThrow();
    }
  });

  it("refuses responses with a missing section or switch instead of showing defaults", () => {
    for (const broken of [
      null,
      { ...nativeRules(), mode: "allow" },
      { ...nativeRules(), blockDuringFocus: "yes" },
      { ...nativeRules(), blockedHosts: undefined },
      { ...nativeRules(), desktop: { ...DEFAULT_DISTRACTIONS_CONFIG.desktop, pauseDuringFocusPause: undefined } },
      { ...nativeRules(), mobile: [] },
      { ...nativeRules(), limits: { enabled: true } },
    ]) {
      expect(() => parseDistractionsConfig(broken)).toThrow();
    }
  });
});

describe("parseDistractionsRulesEditOutcome", () => {
  it("reads saved rules and every native refusal code", () => {
    const nativeConfig: unknown = JSON.parse(JSON.stringify(DEFAULT_DISTRACTIONS_CONFIG));
    expect(parseDistractionsRulesEditOutcome({ status: "saved", config: nativeConfig }))
      .toEqual({ status: "saved", config: DEFAULT_DISTRACTIONS_CONFIG });
    const codeBody = /pub fn code\(self\)[^{]*\{([\s\S]*?)\n {4}\}/.exec(nativeStoreSource)?.[1] ?? "";
    const nativeCodes = [...codeBody.matchAll(/=> "([^"]+)"/g)].map((match) => match[1]);
    expect(nativeCodes.length).toBeGreaterThan(0);
    expect([...DISTRACTIONS_RULE_REFUSALS].sort()).toEqual([...nativeCodes].sort());
    for (const reason of nativeCodes) {
      expect(parseDistractionsRulesEditOutcome({ status: "refused", reason })).toEqual({ status: "refused", reason });
    }
  });

  it("rejects unknown statuses, unknown reasons, and saved outcomes without valid rules", () => {
    expect(() => parseDistractionsRulesEditOutcome({ status: "refused", reason: "nope" })).toThrow();
    expect(() => parseDistractionsRulesEditOutcome({ status: "applied", config: DEFAULT_DISTRACTIONS_CONFIG })).toThrow();
    expect(() => parseDistractionsRulesEditOutcome({ status: "saved" })).toThrow();
  });
});
