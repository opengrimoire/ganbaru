// @vitest-environment jsdom

import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, onTestFinished, vi } from "vitest";
import type { ParsedContactCard } from "$lib/api/contacts";
import { getSettingsLauncher } from "$lib/stores/settings-launcher.svelte";
import AddContactDialog from "./AddContactDialog.svelte";

const contactsApi = vi.hoisted(() => ({
  parseContactCard: vi.fn<(text: string) => Promise<ParsedContactCard>>(),
  sendRequest: vi.fn<(text: string) => Promise<void>>(),
}));

vi.mock("$lib/api/contacts", async (importOriginal) => ({
  ...await importOriginal<typeof import("$lib/api/contacts")>(),
  parseContactCard: contactsApi.parseContactCard,
}));

const scanner = vi.hoisted(() => ({ mobile: false, fail: () => {} }));

vi.mock("$lib/platform", async (importOriginal) => {
  const actual = await importOriginal<typeof import("$lib/platform")>();
  return {
    ...actual,
    get BUILD_PLATFORM_PROFILE() {
      return scanner.mobile ? actual.platformProfileFor("android") : actual.BUILD_PLATFORM_PROFILE;
    },
  };
});

vi.mock("$lib/components/vault/handoff/MobilePairingScanner.svelte", () => ({
  default: (_anchor: unknown, props: { onError: (cause: unknown) => void }) => {
    scanner.fail = () => props.onError(new Error("camera busy"));
  },
}));

vi.mock("$lib/stores/contacts.svelte", () => ({
  getContacts: () => ({ sendRequest: contactsApi.sendRequest }),
}));

function card(displayName: string, verificationCode: string, fullName: string | null = null): ParsedContactCard {
  return {
    displayName,
    fullName,
    color: 3,
    verificationCode,
    publicKey: `key-${displayName}`,
    contactId: `contact-${displayName}`,
    hasEndpoint: true,
    isSelf: false,
    existingState: null,
    pendingSent: false,
  };
}

describe("AddContactDialog", () => {
  let target: HTMLDivElement | null = null;
  let component: ReturnType<typeof mount> | null = null;

  beforeEach(() => {
    contactsApi.parseContactCard.mockReset();
    contactsApi.sendRequest.mockReset();
    target = document.createElement("div");
    document.body.append(target);
    component = mount(AddContactDialog, { target, props: { onClose: () => {} } });
    flushSync();
  });

  afterEach(async () => {
    if (component) await unmount(component);
    target?.remove();
    component = null;
    target = null;
  });

  function typeCode(text: string): void {
    const input = document.querySelector<HTMLTextAreaElement>("textarea");
    if (!input) throw new Error("The code field did not render");
    input.value = text;
    input.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
  }

  function sendButton(): HTMLButtonElement {
    const button = [...document.querySelectorAll<HTMLButtonElement>("button")]
      .find((entry) => entry.textContent?.trim() === "Send request");
    if (!button) throw new Error("The send button did not render");
    return button;
  }

  it("previews the full name the card shares under the display name, and only when it differs", async () => {
    contactsApi.parseContactCard.mockResolvedValueOnce(card("Bee", "2222", "Beatriz Ruiz"));
    typeCode("GANB-bee");
    await vi.waitFor(() => expect(document.body.textContent).toContain("2222"));
    expect(document.body.textContent).toContain("Beatriz Ruiz");

    contactsApi.parseContactCard.mockResolvedValueOnce(card("Ana Diaz", "3333", "ana diaz"));
    typeCode("GANB-ana");
    await vi.waitFor(() => expect(document.body.textContent).toContain("3333"));
    expect(document.body.textContent).not.toContain("ana diaz");
  });

  it("hides the previous card and refuses to send while a changed code is still being read", async () => {
    contactsApi.parseContactCard.mockResolvedValueOnce(card("Alice", "1111"));
    typeCode("GANB-alice");
    await vi.waitFor(() => expect(document.body.textContent).toContain("1111"));
    expect(sendButton().disabled).toBe(false);

    contactsApi.parseContactCard.mockReturnValueOnce(new Promise<ParsedContactCard>(() => {}));
    typeCode("GANB-bob");

    expect(document.body.textContent).not.toContain("1111");
    expect(sendButton().disabled).toBe(true);
  });

  it("drops a send failure that lands after the code changed", async () => {
    contactsApi.parseContactCard.mockResolvedValueOnce(card("Alice", "1111"));
    typeCode("GANB-alice");
    await vi.waitFor(() => expect(sendButton().disabled).toBe(false));
    let failSend = () => {};
    contactsApi.sendRequest.mockReturnValueOnce(new Promise<void>((_resolve, reject) => {
      failSend = () => reject(new Error("offline"));
    }));
    sendButton().click();
    flushSync();

    contactsApi.parseContactCard.mockReturnValueOnce(new Promise<ParsedContactCard>(() => {}));
    typeCode("GANB-bob");
    failSend();
    await new Promise((resolve) => setTimeout(resolve, 0));
    flushSync();

    expect(document.body.textContent).not.toContain("The request could not be sent");
  });

  async function failSendWith(code: string): Promise<void> {
    contactsApi.parseContactCard.mockResolvedValueOnce(card("Alice", "1111"));
    typeCode("GANB-alice");
    await vi.waitFor(() => expect(sendButton().disabled).toBe(false));
    contactsApi.sendRequest.mockRejectedValueOnce({ code, message: "refused" });
    sendButton().click();
    await vi.waitFor(() => expect(document.querySelector('[role="alert"]')).not.toBeNull());
  }

  function noticeButton(label: string): HTMLButtonElement | undefined {
    return [...document.querySelectorAll<HTMLButtonElement>("button")]
      .find((entry) => entry.getAttribute("aria-label") === label || entry.textContent?.trim() === label);
  }

  it.each(["recipient_unreachable", "mailbox_full", "key_unavailable", "failed"])("sends again in place after %s", async (code) => {
    await failSendWith(code);
    contactsApi.sendRequest.mockResolvedValueOnce();
    noticeButton("Retry")?.click();
    await vi.waitFor(() => expect(contactsApi.sendRequest).toHaveBeenCalledTimes(2));
    expect(contactsApi.sendRequest.mock.lastCall?.[0]).toBe("GANB-alice");
  });

  it("offers the mailbox setup instead of a retry when the sender has no mailbox", async () => {
    await failSendWith("own_mailbox_missing");
    expect(noticeButton("Retry")).toBeUndefined();
    noticeButton("Set up invitations")?.click();
    const launcher = getSettingsLauncher();
    onTestFinished(() => launcher.close());
    expect(launcher.targetSection).toBe("contacts");
    expect(launcher.targetContactsTab).toBe("invitations");
  });

  it("replaces a failed scan notice with what a pasted code says", async () => {
    if (component) await unmount(component);
    scanner.mobile = true;
    onTestFinished(() => { scanner.mobile = false; });
    component = mount(AddContactDialog, { target: target ?? document.body, props: { onClose: () => {} } });
    flushSync();
    const scanButton = [...document.querySelectorAll<HTMLButtonElement>("button")]
      .find((entry) => entry.textContent?.trim() === "Scan QR code");
    if (!scanButton) throw new Error("The scan button did not render");
    scanButton.click();
    flushSync();
    scanner.fail();
    flushSync();
    expect(document.body.textContent).toContain("The camera could not be started");

    contactsApi.parseContactCard.mockResolvedValueOnce({ ...card("Alice", "1111"), existingState: "active" });
    typeCode("GANB-alice");
    await vi.waitFor(() => expect(document.body.textContent).toContain("1111"));

    expect(document.body.textContent).toContain("Already a contact");
    expect(document.body.textContent).not.toContain("The camera could not be started");
  });
});
