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

describe("invitations inbox text", () => {
  it.each(catalogs)("names every shared scope kind and join end in %s", (_language, collaboration) => {
    for (const kind of SHARED_SCOPE_KINDS) expect(collaboration.inbox.scopeKind[kind].length).toBeGreaterThan(0);
    for (const end of JOIN_ENDS) expect(collaboration.inbox.progress[end].length).toBeGreaterThan(0);
  });

  it.each(catalogs)("keeps descriptions to one sentence in %s", (_language, collaboration) => {
    const { inbox, code, connectivity } = collaboration;
    const descriptions = [
      inbox.redeem.description,
      inbox.redeem.verificationHint,
      inbox.redeem.redeemedDescription("Ana"),
      inbox.approvals.description,
      inbox.empty.receivedDescription,
      inbox.empty.sentDescription,
      code.description,
      code.noMailbox,
      connectivity.line,
    ];
    for (const text of descriptions) expect(isOneSentence(text), text).toBe(true);
  });

  it.each(catalogs)("puts names and counts into the wording in %s", (_language, collaboration) => {
    expect(collaboration.inbox.row.from("Ana")).toContain("Ana");
    expect(collaboration.inbox.approvals.redeemedBy("Ana")).toContain("Ana");
    expect(collaboration.inbox.approvals.verification("123")).toContain("123");
    expect(collaboration.inbox.transfers.received("Ana")).toContain("Ana");
    expect(collaboration.inbox.badge(3)).toContain("3");
    expect(collaboration.notify.receivedBody("Ana", "Plan")).toContain("Plan");
    expect(collaboration.notify.joinedBody("Plan")).toContain("Plan");
  });
});
