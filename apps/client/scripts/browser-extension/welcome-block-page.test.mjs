import { describe, expect, it } from "vitest";

import { blockedView } from "../../../../extensions/chromium/blocked-view.js";
import { messagesFor } from "../../../../extensions/chromium/messages.js";
import { distractions as distractionsEnglish } from "../../src/lib/i18n/messages/en/settings/distractions.ts";
import { titleBar as titleBarEnglish } from "../../src/lib/i18n/messages/en/title-bar.ts";
import { vaultSetup as setupEnglish } from "../../src/lib/i18n/messages/en/vault.ts";
import { distractions as distractionsSpanish } from "../../src/lib/i18n/messages/es/settings/distractions.ts";
import { titleBar as titleBarSpanish } from "../../src/lib/i18n/messages/es/title-bar.ts";
import { vaultSetup as setupSpanish } from "../../src/lib/i18n/messages/es/vault.ts";

describe.each([
  ["en-US", setupEnglish, distractionsEnglish, titleBarEnglish],
  ["es-MX", setupSpanish, distractionsSpanish, titleBarSpanish],
])("block page of the welcome scenes in %s", (locale, setup, distractions, titleBar) => {
  const messages = messagesFor(locale);
  const { blocker, ownLimits } = setup;
  const category = distractions.browser.categoryLabel.socialMedia;

  it.each([
    ["focus", 5_400, blocker.focusLeft(ownLimits.time(1, 30))],
    ["focus", 1_500, blocker.focusLeft(ownLimits.time(0, 25))],
    ["short_break", 300, blocker.breakLeft(ownLimits.time(0, 5))],
    ["long_break", 900, blocker.breakLeft(ownLimits.time(0, 15))],
  ])("says what the extension says during a %s with %i seconds left", (phase, remainingSeconds, detail) => {
    const state = {
      host: "www.y.com",
      matchedRuleName: "category:Social media",
      blockSource: { kind: "category", id: "social-media" },
      phase,
      remainingSeconds,
    };
    expect(blockedView(state, messages)).toEqual({
      title: blocker.blockedAs("y.com", category),
      copy: blocker.encouragement,
      detail,
    });
  });

  it("says what the extension says once a day's limit runs out", () => {
    const state = {
      host: "www.y.com",
      matchedRuleName: "daily limit: Social media",
      blockSource: { kind: "limit", name: "Social media", category: "social-media", period: "day", limitSeconds: 3_600 },
    };
    expect(blockedView(state, messages)).toEqual({
      title: blocker.limitReached("y.com", category),
      copy: blocker.limitReturn(ownLimits.time(1, 0)),
      detail: null,
    });
  });

  it("names the page's button as the extension does", () => {
    expect(titleBar.tab.closeTab).toBe(messages.closeTab);
  });
});
