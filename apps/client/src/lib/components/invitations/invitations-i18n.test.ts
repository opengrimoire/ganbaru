import { describe, expect, it } from "vitest";
import { JOIN_ENDS, SHARED_SCOPE_KINDS } from "$lib/api/collaboration";
import { en } from "$lib/i18n/messages/en";
import { es } from "$lib/i18n/messages/es";

const catalogs = [
  ["English", en.collaboration],
  ["Spanish", es.collaboration],
] as const;

function isOneSentence(text: string): boolean {
  return text.endsWith(".") && !text.slice(0, -1).includes(". ");
}

/** Every text a catalog section shows, with its formatters called on sample values. */
function texts(section: unknown): string[] {
  if (typeof section === "string") return [section];
  if (typeof section === "function") return [String((section as (...args: string[]) => unknown)("Ana", "Ana"))];
  if (section !== null && typeof section === "object") return Object.values(section).flatMap(texts);
  return [];
}

describe("invitations inbox text", () => {
  it.each(catalogs)("names every shared scope kind and join end in %s", (_language, collaboration) => {
    for (const kind of SHARED_SCOPE_KINDS) expect(collaboration.inbox.scopeKind[kind].length).toBeGreaterThan(0);
    for (const end of JOIN_ENDS) {
      const text = end === "refused" ? collaboration.inbox.progress.refused("Ana") : collaboration.inbox.progress[end];
      expect(text.length).toBeGreaterThan(0);
    }
  });

  it.each(catalogs)("keeps descriptions to one sentence in %s", (_language, collaboration) => {
    const { inbox, connectivity } = collaboration;
    const descriptions = [
      inbox.redeem.description,
      inbox.redeem.verificationHint,
      inbox.redeem.redeemedDescription("Ana"),
      inbox.approvals.description,
      inbox.empty.receivedDescription,
      inbox.empty.sentDescription,
      inbox.row.confirmLeaveMessage,
      inbox.transfers.confirmMessage("Plan"),
      ...Object.values(connectivity.server),
      connectivity.unknown,
      ...Object.values(connectivity.direct),
    ];
    for (const text of descriptions) expect(isOneSentence(text), text).toBe(true);
  });

  it.each(catalogs)("puts names, items, and counts into the wording in %s", (_language, collaboration) => {
    const { inbox, notify } = collaboration;
    expect(inbox.row.from("Ana")).toContain("Ana");
    expect(inbox.row.confirmLeave("Plan")).toContain("Plan");
    expect(inbox.progress.refused("Ana")).toContain("Ana");
    expect(inbox.approvals.redeemedBy("Ana", "Plan")).toMatch(/Ana.*Plan/);
    expect(inbox.approvals.undelivered("Ana")).toContain("Ana");
    expect(inbox.approvals.verification("123")).toContain("123");
    expect(inbox.transfers.received("Ana", "Plan")).toMatch(/Ana.*Plan/);
    expect(inbox.redeem.waiting("Ana")).toContain("Ana");
    expect(inbox.badge(3)).toContain("3");
    expect(notify.received("Ana")).toContain("Ana");
    expect(notify.ready("Plan")).toContain("Plan");
  });

  it("uses no internal words in the English inbox text", () => {
    const jargon = /\b(space|anchor|mailbox|redeem|scope|capabilit|lapsed)/i;
    for (const text of texts({ inbox: en.collaboration.inbox, notify: en.collaboration.notify })) expect(text).not.toMatch(jargon);
  });

  it("never offers to canjear a code in Spanish", () => {
    for (const text of texts(es.collaboration.inbox)) expect(text).not.toMatch(/canje|espacio/i);
  });
});
