import { describe, expect, it } from "vitest";
import type { CollaborationErrorCode } from "$lib/api/collaboration";
import {
  INITIAL_MAILBOX_SETUP,
  deliveryOffHost,
  mailboxErrorMessage,
  mailboxKept,
  mailboxRetryFor,
  mailboxSetupBusy,
  stoppedDeliveryHost,
  transitionMailboxSetup,
  type FullCopyProblem,
  type MailboxCreated,
  type MailboxCreateError,
  type MailboxCreateRequest,
  type MailboxSetupRead,
  type MailboxSetupState,
  type VaultServerOffer,
} from "./mailbox-setup";

const RELAY = "relay.example:7443";
const VAULT_RELAY: VaultServerOffer = { state: "ready", address: "vault-relay.example:7443" };
const FULL_COPY: VaultServerOffer = { state: "off", host: "home.example" };
const NONE: MailboxSetupState = { phase: "none", vaultServer: null, refreshing: null };
const OFFERED: MailboxSetupState = { phase: "none", vaultServer: VAULT_RELAY, refreshing: null };
const NO_MAILBOX: MailboxSetupRead = { mailbox: null, vaultServer: null };
const MAILBOX: MailboxSetupRead = { mailbox: { relayAddress: RELAY }, vaultServer: null };
const VAULT: MailboxCreateRequest = { kind: "vaultRelay" };
const CHECKED: MailboxCreated = { addressChecked: true, before: null };

function withCode(code: string): MailboxCreateRequest {
  return { kind: "code", code };
}

function mailboxError(code: CollaborationErrorCode): MailboxCreateError {
  return { from: "mailbox", code };
}

describe("transitionMailboxSetup", () => {
  it("settles a read into none, with or without the vault relay, or exists", () => {
    expect(transitionMailboxSetup(INITIAL_MAILBOX_SETUP, { type: "readSucceeded", token: 0, read: NO_MAILBOX })).toEqual(NONE);
    expect(transitionMailboxSetup(INITIAL_MAILBOX_SETUP, { type: "readSucceeded", token: 0, read: { mailbox: null, vaultServer: VAULT_RELAY } }))
      .toEqual(OFFERED);
    expect(transitionMailboxSetup(INITIAL_MAILBOX_SETUP, { type: "readSucceeded", token: 0, read: MAILBOX }))
      .toEqual({ phase: "exists", relayAddress: RELAY, created: null, vaultServer: null, refreshing: null });
  });

  it("ignores a read result for an older token", () => {
    const newer = transitionMailboxSetup(INITIAL_MAILBOX_SETUP, { type: "read", token: 2 });
    expect(transitionMailboxSetup(newer, { type: "readSucceeded", token: 0, read: NO_MAILBOX })).toBe(newer);
    expect(transitionMailboxSetup(newer, { type: "readFailed", token: 0, error: "failed" })).toBe(newer);
    expect(transitionMailboxSetup(newer, { type: "readFailed", token: 2, error: "failed" })).toEqual({ phase: "loadFailed", error: "failed" });
  });

  it("creates with the trimmed code and reads again under the new token once it succeeds, marking the mailbox as just created", () => {
    const creating = transitionMailboxSetup(NONE, { type: "create", token: 3, request: withCode("  ganbaru-relay:abc \n") });
    expect(creating).toEqual({ phase: "creating", token: 3, request: withCode("ganbaru-relay:abc"), vaultServer: null, mailbox: null });
    expect(mailboxSetupBusy(creating)).toBe(true);
    const reading = transitionMailboxSetup(creating, { type: "createSucceeded", token: 3, readToken: 4, created: CHECKED });
    expect(reading).toEqual({ phase: "loading", token: 4, afterCreate: CHECKED });
    expect(transitionMailboxSetup(reading, { type: "readSucceeded", token: 4, read: MAILBOX }))
      .toEqual({ phase: "exists", relayAddress: RELAY, created: CHECKED, vaultServer: null, refreshing: null });
  });

  it("creates on the vault relay only while a read offered it, and keeps it on screen while the create runs", () => {
    expect(transitionMailboxSetup(NONE, { type: "create", token: 1, request: VAULT })).toBe(NONE);
    const creating = transitionMailboxSetup(OFFERED, { type: "create", token: 1, request: VAULT });
    expect(creating).toEqual({ phase: "creating", token: 1, request: VAULT, vaultServer: VAULT_RELAY, mailbox: null });
    const failed = transitionMailboxSetup(creating, { type: "createFailed", token: 1, error: mailboxError("relay_unavailable") });
    expect(failed).toEqual({ phase: "createFailed", request: VAULT, error: mailboxError("relay_unavailable"), vaultServer: VAULT_RELAY, mailbox: null, refreshing: null });
    expect(transitionMailboxSetup(failed, { type: "create", token: 2, request: VAULT }))
      .toEqual({ phase: "creating", token: 2, request: VAULT, vaultServer: VAULT_RELAY, mailbox: null });
    // A code still works beside the offered vault relay.
    expect(transitionMailboxSetup(failed, { type: "create", token: 3, request: withCode("code") }))
      .toEqual({ phase: "creating", token: 3, request: withCode("code"), vaultServer: VAULT_RELAY, mailbox: null });
  });

  it("creates on a full copy at the trimmed address only while a read offered it, and says whether the address was checked", () => {
    const off: MailboxSetupState = { phase: "none", vaultServer: FULL_COPY, refreshing: null };
    const request: MailboxCreateRequest = { kind: "fullCopy", address: "home.example" };
    expect(transitionMailboxSetup(NONE, { type: "create", token: 1, request })).toBe(NONE);
    expect(transitionMailboxSetup(off, { type: "create", token: 1, request: VAULT })).toBe(off);
    expect(transitionMailboxSetup(off, { type: "create", token: 1, request: { kind: "fullCopy", address: "  " } })).toBe(off);
    const creating = transitionMailboxSetup(off, { type: "create", token: 1, request: { kind: "fullCopy", address: " home.example\n" } });
    expect(creating).toEqual({ phase: "creating", token: 1, request, vaultServer: FULL_COPY, mailbox: null });
    const reading = transitionMailboxSetup(creating, { type: "createSucceeded", token: 1, readToken: 2, created: { addressChecked: false, before: null } });
    expect(transitionMailboxSetup(reading, { type: "readSucceeded", token: 2, read: MAILBOX }))
      .toEqual({ phase: "exists", relayAddress: RELAY, created: { addressChecked: false, before: null }, vaultServer: null, refreshing: null });
  });

  it("repeats a create on a full copy that delivers by now", () => {
    const request: MailboxCreateRequest = { kind: "fullCopy", address: "home.example" };
    const failed: MailboxSetupState = { phase: "createFailed", request, error: mailboxError("relay_unavailable"), vaultServer: FULL_COPY, mailbox: null, refreshing: 3 };
    const ready = transitionMailboxSetup(failed, { type: "refreshSucceeded", token: 3, read: { mailbox: null, vaultServer: VAULT_RELAY } });
    expect(transitionMailboxSetup(ready, { type: "create", token: 4, request }))
      .toEqual({ phase: "creating", token: 4, request, vaultServer: VAULT_RELAY, mailbox: null });
  });

  it("refuses a blank code and a create outside none or a failed create", () => {
    expect(transitionMailboxSetup(NONE, { type: "create", token: 1, request: withCode("   ") })).toBe(NONE);
    const exists: MailboxSetupState = { phase: "exists", relayAddress: RELAY, created: null, vaultServer: null, refreshing: null };
    expect(transitionMailboxSetup(exists, { type: "create", token: 1, request: withCode("code") })).toBe(exists);
    expect(transitionMailboxSetup(INITIAL_MAILBOX_SETUP, { type: "create", token: 1, request: withCode("code") })).toBe(INITIAL_MAILBOX_SETUP);
    const creating = transitionMailboxSetup(OFFERED, { type: "create", token: 1, request: withCode("code") });
    expect(transitionMailboxSetup(creating, { type: "create", token: 2, request: withCode("other") })).toBe(creating);
    expect(transitionMailboxSetup(creating, { type: "create", token: 2, request: VAULT })).toBe(creating);
  });

  it("keeps the sent code on a failed create and lets it run again", () => {
    const creating = transitionMailboxSetup(NONE, { type: "create", token: 1, request: withCode("code") });
    const failed = transitionMailboxSetup(creating, { type: "createFailed", token: 1, error: mailboxError("relay_unavailable") });
    expect(failed).toEqual({ phase: "createFailed", request: withCode("code"), error: mailboxError("relay_unavailable"), vaultServer: null, mailbox: null, refreshing: null });
    expect(mailboxSetupBusy(failed)).toBe(false);
    expect(transitionMailboxSetup(failed, { type: "create", token: 2, request: withCode("code") }))
      .toEqual({ phase: "creating", token: 2, request: withCode("code"), vaultServer: null, mailbox: null });
  });

  it("drops a create failure once the code field changes, keeping the vault relay and a refresh that runs", () => {
    const failed: MailboxSetupState = { phase: "createFailed", request: VAULT, error: mailboxError("relay_unavailable"), vaultServer: VAULT_RELAY, mailbox: null, refreshing: 7 };
    expect(transitionMailboxSetup(failed, { type: "edited" })).toEqual({ phase: "none", vaultServer: VAULT_RELAY, refreshing: 7 });
    expect(transitionMailboxSetup(NONE, { type: "edited" })).toBe(NONE);
    const creating = transitionMailboxSetup(NONE, { type: "create", token: 1, request: withCode("code") });
    expect(transitionMailboxSetup(creating, { type: "edited" })).toBe(creating);
  });

  it("ignores a create result for another token", () => {
    const creating = transitionMailboxSetup(NONE, { type: "create", token: 5, request: withCode("code") });
    expect(transitionMailboxSetup(creating, { type: "createSucceeded", token: 4, readToken: 6, created: CHECKED })).toBe(creating);
    expect(transitionMailboxSetup(creating, { type: "createFailed", token: 4, error: mailboxError("failed") })).toBe(creating);
    expect(transitionMailboxSetup(NONE, { type: "createFailed", token: 5, error: mailboxError("failed") })).toBe(NONE);
  });

  it("keeps a running create when a change event asks for a read", () => {
    const creating = transitionMailboxSetup(NONE, { type: "create", token: 1, request: withCode("code") });
    expect(transitionMailboxSetup(creating, { type: "read", token: 2 })).toBe(creating);
    const failed: MailboxSetupState = { phase: "createFailed", request: withCode("code"), error: mailboxError("mailbox_exists"), vaultServer: null, mailbox: null, refreshing: null };
    expect(transitionMailboxSetup(failed, { type: "read", token: 2 })).toEqual({ phase: "loading", token: 2, afterCreate: null });
  });
});

describe("background refresh", () => {
  const FAILED: MailboxSetupState = { phase: "createFailed", request: withCode("code"), error: mailboxError("relay_unavailable"), vaultServer: null, mailbox: null, refreshing: null };
  const EXISTS: MailboxSetupState = { phase: "exists", relayAddress: RELAY, created: null, vaultServer: null, refreshing: null };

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
    expect(transitionMailboxSetup(none, { type: "refreshSucceeded", token: 1, read: { mailbox: null, vaultServer: VAULT_RELAY } })).toEqual(OFFERED);
    const failed = transitionMailboxSetup({ ...FAILED, vaultServer: VAULT_RELAY }, { type: "refresh", token: 2 });
    expect(transitionMailboxSetup(failed, { type: "refreshSucceeded", token: 2, read: NO_MAILBOX })).toEqual(FAILED);
  });

  it("follows a mailbox that appeared or went away", () => {
    const failed = transitionMailboxSetup(FAILED, { type: "refresh", token: 1 });
    expect(transitionMailboxSetup(failed, { type: "refreshSucceeded", token: 1, read: MAILBOX })).toEqual(EXISTS);
    const exists = transitionMailboxSetup(EXISTS, { type: "refresh", token: 2 });
    expect(transitionMailboxSetup(exists, { type: "refreshSucceeded", token: 2, read: { mailbox: null, vaultServer: VAULT_RELAY } })).toEqual(OFFERED);
  });

  it("keeps the view on a failed refresh and drops a result for an older refresh", () => {
    const first = transitionMailboxSetup(EXISTS, { type: "refresh", token: 1 });
    const second = transitionMailboxSetup(first, { type: "refresh", token: 2 });
    expect(transitionMailboxSetup(second, { type: "refreshSucceeded", token: 1, read: NO_MAILBOX })).toBe(second);
    expect(transitionMailboxSetup(second, { type: "refreshFailed", token: 2 })).toEqual(EXISTS);
  });

  it("keeps the just created mark and takes a new relay address through a refresh", () => {
    const created: MailboxSetupState = { ...EXISTS, created: CHECKED };
    const refreshing = transitionMailboxSetup(created, { type: "refresh", token: 1 });
    expect(transitionMailboxSetup(refreshing, { type: "refreshSucceeded", token: 1, read: { mailbox: { relayAddress: "other.example:7443" }, vaultServer: null } }))
      .toEqual({ phase: "exists", relayAddress: "other.example:7443", created: CHECKED, vaultServer: null, refreshing: null });
  });

  it("leaves a running create or read alone and turns a failed read into a new read", () => {
    const creating = transitionMailboxSetup(NONE, { type: "create", token: 1, request: withCode("code") });
    expect(transitionMailboxSetup(creating, { type: "refresh", token: 2 })).toBe(creating);
    const refreshing = transitionMailboxSetup(NONE, { type: "refresh", token: 3 });
    const started = transitionMailboxSetup(refreshing, { type: "create", token: 4, request: withCode("code") });
    expect(transitionMailboxSetup(started, { type: "refreshSucceeded", token: 3, read: NO_MAILBOX })).toBe(started);
    expect(transitionMailboxSetup(INITIAL_MAILBOX_SETUP, { type: "refresh", token: 5 })).toBe(INITIAL_MAILBOX_SETUP);
    expect(transitionMailboxSetup({ phase: "loadFailed", error: "failed" }, { type: "refresh", token: 6 })).toEqual({ phase: "loading", token: 6, afterCreate: null });
  });
});

describe("a mailbox whose full copy stopped delivering", () => {
  const HOME = "home.example.com:43824";
  const REQUEST: MailboxCreateRequest = { kind: "fullCopy", address: "home.example.com" };
  const STOPPED: MailboxSetupState = { phase: "exists", relayAddress: HOME, created: null, vaultServer: FULL_COPY, refreshing: null };
  const ERROR: MailboxCreateError = { from: "fullCopy", problem: "addressClosed" };

  it("turns the delivery on again and takes no other mailbox", () => {
    expect(transitionMailboxSetup(STOPPED, { type: "create", token: 1, request: withCode("code") })).toBe(STOPPED);
    const creating = transitionMailboxSetup(STOPPED, { type: "create", token: 1, request: REQUEST });
    expect(creating).toEqual({ phase: "creating", token: 1, request: REQUEST, vaultServer: FULL_COPY, mailbox: HOME });
  });

  it("returns to the mailbox once the address of a failed try changes", () => {
    const creating = transitionMailboxSetup(STOPPED, { type: "create", token: 1, request: REQUEST });
    const failed = transitionMailboxSetup(creating, { type: "createFailed", token: 1, error: ERROR });
    expect(failed).toEqual({ phase: "createFailed", request: REQUEST, error: ERROR, vaultServer: FULL_COPY, mailbox: HOME, refreshing: null });
    expect(transitionMailboxSetup(failed, { type: "edited" })).toEqual(STOPPED);
  });

  it("keeps the failure through a refresh that finds the same mailbox", () => {
    const failed: MailboxSetupState = { phase: "createFailed", request: REQUEST, error: ERROR, vaultServer: FULL_COPY, mailbox: HOME, refreshing: 2 };
    expect(transitionMailboxSetup(failed, { type: "refreshSucceeded", token: 2, read: { mailbox: { relayAddress: HOME }, vaultServer: FULL_COPY } }))
      .toEqual({ ...failed, refreshing: null });
  });

  it("names where people reached it only while the mailbox is there and the delivery is off", () => {
    expect(stoppedDeliveryHost(STOPPED)).toBe("home.example.com");
    expect(stoppedDeliveryHost({ ...STOPPED, relayAddress: RELAY })).toBeNull();
    expect(stoppedDeliveryHost({ ...STOPPED, vaultServer: VAULT_RELAY })).toBeNull();
    expect(stoppedDeliveryHost({ ...STOPPED, relayAddress: "[2001:db8::1]:43824" })).toBe("[2001:db8::1]");
    expect(deliveryOffHost(STOPPED)).toBe("home.example");
    expect(deliveryOffHost(OFFERED)).toBeNull();
    expect(mailboxKept(STOPPED)).toBe(true);
    expect(mailboxKept(NONE)).toBe(false);
  });
});

describe("mailboxRetryFor", () => {
  it("reads again when the mailbox or the vault relay changed under the create, asks for a new code when it does not decode, and creates again otherwise", () => {
    expect(mailboxRetryFor(mailboxError("mailbox_exists"))).toBe("read");
    expect(mailboxRetryFor(mailboxError("refused"))).toBe("read");
    expect(mailboxRetryFor(mailboxError("no_vault_relay"))).toBe("read");
    expect(mailboxRetryFor(mailboxError("not_permitted"))).toBe("read");
    expect(mailboxRetryFor(mailboxError("invalid_code"))).toBe("none");
    expect(mailboxRetryFor(mailboxError("relay_unavailable"))).toBe("create");
    expect(mailboxRetryFor(mailboxError("key_unavailable"))).toBe("create");
    expect(mailboxRetryFor(mailboxError("failed"))).toBe("create");
    expect(mailboxRetryFor({ from: "fullCopy", problem: "invalidAddress" })).toBe("none");
    expect(mailboxRetryFor({ from: "fullCopy", problem: "noServer" })).toBe("read");
    expect(mailboxRetryFor({ from: "fullCopy", problem: "addressClosed" })).toBe("create");
    expect(mailboxRetryFor({ from: "fullCopy", problem: "waitingForMainDevice" })).toBe("create");
  });
});

describe("mailboxErrorMessage", () => {
  it("names the create failures, tells an unreachable vault relay from a relay a code named, and reads every other code as a plain failure", () => {
    const code = withCode("code");
    expect(mailboxErrorMessage(mailboxError("invalid_code"), code)).toBe("invalid_code");
    expect(mailboxErrorMessage(mailboxError("mailbox_exists"), code)).toBe("mailbox_exists");
    expect(mailboxErrorMessage(mailboxError("refused"), code)).toBe("refused");
    expect(mailboxErrorMessage(mailboxError("relay_unavailable"), code)).toBe("relay_unavailable");
    expect(mailboxErrorMessage(mailboxError("relay_unavailable"), VAULT)).toBe("vault_relay_unavailable");
    expect(mailboxErrorMessage(mailboxError("no_vault_relay"), VAULT)).toBe("no_vault_relay");
    expect(mailboxErrorMessage(mailboxError("not_permitted"), VAULT)).toBe("not_permitted");
    expect(mailboxErrorMessage(mailboxError("desktop_only"), code)).toBe("failed");
  });

  it("names why the full copy does not deliver to other people yet", () => {
    const fullCopy = { kind: "fullCopy", address: "home.example.com" } as const;
    const message = (problem: FullCopyProblem) => mailboxErrorMessage({ from: "fullCopy", problem }, fullCopy);
    expect(message("addressClosed")).toBe("address_closed");
    expect(message("unsupported")).toBe("unsupported");
    expect(message("waitingForMainDevice")).toBe("main_device_waiting");
    expect(message("noServer")).toBe("no_vault_relay");
    expect(mailboxErrorMessage(mailboxError("relay_unavailable"), fullCopy)).toBe("vault_relay_unavailable");
  });
});
