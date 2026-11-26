import { describe, expect, it } from "vitest";
import { translateFromCatalog } from "$lib/i18n/translator.svelte";
import { invitationNoticeText, joinedNoticeText } from "./notification-text";

describe("invitationNoticeText", () => {
  it("names the inviter in the title and the item in the body for a contact's invitation", () => {
    const text = invitationNoticeText({ id: "a", title: "Plan", inviterName: "Ana", scopeKind: "project" }, translateFromCatalog);
    expect(text.title).toContain("Ana");
    expect(text.title).not.toContain("Plan");
    expect(text.body).toBe("Plan");
    expect(text.openLabel.length).toBeGreaterThan(0);
  });

  it("names only the kind of item when the title is missing", () => {
    const text = invitationNoticeText({ id: "a", title: null, inviterName: "Ana", scopeKind: "notes_page" }, translateFromCatalog);
    expect(text.body).toBe(translateFromCatalog("collaboration.inbox.scopeKind.notes_page"));
  });

  it("announces only the arrival when the content is hidden", () => {
    const text = invitationNoticeText({ id: "a", title: null, inviterName: null, scopeKind: null }, translateFromCatalog);
    expect(text.title).toBe(translateFromCatalog("collaboration.notify.newInvitation"));
    expect(text.body).toBe(translateFromCatalog("collaboration.notify.hiddenBody"));
  });

  it("shows nothing the sender wrote when there is no contact name", () => {
    const text = invitationNoticeText({ id: "a", title: "Plan", inviterName: null, scopeKind: "project" }, translateFromCatalog);
    expect(`${text.title} ${text.body}`).not.toContain("Plan");
  });
});

describe("joinedNoticeText", () => {
  it("says the item is ready once a join finishes", () => {
    const text = joinedNoticeText({ kind: "joined", id: "a", title: "Plan" }, true, translateFromCatalog);
    expect(text.title).toContain("Plan");
    expect(text.body).toBe("");
  });

  it("leaves the title out when this device hides notification content", () => {
    const text = joinedNoticeText({ kind: "joined", id: "a", title: "Plan" }, false, translateFromCatalog);
    expect(text.title).not.toContain("Plan");
  });
});
