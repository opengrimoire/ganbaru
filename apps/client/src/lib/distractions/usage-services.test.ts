import { describe, expect, it } from "vitest";
import type { DistractionsLimitSourceTotal, DistractionsUsageSourceType } from "./rules";
import { distractionsUsageServiceSlots, distractionsUsageServices } from "./usage-services";

function source(sourceType: DistractionsUsageSourceType, sourceKey: string, usedSeconds: number): DistractionsLimitSourceTotal {
  return { sourceType, sourceKey, usedSeconds };
}

const NAMES = new Map([
  ["com.twitter.android", "X"],
  ["com.zhiliaoapp.musically", "TikTok"],
  ["com.amazon.mshop.android.shopping", "Amazon Shopping"],
]);

describe("usage services", () => {
  it("joins the site, the phone app, and the desktop app of one service", () => {
    const services = distractionsUsageServices([
      source("website", "x.com", 100),
      source("website", "twitter.com", 20),
      source("mobile-app", "com.twitter.android", 300),
      source("desktop-app", "discord", 50),
      source("website", "discord.com", 40),
      source("mobile-app", "com.discord", 5),
    ], NAMES);
    expect(services.map((service) => [service.key, service.label, service.usedSeconds])).toEqual([
      ["x", "X", 420],
      ["discord", "Discord", 95],
    ]);
    expect(services[0]?.sources.map((item) => [item.sourceType, item.label, item.usedSeconds])).toEqual([
      ["mobile-app", "X", 300],
      ["website", "x.com", 100],
      ["website", "twitter.com", 20],
    ]);
  });

  it("reads the service from subdomains, country suffixes, and packages without a known name", () => {
    const services = distractionsUsageServices([
      source("website", "old.reddit.com", 30),
      source("website", "www.bbc.co.uk", 20),
      source("mobile-app", "com.google.android.youtube", 10),
      source("mobile-app", "com.reddit.frontpage", 5),
    ], new Map());
    expect(services.map((service) => [service.key, service.label])).toEqual([
      ["reddit", "Reddit"],
      ["bbc", "BBC"],
      ["youtube", "YouTube"],
    ]);
  });

  it("lets an app join a site by its first word, and keeps its own name when no site matches", () => {
    const withSite = distractionsUsageServices([
      source("website", "www.amazon.com", 10),
      source("mobile-app", "com.amazon.mshop.android.shopping", 20),
    ], NAMES);
    expect(withSite.map((service) => [service.key, service.label, service.usedSeconds])).toEqual([
      ["amazon", "Amazon", 30],
    ]);
    const alone = distractionsUsageServices([source("mobile-app", "com.zhiliaoapp.musically", 20)], NAMES);
    expect(alone.map((service) => [service.key, service.label])).toEqual([["tiktok", "TikTok"]]);
  });

  it("names a known service the same from its site alone, and keeps the host of an unknown site", () => {
    const services = distractionsUsageServices([
      source("website", "www.youtube.com", 30),
      source("website", "store.steampowered.com", 20),
      source("website", "blog.example.org", 10),
    ], new Map());
    expect(services.map((service) => [service.key, service.label])).toEqual([
      ["youtube", "YouTube"],
      ["steam", "Steam"],
      ["example", "blog.example.org"],
    ]);
  });

  it("sums a repeated source and leaves out unused ones", () => {
    const services = distractionsUsageServices([
      source("website", "x.com", 10),
      source("website", "x.com", 15),
      source("website", "example.org", 0),
    ], new Map());
    expect(services).toEqual([{
      key: "x", label: "X", usedSeconds: 25,
      sources: [{ sourceType: "website", sourceKey: "x.com", label: "x.com", usedSeconds: 25 }],
    }]);
  });

  it("keeps the slot of a service when other services appear, and never shares a free slot", () => {
    const few = distractionsUsageServiceSlots(["reddit", "x"], 12);
    const many = distractionsUsageServiceSlots(["instagram", "reddit", "x", "youtube", "discord", "tiktok"], 12);
    expect(new Set(many.values()).size).toBe(6);
    expect([...few.values()].every((slot) => slot >= 0 && slot < 12)).toBe(true);
    expect(distractionsUsageServiceSlots(["x", "reddit"], 12)).toEqual(few);
    const taken = new Set([few.get("x") ?? -1]);
    expect(distractionsUsageServiceSlots(["x"], 12, taken).get("x")).not.toBe(few.get("x"));
    expect(distractionsUsageServiceSlots(["a", "b", "c"], 2).size).toBe(3);
    expect(distractionsUsageServiceSlots(["a"], 0).size).toBe(0);
  });
});
