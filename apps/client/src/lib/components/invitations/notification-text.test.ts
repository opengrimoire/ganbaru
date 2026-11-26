import { describe, expect, it } from "vitest";
import { translateFromCatalog } from "$lib/i18n/translator.svelte";
import { notificationText } from "./notification-text";

describe("notificationText", () => {
  it("names the inviter in the title and the item in the body for a contact's invitation", () => {
    const text = notificationText({ kind: "received", id: "a", title: "Plan", inviterName: "Ana" }, translateFromCatalog);
    expect(text.title).toContain("Ana");
    expect(text.title).not.toContain("Plan");
    expect(text.body).toBe("Plan");
  });

  it("shows nothing the sender wrote when the sender has no contact name", () => {
    const text = notificationText({ kind: "received", id: "a", title: "Plan", inviterName: null }, translateFromCatalog);
    expect(text.title.length).toBeGreaterThan(0);
    expect(`${text.title} ${text.body}`).not.toContain("Plan");
    expect(text.body).toBe("");
  });

  it("says the item is ready once a join finishes", () => {
    const text = notificationText({ kind: "joined", id: "a", title: "Plan" }, translateFromCatalog);
    expect(text.title).toContain("Plan");
    expect(text.body).toBe("");
  });
});
