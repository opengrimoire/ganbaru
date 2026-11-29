// @vitest-environment jsdom

import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { CollaborationError, type PersonMailboxStatus } from "$lib/api/collaboration";
import { MAILBOX_GUIDE_URL } from "$lib/sync/server";
import ContactsMailboxSetup from "./ContactsMailboxSetup.svelte";

const api = vi.hoisted(() => ({
  loadPersonMailbox: vi.fn<() => Promise<PersonMailboxStatus | null>>(),
  createPersonMailbox: vi.fn<(code: string) => Promise<void>>(),
  changed: null as (() => void) | null,
}));
vi.mock("$lib/api/collaboration", async (importOriginal) => ({
  ...(await importOriginal<typeof import("$lib/api/collaboration")>()),
  loadPersonMailbox: api.loadPersonMailbox,
  createPersonMailbox: api.createPersonMailbox,
  onCollaborationChanged: (handler: () => void) => {
    api.changed = handler;
    return Promise.resolve(() => { api.changed = null; });
  },
}));

const opener = vi.hoisted(() => ({ openUrl: vi.fn<(url: string) => Promise<void>>() }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: opener.openUrl }));

const RELAY = "relay.example:7443";
const CODE = "ganbaru-relay:setup";

/** Settles the reads a mount or a click starts and renders what they resolved to. */
async function settle(): Promise<void> {
  for (let round = 0; round < 4; round += 1) {
    await tick();
    await Promise.resolve();
  }
  flushSync();
}

describe("ContactsMailboxSetup", () => {
  let target: HTMLDivElement;
  let component: ReturnType<typeof mount> | undefined;

  beforeEach(() => {
    vi.spyOn(console, "warn").mockImplementation(() => undefined);
    api.loadPersonMailbox.mockReset().mockResolvedValue(null);
    api.createPersonMailbox.mockReset().mockResolvedValue(undefined);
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
    component = mount(ContactsMailboxSetup, { target });
    flushSync();
    await settle();
  }

  function codeInput(): HTMLInputElement {
    const input = target.querySelector<HTMLInputElement>("#contacts-mailbox-code");
    if (input === null) throw new Error("the code field is missing");
    return input;
  }

  function createButton(): HTMLButtonElement {
    const button = target.querySelector<HTMLButtonElement>("button[type=submit]");
    if (button === null) throw new Error("the create button is missing");
    return button;
  }

  function retryButton(): HTMLButtonElement | null {
    return target.querySelector<HTMLButtonElement>("[data-notice-retry]");
  }

  function enterCode(code: string): void {
    const input = codeInput();
    input.value = code;
    input.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
  }

  function submitForm(): void {
    target.querySelector("form")?.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
    flushSync();
  }

  it("asks for a relay setup code when this computer has no mailbox, and creates only with one entered", async () => {
    await mountSetup();
    expect(target.textContent).toContain("Mailbox for invitations");
    expect(target.textContent).toContain("lets you invite people");
    expect(codeInput().classList.contains("field")).toBe(true);
    expect(createButton().disabled).toBe(true);
    enterCode(CODE);
    expect(createButton().disabled).toBe(false);
  });

  it("puts focus on the code field when it lands without a mailbox and opens the mailbox guide", async () => {
    await mountSetup();
    expect(document.activeElement).toBe(codeInput());
    expect(target.textContent).toContain("someone you trust");
    const guide = [...target.querySelectorAll("button")].find((button) => button.textContent?.includes("How to get a mailbox"));
    guide?.click();
    await settle();
    expect(opener.openUrl).toHaveBeenCalledWith(MAILBOX_GUIDE_URL);
    expect(MAILBOX_GUIDE_URL).toMatch(/\/docs\/features\/collaboration\/guide\.md#set-up-a-mailbox$/);
  });

  it("names the relay of an existing mailbox without asking to share the contact code again", async () => {
    api.loadPersonMailbox.mockResolvedValue({ relayAddress: RELAY });
    await mountSetup();
    expect(target.querySelector("[role=status]")?.textContent).toContain(`Invitations go through ${RELAY}`);
    expect(target.textContent).not.toContain("Share your contact code again");
    expect(document.activeElement).not.toBe(target.querySelector("input"));
  });

  it("shows the pending create, then the relay once the mailbox exists", async () => {
    let finish: () => void = () => undefined;
    api.createPersonMailbox.mockReturnValue(new Promise<void>((done) => { finish = done; }));
    await mountSetup();
    enterCode(`  ${CODE} `);
    submitForm();
    expect(api.createPersonMailbox).toHaveBeenCalledWith(CODE);
    expect(createButton().textContent).toContain("Creating mailbox");
    expect(createButton().disabled).toBe(true);
    expect(codeInput().disabled).toBe(true);
    expect(target.querySelector("section")?.getAttribute("aria-busy")).toBe("true");

    // A change event while the create runs must not replace the pending state.
    api.changed?.();
    await settle();
    expect(createButton().textContent).toContain("Creating mailbox");

    api.loadPersonMailbox.mockResolvedValue({ relayAddress: RELAY });
    finish();
    await settle();
    expect(target.querySelector("form")).toBeNull();
    expect(target.querySelector("[role=status]")?.textContent).toContain(`Invitations go through ${RELAY}`);
    expect(target.textContent).toContain("Share your contact code again");
  });

  it("shows an unreachable relay where the form is and retries the same code", async () => {
    api.createPersonMailbox
      .mockRejectedValueOnce(new CollaborationError("relay_unavailable", "connection refused"))
      .mockResolvedValueOnce(undefined);
    await mountSetup();
    enterCode(CODE);
    submitForm();
    await settle();
    expect(target.querySelector("form [role=alert]")?.textContent).toContain("Couldn't create the mailbox on that relay");
    expect(retryButton()?.getAttribute("aria-label")).toBe("Try again");

    api.loadPersonMailbox.mockResolvedValue({ relayAddress: RELAY });
    retryButton()?.click();
    await settle();
    expect(api.createPersonMailbox).toHaveBeenCalledTimes(2);
    expect(api.createPersonMailbox).toHaveBeenLastCalledWith(CODE);
    expect(target.textContent).toContain(`Invitations go through ${RELAY}`);
  });

  it("names an invalid code without a retry, so only a new code is sent", async () => {
    api.createPersonMailbox.mockRejectedValue(new CollaborationError("invalid_code", "bad prefix"));
    await mountSetup();
    enterCode("not-a-code");
    submitForm();
    await settle();
    expect(target.textContent).toContain("That relay setup code isn't valid");
    expect(retryButton()).toBeNull();
    expect(createButton().disabled).toBe(false);
  });

  it.each([
    ["mailbox_exists", "This computer already has a mailbox"],
    ["refused", "A mailbox is already being created on this computer"],
  ] as const)("recovers from %s by reading the mailbox again", async (code, message) => {
    api.createPersonMailbox.mockRejectedValue(new CollaborationError(code, "detail"));
    await mountSetup();
    enterCode(CODE);
    submitForm();
    await settle();
    expect(target.textContent).toContain(message);
    expect(retryButton()?.getAttribute("aria-label")).toBe("Check again");

    api.loadPersonMailbox.mockResolvedValue({ relayAddress: RELAY });
    retryButton()?.click();
    await settle();
    expect(api.createPersonMailbox).toHaveBeenCalledTimes(1);
    expect(target.textContent).toContain(`Invitations go through ${RELAY}`);
  });

  it("keeps the typed code and its field while a change event checks the mailbox again", async () => {
    let answer: (mailbox: PersonMailboxStatus | null) => void = () => undefined;
    await mountSetup();
    enterCode(CODE);
    const field = codeInput();
    api.loadPersonMailbox.mockReturnValueOnce(new Promise((done) => { answer = done; }));
    api.changed?.();
    flushSync();
    expect(target.textContent).not.toContain("Checking");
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
    expect(target.querySelector("form [role=alert]")).toBeNull();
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
    expect(target.querySelector("form [role=alert]")?.textContent).toContain("Couldn't create the mailbox on that relay");
    expect(retryButton()).not.toBeNull();
  });

  it("keeps the relay line through a change event and follows a mailbox that went away", async () => {
    api.loadPersonMailbox.mockResolvedValue({ relayAddress: RELAY });
    await mountSetup();
    const line = target.querySelector("[role=status]");
    api.loadPersonMailbox.mockRejectedValueOnce(new CollaborationError("failed", "database locked"));
    api.changed?.();
    await settle();
    expect(target.querySelector("[role=status]")).toBe(line);
    api.loadPersonMailbox.mockResolvedValue(null);
    api.changed?.();
    await settle();
    expect(target.querySelector("form")).not.toBeNull();
  });

  it("shows a failed read in place with a retry", async () => {
    api.loadPersonMailbox.mockRejectedValueOnce(new CollaborationError("failed", "database locked"));
    await mountSetup();
    expect(target.textContent).toContain("Couldn't check whether this computer has a mailbox");
    expect(target.querySelector("form")).toBeNull();
    expect(retryButton()?.getAttribute("aria-label")).toBe("Check again");
    retryButton()?.click();
    await settle();
    expect(target.querySelector("form")).not.toBeNull();
  });
});
