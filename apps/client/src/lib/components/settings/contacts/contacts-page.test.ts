import { describe, expect, it } from "vitest";
import type { ReceivedInvitation } from "$lib/api/collaboration";
import { contactsPageRows, isFinished } from "./contacts-page";

const NOW = Date.parse("2026-11-20T12:00:00.000Z");
const LATER = "2026-11-25T12:00:00.000Z";
const PAST = "2026-11-19T12:00:00.000Z";

function invitation(partial: Partial<ReceivedInvitation> & { id: string }): ReceivedInvitation {
  return {
    title: "Plan",
    inviterKey: "key",
    inviterName: "Ana",
    scopeKind: "project",
    capabilities: [],
    accessEndsAt: null,
    expiresAt: LATER,
    state: "pending",
    ...partial,
  } as ReceivedInvitation;
}

function rowsFor(invitations: ReceivedInvitation[]) {
  return contactsPageRows({ invitations, approvals: [], transfers: [] }, [], NOW);
}

describe("contactsPageRows", () => {
  it("lists nothing before the inbox was read", () => {
    expect(Object.values(contactsPageRows(null, [], NOW)).every((rows) => rows.length === 0)).toBe(true);
  });

  it("keeps an open invitation apart from what others share", () => {
    const rows = rowsFor([invitation({ id: "open" })]);
    expect(rows.invitations.map((row) => row.id)).toEqual(["open"]);
    expect(rows.shared).toEqual([]);
  });

  it("keeps an expired invitation to dismiss and drops one this person declined", () => {
    const rows = rowsFor([invitation({ id: "expired", expiresAt: PAST }), invitation({ id: "declined", state: "declined" })]);
    expect(rows.invitations).toEqual([]);
    expect(rows.shared.map((row) => row.id)).toEqual(["expired"]);
    expect(rows.shared.every(isFinished)).toBe(true);
  });
});
