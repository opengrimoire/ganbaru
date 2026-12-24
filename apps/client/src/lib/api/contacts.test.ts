import { beforeEach, describe, expect, it, vi } from "vitest";

const invokeMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...(args as [string, unknown])),
}));

beforeEach(() => {
  vi.resetModules();
  invokeMock.mockReset();
});

const identity = {
  publicKey: "a".repeat(43),
  contactId: "person:abcdefghijklmnopqrstuvwxyz012345",
  cardRevision: 2,
  privateKeyAvailable: true,
};

const contact = {
  id: "contact-1",
  publicKey: "b".repeat(43),
  displayName: "Ada",
  fullName: "Ada Lovelace",
  color: 7,
  state: "active",
  inviteTrust: "seven_days",
  inviteTrustExpiresAt: "2026-10-15T10:00:00.000Z",
  messageTrust: "not_allowed",
  messageTrustExpiresAt: null,
  acceptedAt: "2026-10-08T10:00:00.000Z",
  blockedAt: null,
  revision: 1,
  createdAt: "2026-10-08T10:00:00.000Z",
  updatedAt: "2026-10-08T10:00:00.000Z",
};

const request = {
  id: "request-1",
  direction: "sent",
  publicKey: "c".repeat(43),
  contactId: "person:zyxwvutsrqponmlkjihgfedcba543210",
  displayName: "Grace",
  fullName: null,
  color: 3,
  verificationCode: "ABCD-EFGH-JKMN",
  inviteTrust: "not_allowed",
  messageTrust: "once",
  state: "pending",
  expiresAt: "2026-10-15T10:00:00.000Z",
  lastAttemptAt: null,
  lastErrorCode: "recipient_unreachable",
  revision: 1,
  createdAt: "2026-10-08T10:00:00.000Z",
  updatedAt: "2026-10-08T10:00:00.000Z",
};

describe("parseContactsSnapshot", () => {
  it("accepts a full snapshot with a missing identity", async () => {
    const { parseContactsSnapshot } = await import("./contacts");
    const snapshot = parseContactsSnapshot({ identity: null, contacts: [contact], requests: [request] });
    expect(snapshot.identity).toBeNull();
    expect(snapshot.contacts[0]?.inviteTrust).toBe("seven_days");
    expect(snapshot.contacts[0]?.fullName).toBe("Ada Lovelace");
    expect(snapshot.requests[0]?.fullName).toBeNull();
    expect(snapshot.requests[0]?.lastErrorCode).toBe("recipient_unreachable");
  });

  it("reads every stored time form the native side lets through", async () => {
    const { parseContactsSnapshot } = await import("./contacts");
    for (const at of ["0000-01-01T00:00:00.000Z", "2028-02-29T23:59:59.999Z", "9999-12-31T23:59:59.999Z"]) {
      const snapshot = parseContactsSnapshot({
        identity,
        contacts: [{ ...contact, createdAt: at, updatedAt: at }],
        requests: [{ ...request, expiresAt: at, createdAt: at, updatedAt: at }],
      });
      expect(snapshot.requests[0]?.createdAt).toBe(at);
    }
  });

  it("refuses the stored time forms the native side filters out", async () => {
    const { parseContactsSnapshot } = await import("./contacts");
    for (const at of ["+10000-01-01T00:00:00.000Z", "2026-10-22T10:51:60.000Z", "z".repeat(24)]) {
      expect(() => parseContactsSnapshot({ identity, contacts: [], requests: [{ ...request, createdAt: at }] })).toThrow();
    }
  });

  it("rejects trust scopes, states, and colors outside the contract", async () => {
    const { parseContactsSnapshot } = await import("./contacts");
    expect(() => parseContactsSnapshot({ identity, contacts: [{ ...contact, inviteTrust: "forever" }], requests: [] })).toThrow();
    expect(() => parseContactsSnapshot({ identity, contacts: [{ ...contact, state: "muted" }], requests: [] })).toThrow();
    expect(() => parseContactsSnapshot({ identity, contacts: [{ ...contact, color: 32 }], requests: [] })).toThrow();
    expect(() => parseContactsSnapshot({ identity, contacts: [{ ...contact, fullName: 7 }], requests: [] })).toThrow();
    expect(() => parseContactsSnapshot({ identity, contacts: [], requests: [{ ...request, direction: "both" }] })).toThrow();
  });
});

describe("parseLocalContactCard", () => {
  it("keeps the card absent while the private key is missing", async () => {
    const { parseLocalContactCard } = await import("./contacts");
    const view = parseLocalContactCard({ identity: { ...identity, privateKeyAvailable: false }, card: null });
    expect(view.card).toBeNull();
    expect(view.identity.privateKeyAvailable).toBe(false);
  });

  it("validates the QR grid the same way pairing invitations do", async () => {
    const { parseLocalContactCard } = await import("./contacts");
    const card = {
      text: "GANB-abc",
      qr: { width: 2, modules: [true, false, false, true] },
      verificationCode: "ABCD-EFGH-JKMN",
      displayName: "Ada",
      color: 7,
      endpointHint: "",
      hasMailbox: true,
    };
    expect(parseLocalContactCard({ identity, card }).card?.qr.width).toBe(2);
    expect(() => parseLocalContactCard({ identity, card: { ...card, qr: { width: 2, modules: [true] } } })).toThrow();
  });
});

describe("normalizeContactsError", () => {
  it("keeps known codes and folds everything else into failed", async () => {
    const { ContactsError, normalizeContactsError } = await import("./contacts");
    expect(normalizeContactsError({ code: "card_revoked", message: "stale" })).toMatchObject({ code: "card_revoked", message: "stale" });
    expect(normalizeContactsError({ code: "teapot", message: "no" }).code).toBe("failed");
    expect(normalizeContactsError(new Error("boom")).code).toBe("failed");
    expect(normalizeContactsError("plain").message).toBe("plain");
    expect(normalizeContactsError({ code: "read_only", message: "ro" }).code).toBe("failed");
    const typed = new ContactsError("identity_unavailable", "pending");
    expect(normalizeContactsError(typed)).toBe(typed);
  });
});

describe("command wrappers", () => {
  it("wraps rejected invocations in a ContactsError", async () => {
    invokeMock.mockRejectedValue({ code: "recipient_unreachable", message: "offline" });
    const { ContactsError, sendContactRequest } = await import("./contacts");
    await expect(sendContactRequest("GANB-x", { inviteTrust: "once", messageTrust: "not_allowed" })).rejects.toBeInstanceOf(ContactsError);
    expect(invokeMock).toHaveBeenCalledWith("contacts_send_request", {
      request: { cardText: "GANB-x", inviteTrust: "once", messageTrust: "not_allowed" },
    });
  });

  it("sends a member request by the person's key and the chosen trust", async () => {
    invokeMock.mockResolvedValue({ identity, contacts: [], requests: [] });
    const { sendMemberContactRequest } = await import("./contacts");
    await expect(sendMemberContactRequest("key-b", { inviteTrust: "until_revoked", messageTrust: "once" })).resolves.toEqual({
      identity,
      contacts: [],
      requests: [],
    });
    expect(invokeMock).toHaveBeenCalledWith("contacts_send_member_request", {
      request: { publicKey: "key-b", inviteTrust: "until_revoked", messageTrust: "once" },
    });
  });

  it("sends camera frames as plain arrays and returns the decoded text", async () => {
    invokeMock.mockResolvedValue("GANB-decoded");
    const { decodeContactCardQr } = await import("./contacts");
    await expect(decodeContactCardQr(2, 1, new Uint8Array([0, 255]))).resolves.toBe("GANB-decoded");
    expect(invokeMock).toHaveBeenCalledWith("contacts_decode_card_qr", { width: 2, height: 1, luma: [0, 255] });
  });

  it("rejects malformed snapshots from the native side", async () => {
    invokeMock.mockResolvedValue({ identity, contacts: "none", requests: [] });
    const { listContacts } = await import("./contacts");
    await expect(listContacts()).rejects.toThrow();
  });
});
