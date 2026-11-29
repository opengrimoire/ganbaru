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
const NONE: MailboxSetupState = { phase: "none" };

describe("transitionMailboxSetup", () => {
  it("settles a read into none or exists", () => {
    expect(transitionMailboxSetup(INITIAL_MAILBOX_SETUP, { type: "readSucceeded", token: 0, mailbox: null })).toEqual(NONE);
    expect(transitionMailboxSetup(INITIAL_MAILBOX_SETUP, { type: "readSucceeded", token: 0, mailbox: { relayAddress: RELAY } }))
      .toEqual({ phase: "exists", relayAddress: RELAY });
  });

  it("ignores a read result for an older token", () => {
    const newer = transitionMailboxSetup(INITIAL_MAILBOX_SETUP, { type: "read", token: 2 });
    expect(transitionMailboxSetup(newer, { type: "readSucceeded", token: 0, mailbox: null })).toBe(newer);
    expect(transitionMailboxSetup(newer, { type: "readFailed", token: 0, error: "failed" })).toBe(newer);
    expect(transitionMailboxSetup(newer, { type: "readFailed", token: 2, error: "failed" })).toEqual({ phase: "loadFailed", error: "failed" });
  });

  it("creates with the trimmed code and reads again under the new token once it succeeds", () => {
    const creating = transitionMailboxSetup(NONE, { type: "create", token: 3, code: "  ganbaru-relay:abc \n" });
    expect(creating).toEqual({ phase: "creating", token: 3, code: "ganbaru-relay:abc" });
    expect(mailboxSetupBusy(creating)).toBe(true);
    const reading = transitionMailboxSetup(creating, { type: "createSucceeded", token: 3, readToken: 4 });
    expect(reading).toEqual({ phase: "loading", token: 4 });
    expect(transitionMailboxSetup(reading, { type: "readSucceeded", token: 4, mailbox: { relayAddress: RELAY } }))
      .toEqual({ phase: "exists", relayAddress: RELAY });
  });

  it("refuses a blank code and a create outside none or a failed create", () => {
    expect(transitionMailboxSetup(NONE, { type: "create", token: 1, code: "   " })).toBe(NONE);
    const exists: MailboxSetupState = { phase: "exists", relayAddress: RELAY };
    expect(transitionMailboxSetup(exists, { type: "create", token: 1, code: "code" })).toBe(exists);
    expect(transitionMailboxSetup(INITIAL_MAILBOX_SETUP, { type: "create", token: 1, code: "code" })).toBe(INITIAL_MAILBOX_SETUP);
    const creating = transitionMailboxSetup(NONE, { type: "create", token: 1, code: "code" });
    expect(transitionMailboxSetup(creating, { type: "create", token: 2, code: "other" })).toBe(creating);
  });

  it("keeps the sent code on a failed create and lets it run again", () => {
    const creating = transitionMailboxSetup(NONE, { type: "create", token: 1, code: "code" });
    const failed = transitionMailboxSetup(creating, { type: "createFailed", token: 1, error: "relay_unavailable" });
    expect(failed).toEqual({ phase: "createFailed", code: "code", error: "relay_unavailable" });
    expect(mailboxSetupBusy(failed)).toBe(false);
    expect(transitionMailboxSetup(failed, { type: "create", token: 2, code: "code" })).toEqual({ phase: "creating", token: 2, code: "code" });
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
    const failed: MailboxSetupState = { phase: "createFailed", code: "code", error: "mailbox_exists" };
    expect(transitionMailboxSetup(failed, { type: "read", token: 2 })).toEqual({ phase: "loading", token: 2 });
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
