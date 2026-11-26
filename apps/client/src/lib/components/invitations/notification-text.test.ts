import { describe, expect, it } from "vitest";
import { translateFromCatalog } from "$lib/i18n/translator.svelte";
import { notificationText } from "./notification-text";

describe("notificationText", () => {
  it("names the inviter and the space for a received invitation", () => {
    const text = notificationText({ kind: "received", id: "a", title: "Plan", inviterName: "Ana" }, translateFromCatalog);
    expect(text.body).toContain("Ana");
    expect(text.body).toContain("Plan");
  });

  it("does not invent a name for an unknown inviter", () => {
    const text = notificationText({ kind: "received", id: "a", title: "Plan", inviterName: null }, translateFromCatalog);
    expect(text.body).toContain("Plan");
    expect(text.body).not.toContain("null");
  });

  it("names the space for a finished join", () => {
    const text = notificationText({ kind: "joined", id: "a", title: "Plan" }, translateFromCatalog);
    expect(text.title.length).toBeGreaterThan(0);
    expect(text.body).toContain("Plan");
  });
});
