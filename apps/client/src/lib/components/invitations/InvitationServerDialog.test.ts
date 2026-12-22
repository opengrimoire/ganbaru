// @vitest-environment jsdom

import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { CollaborationError, type PersonMailboxStatus } from "$lib/api/collaboration";
import { MAILBOX_GUIDE_URL } from "$lib/sync/server";
import { setActiveVaultIdentity } from "$lib/vault/active-vault";
import { getInvitationServer } from "$lib/stores/invitation-server.svelte";
import InvitationServerDialog from "./InvitationServerDialog.svelte";

const api = vi.hoisted(() => ({
  loadPersonMailbox: vi.fn<() => Promise<PersonMailboxStatus | null>>(),
  createPersonMailbox: vi.fn<(code: string) => Promise<void>>(),
  loadVaultRelay: vi.fn<() => Promise<PersonMailboxStatus | null>>(),
  createPersonMailboxOnVaultRelay: vi.fn<() => Promise<void>>(),
  changed: null as (() => void) | null,
}));
vi.mock("$lib/api/collaboration", async (importOriginal) => ({
  ...(await importOriginal<typeof import("$lib/api/collaboration")>()),
  loadPersonMailbox: api.loadPersonMailbox,
  createPersonMailbox: api.createPersonMailbox,
  loadVaultRelay: api.loadVaultRelay,
  createPersonMailboxOnVaultRelay: api.createPersonMailboxOnVaultRelay,
  onCollaborationChanged: (handler: () => void) => {
    api.changed = handler;
    return Promise.resolve(() => { api.changed = null; });
  },
}));

const opener = vi.hoisted(() => ({ openUrl: vi.fn<(url: string) => Promise<void>>() }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: opener.openUrl }));

const RELAY = "relay.example:7443";
const CODE = "ganbaru-relay:setup";
const VAULT_RELAY = "vault-relay.example:7443";
const NETWORK_ADDRESS = "whose owner can see your network address";

/** Settles the reads a mount or a click starts and renders what they resolved to. */
async function settle(): Promise<void> {
  for (let round = 0; round < 4; round += 1) {
    await tick();
    await Promise.resolve();
  }
  flushSync();
}

describe("InvitationServerDialog", () => {
  let target: HTMLDivElement;
  let component: ReturnType<typeof mount> | undefined;
  let vaults = 0;

  beforeEach(() => {
    // Another vault for each test, so none opens with the answer the one before it read.
    setActiveVaultIdentity(`vault-${++vaults}`);
    vi.spyOn(console, "warn").mockImplementation(() => undefined);
    api.loadPersonMailbox.mockReset().mockResolvedValue(null);
    api.createPersonMailbox.mockReset().mockResolvedValue(undefined);
    api.loadVaultRelay.mockReset().mockResolvedValue(null);
    api.createPersonMailboxOnVaultRelay.mockReset().mockResolvedValue(undefined);
    api.changed = null;
    opener.openUrl.mockReset().mockResolvedValue(undefined);
    target = document.createElement("div");
    document.body.append(target);
  });

  afterEach(async () => {
    if (component) await unmount(component);
    component = undefined;
    target.remove();
    vi.restoreAllMocks();
  });

  async function mountSetup(): Promise<void> {
    await getInvitationServer().refresh();
    component = mount(InvitationServerDialog, { target });
    flushSync();
    await settle();
  }

  function dialog(): HTMLElement {
    const node = document.querySelector<HTMLElement>("[role=dialog]");
    if (node === null) throw new Error("the dialog is missing");
    return node;
  }

  function codeInput(): HTMLInputElement {
    const input = dialog().querySelector<HTMLInputElement>("form input");
    if (input === null) throw new Error("the code field is missing");
    return input;
  }

  function createButton(): HTMLButtonElement {
    const button = [...dialog().querySelectorAll<HTMLButtonElement>("button")].find((entry) => /^Set(ting)? up$/.test(entry.textContent?.trim() ?? ""));
    if (button === undefined) throw new Error("the create button is missing");
    return button;
  }

  function retryButton(): HTMLButtonElement | null {
    return dialog().querySelector<HTMLButtonElement>("[data-notice-retry]");
  }

  function enterCode(code: string): void {
    const input = codeInput();
    input.value = code;
    input.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
  }

  function submitForm(): void {
    dialog().querySelector("form")?.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
    flushSync();
  }

  it("asks for a relay setup code when this computer has no mailbox, and creates only with one entered", async () => {
    await mountSetup();
    expect(dialog().textContent).toContain("Invitation server");
    expect(codeInput().classList.contains("field")).toBe(true);
    expect(createButton().disabled).toBe(true);
    enterCode(CODE);
    expect(createButton().disabled).toBe(false);
  });

  it("puts focus on the code field when it lands without a mailbox and opens the mailbox guide", async () => {
    await mountSetup();
    expect(document.activeElement).toBe(codeInput());
    const guide = [...dialog().querySelectorAll("button")].find((button) => button.textContent?.includes("How to get one"));
    guide?.click();
    await settle();
    expect(opener.openUrl).toHaveBeenCalledWith(MAILBOX_GUIDE_URL);
    expect(MAILBOX_GUIDE_URL).toMatch(/\/docs\/features\/collaboration\/guide\.md#set-up-a-mailbox$/);
  });

  it("names the relay of an existing mailbox without asking to share the contact code again", async () => {
    api.loadPersonMailbox.mockResolvedValue({ relayAddress: RELAY });
    await mountSetup();
    expect(dialog().querySelector("[role=status]")?.textContent).toContain(`Invitations go through ${RELAY}`);
    expect(dialog().textContent).not.toContain("Share your contact code again");
    expect(document.activeElement).not.toBe(dialog().querySelector("input"));
  });

  it("opens again with the last answer in place and checks it in the background", async () => {
    api.loadPersonMailbox.mockResolvedValue({ relayAddress: RELAY });
    await mountSetup();
    if (component) await unmount(component);
    api.loadPersonMailbox.mockReturnValue(new Promise(() => undefined));
    void getInvitationServer().refresh();
    component = mount(InvitationServerDialog, { target });
    flushSync();
    expect(dialog().querySelector("[role=status]")?.textContent).toContain(`Invitations go through ${RELAY}`);
    expect(api.loadPersonMailbox).toHaveBeenCalledTimes(2);
  });

  it("shows the pending create, then the relay once the mailbox exists", async () => {
    let finish: () => void = () => undefined;
    api.createPersonMailbox.mockReturnValue(new Promise<void>((done) => { finish = done; }));
    await mountSetup();
    enterCode(`  ${CODE} `);
    submitForm();
    expect(api.createPersonMailbox).toHaveBeenCalledWith(CODE);
    expect(createButton().textContent).toContain("Setting up");
    expect(createButton().disabled).toBe(true);
    expect(codeInput().disabled).toBe(true);
    expect(dialog().querySelector("form")?.getAttribute("aria-busy")).toBe("true");

    // A change event while the create runs must not replace the pending state.
    api.changed?.();
    await settle();
    expect(createButton().textContent).toContain("Setting up");

    api.loadPersonMailbox.mockResolvedValue({ relayAddress: RELAY });
    finish();
    await settle();
    expect(dialog().querySelector("form")).toBeNull();
    expect(dialog().querySelector("[role=status]")?.textContent).toContain(`Invitations go through ${RELAY}`);
    expect(dialog().textContent).toContain("Share your contact code again");
  });

  it("shows an unreachable relay where the form is and retries the same code", async () => {
    api.createPersonMailbox
      .mockRejectedValueOnce(new CollaborationError("relay_unavailable", "connection refused"))
      .mockResolvedValueOnce(undefined);
    await mountSetup();
    enterCode(CODE);
    submitForm();
    await settle();
    expect(dialog().querySelector("[role=alert]")?.textContent).toContain("Couldn't set up that server");
    expect(retryButton()?.getAttribute("aria-label")).toBe("Try again");

    api.loadPersonMailbox.mockResolvedValue({ relayAddress: RELAY });
    retryButton()?.click();
    await settle();
    expect(api.createPersonMailbox).toHaveBeenCalledTimes(2);
    expect(api.createPersonMailbox).toHaveBeenLastCalledWith(CODE);
    expect(dialog().textContent).toContain(`Invitations go through ${RELAY}`);
  });

  it("names an invalid code without a retry, so only a new code is sent", async () => {
    api.createPersonMailbox.mockRejectedValue(new CollaborationError("invalid_code", "bad prefix"));
    await mountSetup();
    enterCode("not-a-code");
    submitForm();
    await settle();
    expect(dialog().textContent).toContain("That setup code isn't valid");
    expect(retryButton()).toBeNull();
    expect(createButton().disabled).toBe(false);
  });

  it.each([
    ["mailbox_exists", "This computer already has an invitation server"],
    ["refused", "An invitation server is already being set up"],
  ] as const)("recovers from %s by reading the mailbox again", async (code, message) => {
    api.createPersonMailbox.mockRejectedValue(new CollaborationError(code, "detail"));
    await mountSetup();
    enterCode(CODE);
    submitForm();
    await settle();
    expect(dialog().textContent).toContain(message);
    expect(retryButton()?.getAttribute("aria-label")).toBe("Check again");

    api.loadPersonMailbox.mockResolvedValue({ relayAddress: RELAY });
    retryButton()?.click();
    await settle();
    expect(api.createPersonMailbox).toHaveBeenCalledTimes(1);
    expect(dialog().textContent).toContain(`Invitations go through ${RELAY}`);
  });

  it("keeps the typed code and its field while a change event checks the mailbox again", async () => {
    let answer: (mailbox: PersonMailboxStatus | null) => void = () => undefined;
    await mountSetup();
    enterCode(CODE);
    const field = codeInput();
    api.loadPersonMailbox.mockReturnValueOnce(new Promise((done) => { answer = done; }));
    api.changed?.();
    flushSync();
    expect(dialog().textContent).not.toContain("Checking");
    expect(codeInput()).toBe(field);
    answer(null);
    await settle();
    expect(codeInput()).toBe(field);
    expect(codeInput().value).toBe(CODE);
    expect(createButton().disabled).toBe(false);
  });

  it("drops a create failure once the code changes, so the only action sends the code on screen", async () => {
    api.createPersonMailbox.mockRejectedValueOnce(new CollaborationError("relay_unavailable", "connection refused"));
    await mountSetup();
    enterCode(CODE);
    submitForm();
    await settle();
    expect(retryButton()).not.toBeNull();
    enterCode("ganbaru-relay:fresh");
    expect(dialog().querySelector("[role=alert]")).toBeNull();
    expect(retryButton()).toBeNull();
    submitForm();
    await settle();
    expect(api.createPersonMailbox).toHaveBeenLastCalledWith("ganbaru-relay:fresh");
  });

  it("keeps a create failure on screen through a change event", async () => {
    api.createPersonMailbox.mockRejectedValue(new CollaborationError("relay_unavailable", "connection refused"));
    await mountSetup();
    enterCode(CODE);
    submitForm();
    await settle();
    api.changed?.();
    await settle();
    expect(dialog().querySelector("[role=alert]")?.textContent).toContain("Couldn't set up that server");
    expect(retryButton()).not.toBeNull();
  });

  it("keeps the relay line through a change event and follows a mailbox that went away", async () => {
    api.loadPersonMailbox.mockResolvedValue({ relayAddress: RELAY });
    await mountSetup();
    const line = dialog().querySelector("[role=status]");
    api.loadPersonMailbox.mockRejectedValueOnce(new CollaborationError("failed", "database locked"));
    api.changed?.();
    await settle();
    expect(dialog().querySelector("[role=status]")).toBe(line);
    api.loadPersonMailbox.mockResolvedValue(null);
    api.changed?.();
    await settle();
    expect(dialog().querySelector("form")).not.toBeNull();
  });

  it("shows a failed read in place with a retry", async () => {
    api.loadPersonMailbox.mockRejectedValueOnce(new CollaborationError("failed", "database locked"));
    await mountSetup();
    expect(dialog().textContent).toContain("Couldn't check the invitation server");
    expect(dialog().querySelector("form")).toBeNull();
    expect(retryButton()?.getAttribute("aria-label")).toBe("Check again");
    retryButton()?.click();
    await settle();
    expect(dialog().querySelector("form")).not.toBeNull();
  });

  function vaultButton(): HTMLButtonElement | null {
    return [...dialog().querySelectorAll<HTMLButtonElement>("button")].find((button) => button.textContent?.includes("Use this vault's server")) ?? null;
  }

  it("offers the vault's relay as the main action with a code for another relay beside it", async () => {
    api.loadVaultRelay.mockResolvedValue({ relayAddress: VAULT_RELAY });
    await mountSetup();
    expect(vaultButton()?.textContent).toContain("Use this vault's server");
    expect(document.activeElement).toBe(vaultButton());
    expect(dialog().textContent).toContain(VAULT_RELAY);
    expect(dialog().textContent).toContain("Or another server's setup code");
    expect(dialog().textContent).toContain(NETWORK_ADDRESS);

    api.loadPersonMailbox.mockResolvedValue({ relayAddress: VAULT_RELAY });
    vaultButton()?.click();
    await settle();
    expect(api.createPersonMailboxOnVaultRelay).toHaveBeenCalledTimes(1);
    expect(api.createPersonMailbox).not.toHaveBeenCalled();
    expect(dialog().querySelector("[role=status]")?.textContent).toContain(`Invitations go through ${VAULT_RELAY}`);
  });

  it("asks only for a code when the vault has no relay this computer can use, or its read failed", async () => {
    await mountSetup();
    expect(vaultButton()).toBeNull();
    expect(dialog().textContent).toContain("Server setup code");
    expect(dialog().textContent).toContain(NETWORK_ADDRESS);
    if (component) await unmount(component);
    component = undefined;
    api.loadVaultRelay.mockRejectedValue(new CollaborationError("failed", "database locked"));
    await mountSetup();
    expect(vaultButton()).toBeNull();
    expect(document.activeElement).toBe(codeInput());
  });

  it("shows the pending vault relay create, then an unreachable relay in place with a retry", async () => {
    api.loadVaultRelay.mockResolvedValue({ relayAddress: VAULT_RELAY });
    let fail: (error: Error) => void = () => undefined;
    api.createPersonMailboxOnVaultRelay.mockReturnValueOnce(new Promise<void>((_, reject) => { fail = reject; }));
    await mountSetup();
    vaultButton()?.click();
    flushSync();
    expect(createButton().textContent).toContain("Setting up");
    expect(vaultButton()?.disabled).toBe(true);
    expect(codeInput().disabled).toBe(true);
    fail(new CollaborationError("relay_unavailable", "connection refused"));
    await settle();
    expect(dialog().querySelector("[role=alert]")?.textContent).toContain("Couldn't use this vault's server");

    api.loadPersonMailbox.mockResolvedValue({ relayAddress: VAULT_RELAY });
    retryButton()?.click();
    await settle();
    expect(api.createPersonMailboxOnVaultRelay).toHaveBeenCalledTimes(2);
    expect(dialog().textContent).toContain(`Invitations go through ${VAULT_RELAY}`);
  });

  it("reads again when the vault relay is no longer this computer's to use", async () => {
    api.loadVaultRelay.mockResolvedValue({ relayAddress: VAULT_RELAY });
    api.createPersonMailboxOnVaultRelay.mockRejectedValue(new CollaborationError("no_vault_relay", "no relay"));
    await mountSetup();
    vaultButton()?.click();
    await settle();
    expect(dialog().textContent).toContain("This vault no longer syncs through a server");
    expect(retryButton()?.getAttribute("aria-label")).toBe("Check again");

    api.loadVaultRelay.mockResolvedValue(null);
    retryButton()?.click();
    await settle();
    expect(api.createPersonMailboxOnVaultRelay).toHaveBeenCalledTimes(1);
    expect(vaultButton()).toBeNull();
    expect(dialog().querySelector("form")).not.toBeNull();
  });
});
