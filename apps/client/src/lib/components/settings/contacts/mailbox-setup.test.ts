import { describe, expect, it } from "vitest";
import {
  INITIAL_MAILBOX_SETUP,
  mailboxErrorMessage,
  mailboxRetryFor,
  mailboxSetupBusy,
  transitionMailboxSetup,
  type MailboxCreateRequest,
  type MailboxSetupRead,
  type MailboxSetupState,
} from "./mailbox-setup";

const RELAY = "relay.example:7443";
const VAULT_RELAY = "vault-relay.example:7443";
const NONE: MailboxSetupState = { phase: "none", vaultRelay: null, refreshing: null };
const OFFERED: MailboxSetupState = { phase: "none", vaultRelay: VAULT_RELAY, refreshing: null };
const NO_MAILBOX: MailboxSetupRead = { mailbox: null, vaultRelay: null };
const MAILBOX: MailboxSetupRead = { mailbox: { relayAddress: RELAY }, vaultRelay: null };
const VAULT: MailboxCreateRequest = { kind: "vaultRelay" };

function withCode(code: string): MailboxCreateRequest {
  return { kind: "code", code };
}

describe("transitionMailboxSetup", () => {
  it("settles a read into none, with or without the vault relay, or exists", () => {
    expect(transitionMailboxSetup(INITIAL_MAILBOX_SETUP, { type: "readSucceeded", token: 0, read: NO_MAILBOX })).toEqual(NONE);
    expect(transitionMailboxSetup(INITIAL_MAILBOX_SETUP, { type: "readSucceeded", token: 0, read: { mailbox: null, vaultRelay: VAULT_RELAY } }))
      .toEqual(OFFERED);
    expect(transitionMailboxSetup(INITIAL_MAILBOX_SETUP, { type: "readSucceeded", token: 0, read: MAILBOX }))
      .toEqual({ phase: "exists", relayAddress: RELAY, created: false, refreshing: null });
  });

  it("ignores a read result for an older token", () => {
    const newer = transitionMailboxSetup(INITIAL_MAILBOX_SETUP, { type: "read", token: 2 });
    expect(transitionMailboxSetup(newer, { type: "readSucceeded", token: 0, read: NO_MAILBOX })).toBe(newer);
    expect(transitionMailboxSetup(newer, { type: "readFailed", token: 0, error: "failed" })).toBe(newer);
    expect(transitionMailboxSetup(newer, { type: "readFailed", token: 2, error: "failed" })).toEqual({ phase: "loadFailed", error: "failed" });
  });

  it("creates with the trimmed code and reads again under the new token once it succeeds, marking the mailbox as just created", () => {
    const creating = transitionMailboxSetup(NONE, { type: "create", token: 3, request: withCode("  ganbaru-relay:abc \n") });
    expect(creating).toEqual({ phase: "creating", token: 3, request: withCode("ganbaru-relay:abc"), vaultRelay: null });
    expect(mailboxSetupBusy(creating)).toBe(true);
    const reading = transitionMailboxSetup(creating, { type: "createSucceeded", token: 3, readToken: 4 });
    expect(reading).toEqual({ phase: "loading", token: 4, afterCreate: true });
    expect(transitionMailboxSetup(reading, { type: "readSucceeded", token: 4, read: MAILBOX }))
      .toEqual({ phase: "exists", relayAddress: RELAY, created: true, refreshing: null });
  });

  it("creates on the vault relay only while a read offered it, and keeps it on screen while the create runs", () => {
    expect(transitionMailboxSetup(NONE, { type: "create", token: 1, request: VAULT })).toBe(NONE);
    const creating = transitionMailboxSetup(OFFERED, { type: "create", token: 1, request: VAULT });
    expect(creating).toEqual({ phase: "creating", token: 1, request: VAULT, vaultRelay: VAULT_RELAY });
    const failed = transitionMailboxSetup(creating, { type: "createFailed", token: 1, error: "relay_unavailable" });
    expect(failed).toEqual({ phase: "createFailed", request: VAULT, error: "relay_unavailable", vaultRelay: VAULT_RELAY, refreshing: null });
    expect(transitionMailboxSetup(failed, { type: "create", token: 2, request: VAULT }))
      .toEqual({ phase: "creating", token: 2, request: VAULT, vaultRelay: VAULT_RELAY });
    // A code still works beside the offered vault relay.
    expect(transitionMailboxSetup(failed, { type: "create", token: 3, request: withCode("code") }))
      .toEqual({ phase: "creating", token: 3, request: withCode("code"), vaultRelay: VAULT_RELAY });
  });

  it("refuses a blank code and a create outside none or a failed create", () => {
    expect(transitionMailboxSetup(NONE, { type: "create", token: 1, request: withCode("   ") })).toBe(NONE);
    const exists: MailboxSetupState = { phase: "exists", relayAddress: RELAY, created: false, refreshing: null };
    expect(transitionMailboxSetup(exists, { type: "create", token: 1, request: withCode("code") })).toBe(exists);
    expect(transitionMailboxSetup(INITIAL_MAILBOX_SETUP, { type: "create", token: 1, request: withCode("code") })).toBe(INITIAL_MAILBOX_SETUP);
    const creating = transitionMailboxSetup(OFFERED, { type: "create", token: 1, request: withCode("code") });
    expect(transitionMailboxSetup(creating, { type: "create", token: 2, request: withCode("other") })).toBe(creating);
    expect(transitionMailboxSetup(creating, { type: "create", token: 2, request: VAULT })).toBe(creating);
  });

  it("keeps the sent code on a failed create and lets it run again", () => {
    const creating = transitionMailboxSetup(NONE, { type: "create", token: 1, request: withCode("code") });
    const failed = transitionMailboxSetup(creating, { type: "createFailed", token: 1, error: "relay_unavailable" });
    expect(failed).toEqual({ phase: "createFailed", request: withCode("code"), error: "relay_unavailable", vaultRelay: null, refreshing: null });
    expect(mailboxSetupBusy(failed)).toBe(false);
    expect(transitionMailboxSetup(failed, { type: "create", token: 2, request: withCode("code") }))
      .toEqual({ phase: "creating", token: 2, request: withCode("code"), vaultRelay: null });
  });

  it("drops a create failure once the code field changes, keeping the vault relay and a refresh that runs", () => {
    const failed: MailboxSetupState = { phase: "createFailed", request: VAULT, error: "relay_unavailable", vaultRelay: VAULT_RELAY, refreshing: 7 };
    expect(transitionMailboxSetup(failed, { type: "edited" })).toEqual({ phase: "none", vaultRelay: VAULT_RELAY, refreshing: 7 });
    expect(transitionMailboxSetup(NONE, { type: "edited" })).toBe(NONE);
    const creating = transitionMailboxSetup(NONE, { type: "create", token: 1, request: withCode("code") });
    expect(transitionMailboxSetup(creating, { type: "edited" })).toBe(creating);
  });

  it("ignores a create result for another token", () => {
    const creating = transitionMailboxSetup(NONE, { type: "create", token: 5, request: withCode("code") });
    expect(transitionMailboxSetup(creating, { type: "createSucceeded", token: 4, readToken: 6 })).toBe(creating);
    expect(transitionMailboxSetup(creating, { type: "createFailed", token: 4, error: "failed" })).toBe(creating);
    expect(transitionMailboxSetup(NONE, { type: "createFailed", token: 5, error: "failed" })).toBe(NONE);
  });

  it("keeps a running create when a change event asks for a read", () => {
    const creating = transitionMailboxSetup(NONE, { type: "create", token: 1, request: withCode("code") });
    expect(transitionMailboxSetup(creating, { type: "read", token: 2 })).toBe(creating);
    const failed: MailboxSetupState = { phase: "createFailed", request: withCode("code"), error: "mailbox_exists", vaultRelay: null, refreshing: null };
    expect(transitionMailboxSetup(failed, { type: "read", token: 2 })).toEqual({ phase: "loading", token: 2, afterCreate: false });
  });
});

describe("background refresh", () => {
  const FAILED: MailboxSetupState = { phase: "createFailed", request: withCode("code"), error: "relay_unavailable", vaultRelay: null, refreshing: null };
  const EXISTS: MailboxSetupState = { phase: "exists", relayAddress: RELAY, created: false, refreshing: null };

  it("keeps the form, its failure, and the relay line while a refresh runs and after an unchanged answer", () => {
    const none = transitionMailboxSetup(NONE, { type: "refresh", token: 2 });
    expect(none).toEqual({ ...NONE, refreshing: 2 });
    expect(transitionMailboxSetup(none, { type: "refreshSucceeded", token: 2, read: NO_MAILBOX })).toEqual(NONE);
    const failed = transitionMailboxSetup(FAILED, { type: "refresh", token: 3 });
    expect(failed).toEqual({ ...FAILED, refreshing: 3 });
    expect(transitionMailboxSetup(failed, { type: "refreshSucceeded", token: 3, read: NO_MAILBOX })).toEqual(FAILED);
    const exists = transitionMailboxSetup(EXISTS, { type: "refresh", token: 4 });
    expect(transitionMailboxSetup(exists, { type: "refreshSucceeded", token: 4, read: MAILBOX })).toEqual(EXISTS);
  });

  it("takes a vault relay that appeared or went away without dropping the form or its failure", () => {
    const none = transitionMailboxSetup(NONE, { type: "refresh", token: 1 });
    expect(transitionMailboxSetup(none, { type: "refreshSucceeded", token: 1, read: { mailbox: null, vaultRelay: VAULT_RELAY } })).toEqual(OFFERED);
    const failed = transitionMailboxSetup({ ...FAILED, vaultRelay: VAULT_RELAY }, { type: "refresh", token: 2 });
    expect(transitionMailboxSetup(failed, { type: "refreshSucceeded", token: 2, read: NO_MAILBOX })).toEqual(FAILED);
  });

  it("follows a mailbox that appeared or went away", () => {
    const failed = transitionMailboxSetup(FAILED, { type: "refresh", token: 1 });
    expect(transitionMailboxSetup(failed, { type: "refreshSucceeded", token: 1, read: MAILBOX })).toEqual(EXISTS);
    const exists = transitionMailboxSetup(EXISTS, { type: "refresh", token: 2 });
    expect(transitionMailboxSetup(exists, { type: "refreshSucceeded", token: 2, read: { mailbox: null, vaultRelay: VAULT_RELAY } })).toEqual(OFFERED);
  });

  it("keeps the view on a failed refresh and drops a result for an older refresh", () => {
    const first = transitionMailboxSetup(EXISTS, { type: "refresh", token: 1 });
    const second = transitionMailboxSetup(first, { type: "refresh", token: 2 });
    expect(transitionMailboxSetup(second, { type: "refreshSucceeded", token: 1, read: NO_MAILBOX })).toBe(second);
    expect(transitionMailboxSetup(second, { type: "refreshFailed", token: 2 })).toEqual(EXISTS);
  });

  it("keeps the just created mark and takes a new relay address through a refresh", () => {
    const created: MailboxSetupState = { ...EXISTS, created: true };
    const refreshing = transitionMailboxSetup(created, { type: "refresh", token: 1 });
    expect(transitionMailboxSetup(refreshing, { type: "refreshSucceeded", token: 1, read: { mailbox: { relayAddress: "other.example:7443" }, vaultRelay: null } }))
      .toEqual({ phase: "exists", relayAddress: "other.example:7443", created: true, refreshing: null });
  });

  it("leaves a running create or read alone and turns a failed read into a new read", () => {
    const creating = transitionMailboxSetup(NONE, { type: "create", token: 1, request: withCode("code") });
    expect(transitionMailboxSetup(creating, { type: "refresh", token: 2 })).toBe(creating);
    const refreshing = transitionMailboxSetup(NONE, { type: "refresh", token: 3 });
    const started = transitionMailboxSetup(refreshing, { type: "create", token: 4, request: withCode("code") });
    expect(transitionMailboxSetup(started, { type: "refreshSucceeded", token: 3, read: NO_MAILBOX })).toBe(started);
    expect(transitionMailboxSetup(INITIAL_MAILBOX_SETUP, { type: "refresh", token: 5 })).toBe(INITIAL_MAILBOX_SETUP);
    expect(transitionMailboxSetup({ phase: "loadFailed", error: "failed" }, { type: "refresh", token: 6 })).toEqual({ phase: "loading", token: 6, afterCreate: false });
  });
});

describe("mailboxRetryFor", () => {
  it("reads again when the mailbox or the vault relay changed under the create, asks for a new code when it does not decode, and creates again otherwise", () => {
    expect(mailboxRetryFor("mailbox_exists")).toBe("read");
    expect(mailboxRetryFor("refused")).toBe("read");
    expect(mailboxRetryFor("no_vault_relay")).toBe("read");
    expect(mailboxRetryFor("not_permitted")).toBe("read");
    expect(mailboxRetryFor("invalid_code")).toBe("none");
    expect(mailboxRetryFor("relay_unavailable")).toBe("create");
    expect(mailboxRetryFor("key_unavailable")).toBe("create");
    expect(mailboxRetryFor("failed")).toBe("create");
  });
});

describe("mailboxErrorMessage", () => {
  it("names the create failures, tells an unreachable vault relay from a relay a code named, and reads every other code as a plain failure", () => {
    const code = withCode("code");
    expect(mailboxErrorMessage("invalid_code", code)).toBe("invalid_code");
    expect(mailboxErrorMessage("mailbox_exists", code)).toBe("mailbox_exists");
    expect(mailboxErrorMessage("refused", code)).toBe("refused");
    expect(mailboxErrorMessage("relay_unavailable", code)).toBe("relay_unavailable");
    expect(mailboxErrorMessage("relay_unavailable", VAULT)).toBe("vault_relay_unavailable");
    expect(mailboxErrorMessage("no_vault_relay", VAULT)).toBe("no_vault_relay");
    expect(mailboxErrorMessage("not_permitted", VAULT)).toBe("not_permitted");
    expect(mailboxErrorMessage("desktop_only", code)).toBe("failed");
  });
});
