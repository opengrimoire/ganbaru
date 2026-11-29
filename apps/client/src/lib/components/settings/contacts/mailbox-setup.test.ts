import { describe, expect, it } from "vitest";
import {
  INITIAL_MAILBOX_SETUP,
  mailboxErrorMessage,
  mailboxRetryFor,
  mailboxSetupBusy,
  transitionMailboxSetup,
  type MailboxSetupState,
} from "./mailbox-setup";

const RELAY = "relay.example:7443";
const NONE: MailboxSetupState = { phase: "none", refreshing: null };

describe("transitionMailboxSetup", () => {
  it("settles a read into none or exists", () => {
    expect(transitionMailboxSetup(INITIAL_MAILBOX_SETUP, { type: "readSucceeded", token: 0, mailbox: null })).toEqual(NONE);
    expect(transitionMailboxSetup(INITIAL_MAILBOX_SETUP, { type: "readSucceeded", token: 0, mailbox: { relayAddress: RELAY } }))
      .toEqual({ phase: "exists", relayAddress: RELAY, created: false, refreshing: null });
  });

  it("ignores a read result for an older token", () => {
    const newer = transitionMailboxSetup(INITIAL_MAILBOX_SETUP, { type: "read", token: 2 });
    expect(transitionMailboxSetup(newer, { type: "readSucceeded", token: 0, mailbox: null })).toBe(newer);
    expect(transitionMailboxSetup(newer, { type: "readFailed", token: 0, error: "failed" })).toBe(newer);
    expect(transitionMailboxSetup(newer, { type: "readFailed", token: 2, error: "failed" })).toEqual({ phase: "loadFailed", error: "failed" });
  });

  it("creates with the trimmed code and reads again under the new token once it succeeds, marking the mailbox as just created", () => {
    const creating = transitionMailboxSetup(NONE, { type: "create", token: 3, code: "  ganbaru-relay:abc \n" });
    expect(creating).toEqual({ phase: "creating", token: 3, code: "ganbaru-relay:abc" });
    expect(mailboxSetupBusy(creating)).toBe(true);
    const reading = transitionMailboxSetup(creating, { type: "createSucceeded", token: 3, readToken: 4 });
    expect(reading).toEqual({ phase: "loading", token: 4, afterCreate: true });
    expect(transitionMailboxSetup(reading, { type: "readSucceeded", token: 4, mailbox: { relayAddress: RELAY } }))
      .toEqual({ phase: "exists", relayAddress: RELAY, created: true, refreshing: null });
  });

  it("refuses a blank code and a create outside none or a failed create", () => {
    expect(transitionMailboxSetup(NONE, { type: "create", token: 1, code: "   " })).toBe(NONE);
    const exists: MailboxSetupState = { phase: "exists", relayAddress: RELAY, created: false, refreshing: null };
    expect(transitionMailboxSetup(exists, { type: "create", token: 1, code: "code" })).toBe(exists);
    expect(transitionMailboxSetup(INITIAL_MAILBOX_SETUP, { type: "create", token: 1, code: "code" })).toBe(INITIAL_MAILBOX_SETUP);
    const creating = transitionMailboxSetup(NONE, { type: "create", token: 1, code: "code" });
    expect(transitionMailboxSetup(creating, { type: "create", token: 2, code: "other" })).toBe(creating);
  });

  it("keeps the sent code on a failed create and lets it run again", () => {
    const creating = transitionMailboxSetup(NONE, { type: "create", token: 1, code: "code" });
    const failed = transitionMailboxSetup(creating, { type: "createFailed", token: 1, error: "relay_unavailable" });
    expect(failed).toEqual({ phase: "createFailed", code: "code", error: "relay_unavailable", refreshing: null });
    expect(mailboxSetupBusy(failed)).toBe(false);
    expect(transitionMailboxSetup(failed, { type: "create", token: 2, code: "code" })).toEqual({ phase: "creating", token: 2, code: "code" });
  });

  it("drops a create failure once the code field changes, keeping a refresh that runs", () => {
    const failed: MailboxSetupState = { phase: "createFailed", code: "code", error: "relay_unavailable", refreshing: 7 };
    expect(transitionMailboxSetup(failed, { type: "edited" })).toEqual({ phase: "none", refreshing: 7 });
    expect(transitionMailboxSetup(NONE, { type: "edited" })).toBe(NONE);
    const creating = transitionMailboxSetup(NONE, { type: "create", token: 1, code: "code" });
    expect(transitionMailboxSetup(creating, { type: "edited" })).toBe(creating);
  });

  it("ignores a create result for another token", () => {
    const creating = transitionMailboxSetup(NONE, { type: "create", token: 5, code: "code" });
    expect(transitionMailboxSetup(creating, { type: "createSucceeded", token: 4, readToken: 6 })).toBe(creating);
    expect(transitionMailboxSetup(creating, { type: "createFailed", token: 4, error: "failed" })).toBe(creating);
    expect(transitionMailboxSetup(NONE, { type: "createFailed", token: 5, error: "failed" })).toBe(NONE);
  });

  it("keeps a running create when a change event asks for a read", () => {
    const creating = transitionMailboxSetup(NONE, { type: "create", token: 1, code: "code" });
    expect(transitionMailboxSetup(creating, { type: "read", token: 2 })).toBe(creating);
    const failed: MailboxSetupState = { phase: "createFailed", code: "code", error: "mailbox_exists", refreshing: null };
    expect(transitionMailboxSetup(failed, { type: "read", token: 2 })).toEqual({ phase: "loading", token: 2, afterCreate: false });
  });
});

describe("background refresh", () => {
  const FAILED: MailboxSetupState = { phase: "createFailed", code: "code", error: "relay_unavailable", refreshing: null };
  const EXISTS: MailboxSetupState = { phase: "exists", relayAddress: RELAY, created: false, refreshing: null };

  it("keeps the form, its failure, and the relay line while a refresh runs and after an unchanged answer", () => {
    const none = transitionMailboxSetup(NONE, { type: "refresh", token: 2 });
    expect(none).toEqual({ phase: "none", refreshing: 2 });
    expect(transitionMailboxSetup(none, { type: "refreshSucceeded", token: 2, mailbox: null })).toEqual(NONE);
    const failed = transitionMailboxSetup(FAILED, { type: "refresh", token: 3 });
    expect(failed).toEqual({ ...FAILED, refreshing: 3 });
    expect(transitionMailboxSetup(failed, { type: "refreshSucceeded", token: 3, mailbox: null })).toEqual(FAILED);
    const exists = transitionMailboxSetup(EXISTS, { type: "refresh", token: 4 });
    expect(transitionMailboxSetup(exists, { type: "refreshSucceeded", token: 4, mailbox: { relayAddress: RELAY } })).toEqual(EXISTS);
  });

  it("follows a mailbox that appeared or went away", () => {
    const failed = transitionMailboxSetup(FAILED, { type: "refresh", token: 1 });
    expect(transitionMailboxSetup(failed, { type: "refreshSucceeded", token: 1, mailbox: { relayAddress: RELAY } })).toEqual(EXISTS);
    const exists = transitionMailboxSetup(EXISTS, { type: "refresh", token: 2 });
    expect(transitionMailboxSetup(exists, { type: "refreshSucceeded", token: 2, mailbox: null })).toEqual(NONE);
  });

  it("keeps the view on a failed refresh and drops a result for an older refresh", () => {
    const first = transitionMailboxSetup(EXISTS, { type: "refresh", token: 1 });
    const second = transitionMailboxSetup(first, { type: "refresh", token: 2 });
    expect(transitionMailboxSetup(second, { type: "refreshSucceeded", token: 1, mailbox: null })).toBe(second);
    expect(transitionMailboxSetup(second, { type: "refreshFailed", token: 2 })).toEqual(EXISTS);
  });

  it("keeps the just created mark and takes a new relay address through a refresh", () => {
    const created: MailboxSetupState = { ...EXISTS, created: true };
    const refreshing = transitionMailboxSetup(created, { type: "refresh", token: 1 });
    expect(transitionMailboxSetup(refreshing, { type: "refreshSucceeded", token: 1, mailbox: { relayAddress: "other.example:7443" } }))
      .toEqual({ phase: "exists", relayAddress: "other.example:7443", created: true, refreshing: null });
  });

  it("leaves a running create or read alone and turns a failed read into a new read", () => {
    const creating = transitionMailboxSetup(NONE, { type: "create", token: 1, code: "code" });
    expect(transitionMailboxSetup(creating, { type: "refresh", token: 2 })).toBe(creating);
    const refreshing = transitionMailboxSetup(NONE, { type: "refresh", token: 3 });
    const started = transitionMailboxSetup(refreshing, { type: "create", token: 4, code: "code" });
    expect(transitionMailboxSetup(started, { type: "refreshSucceeded", token: 3, mailbox: null })).toBe(started);
    expect(transitionMailboxSetup(INITIAL_MAILBOX_SETUP, { type: "refresh", token: 5 })).toBe(INITIAL_MAILBOX_SETUP);
    expect(transitionMailboxSetup({ phase: "loadFailed", error: "failed" }, { type: "refresh", token: 6 })).toEqual({ phase: "loading", token: 6, afterCreate: false });
  });
});

describe("mailboxRetryFor", () => {
  it("reads again for an existing mailbox or a create already running, asks for a new code when it does not decode, and creates again otherwise", () => {
    expect(mailboxRetryFor("mailbox_exists")).toBe("read");
    expect(mailboxRetryFor("refused")).toBe("read");
    expect(mailboxRetryFor("invalid_code")).toBe("none");
    expect(mailboxRetryFor("relay_unavailable")).toBe("create");
    expect(mailboxRetryFor("key_unavailable")).toBe("create");
    expect(mailboxRetryFor("failed")).toBe("create");
  });
});

describe("mailboxErrorMessage", () => {
  it("names the create failures and reads every other code as a plain failure", () => {
    expect(mailboxErrorMessage("invalid_code")).toBe("invalid_code");
    expect(mailboxErrorMessage("mailbox_exists")).toBe("mailbox_exists");
    expect(mailboxErrorMessage("refused")).toBe("refused");
    expect(mailboxErrorMessage("relay_unavailable")).toBe("relay_unavailable");
    expect(mailboxErrorMessage("not_permitted")).toBe("failed");
    expect(mailboxErrorMessage("desktop_only")).toBe("failed");
  });
});
