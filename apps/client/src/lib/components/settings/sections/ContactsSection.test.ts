// @vitest-environment jsdom

import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Contact } from "$lib/api/contacts";
import ContactsSection from "./ContactsSection.svelte";

function person(id: string, displayName: string): Contact {
  return {
    id, publicKey: `key-${id}`, displayName, fullName: null, color: 1, state: "active", inviteTrust: "not_allowed", inviteTrustExpiresAt: null,
    messageTrust: "not_allowed", messageTrustExpiresAt: null, acceptedAt: null, blockedAt: null, revision: 1, createdAt: "", updatedAt: "",
  } satisfies Contact;
}

const stores = vi.hoisted(() => ({
  contacts: {
    activeContacts: [] as unknown[],
    blocked: [] as unknown[],
    receivedPending: [] as unknown[],
    sentPending: [] as unknown[],
    loaded: true,
    error: null,
    card: null as unknown,
    cardError: null,
    cardLoading: false,
    identity: null,
    loadCard: vi.fn<() => Promise<void>>(),
    regenerateCard: vi.fn<() => Promise<void>>(),
    ensureLoaded: vi.fn<() => Promise<void>>(),
    syncRequests: () => Promise.resolve(),
    accept: vi.fn<(row: unknown, trust: unknown) => Promise<void>>(),
    decline: vi.fn<(row: unknown) => Promise<void>>(),
    cancel: vi.fn<(row: unknown) => Promise<void>>(),
    unblock: vi.fn<(row: unknown) => Promise<void>>(),
    filter(query: string): unknown[] {
      return this.activeContacts.filter((contact) => (contact as { displayName: string }).displayName.toLowerCase().includes(query.toLowerCase()));
    },
  },
  server: { setup: { phase: "none" } as object, openDialog: vi.fn<() => void>(), refresh: vi.fn<() => Promise<void>>(), read: () => Promise.resolve(), follow: () => () => undefined },
}));
vi.mock("$lib/stores/contacts.svelte", () => ({ getContacts: () => stores.contacts }));
vi.mock("$lib/stores/invitation-server.svelte", () => ({ getInvitationServer: () => stores.server }));
vi.mock("$lib/stores/invitation-codes.svelte", () => ({
  getInvitationCodes: () => ({ waiting: [], redeem: { phase: "closed" }, startWaiting: () => Promise.resolve(), removeWaiting: () => undefined }),
}));
vi.mock("$lib/stores/invitations.svelte", () => ({
  getInvitations: () => ({
    data: { invitations: [], approvals: [], transfers: [] }, action: null, failure: null, now: 0, highlightedId: null,
    start: () => undefined, setInboxVisible: () => undefined, clearHighlight: () => undefined, isUnread: () => false,
  }),
}));

describe("ContactsSection", () => {
  let target: HTMLDivElement;
  let component: ReturnType<typeof mount> | undefined;

  beforeEach(() => {
    Object.assign(stores.contacts, { activeContacts: [], blocked: [], receivedPending: [], sentPending: [], card: null });
    stores.contacts.regenerateCard.mockReset().mockResolvedValue(undefined);
    stores.contacts.ensureLoaded.mockReset().mockResolvedValue(undefined);
    for (const change of [stores.contacts.accept, stores.contacts.decline, stores.contacts.cancel, stores.contacts.unblock]) change.mockReset().mockResolvedValue(undefined);
    stores.contacts.loadCard.mockReset().mockResolvedValue(undefined);
    stores.server.refresh.mockReset().mockResolvedValue(undefined);
    stores.server.openDialog.mockReset();
    stores.server.setup = { phase: "none" };
    target = document.createElement("div");
    document.body.append(target);
  });

  afterEach(async () => {
    if (component) await unmount(component);
    component = undefined;
    target.remove();
    vi.unstubAllGlobals();
  });

  async function settle(): Promise<void> {
    for (let round = 0; round < 12; round += 1) await tick();
    flushSync();
  }

  /** Waits for a dialog the page loads on first open. */
  async function openDialog(): Promise<void> {
    flushSync();
    await vi.dynamicImportSettled();
    await settle();
  }

  async function mountPage(platform = "linux"): Promise<void> {
    vi.stubGlobal("__GANBARU_BUILD_PLATFORM__", platform);
    component = mount(ContactsSection, { target });
    flushSync();
    await settle();
  }

  function button(label: string, root: ParentNode = target): HTMLButtonElement {
    const found = [...root.querySelectorAll<HTMLButtonElement>("button")].find((entry) => entry.textContent?.trim() === label);
    if (!found) throw new Error(`the ${label} button is missing`);
    return found;
  }

  /** The page's section headings and row labels, in reading order. */
  function outline(): string[] {
    const labels = ["Your code", "People", "Blocked people", "Waiting for you", "Shared with you", "Invitation server"];
    return [...target.querySelectorAll("h2, div")]
      .filter((entry) => entry.tagName === "H2" || (entry.childElementCount === 0 && labels.includes(entry.textContent ?? "")))
      .map((entry) => entry.textContent ?? "");
  }

  const EVERY_ROW = ["Contacts", "Your code", "People", "Invitations", "Waiting for you", "Shared with you", "Invitation server", "Permissions for new contacts"];

  it("lists every row on the first visit, with the actions a new person needs", async () => {
    await mountPage();
    expect(outline()).toEqual(EVERY_ROW);
    expect(target.querySelector("li")).toBeNull();
    expect([...target.querySelectorAll("button")].map((entry) => entry.textContent?.trim())).toEqual(["Show code", "Add contact", "Set up", "Ask every time", "Ask every time"]);
    button("Set up").click();
    expect(stores.server.openDialog).toHaveBeenCalledTimes(1);
  });

  it("offers to set up the server again once the vault's full copy stopped delivering", async () => {
    const setup = { phase: "exists", relayAddress: "home.example.com:43824", created: null, vaultServer: null, refreshing: null };
    stores.server.setup = setup;
    await mountPage();
    expect(target.textContent).toContain("home.example.com:43824");
    expect(target.textContent).not.toContain("Set up");
    if (component) await unmount(component);
    stores.server.setup = { ...setup, vaultServer: { state: "off", host: "192.168.1.20" } };
    await mountPage();
    expect(target.textContent).not.toContain("home.example.com:43824");
    button("Set up").click();
    expect(stores.server.openDialog).toHaveBeenCalledTimes(1);
  });

  it("shows the person's own code from its row and reads it again only when it is missing", async () => {
    await mountPage();
    expect(stores.contacts.loadCard).toHaveBeenCalledTimes(1);
    button("Show code").click();
    await openDialog();
    expect(stores.contacts.loadCard).toHaveBeenCalledTimes(2);
    expect(document.querySelector("[role=dialog]")?.textContent).toContain("Your code");
  });

  it("replaces the person's code from its dialog and says what happened to the old one", async () => {
    stores.contacts.card = { text: "code", verificationCode: "1234", endpointHint: "host", hasMailbox: false, qr: { width: 1, modules: [true] } };
    await mountPage();
    button("Show code").click();
    await openDialog();
    expect(document.querySelector("[role=dialog] svg[role=img]")).not.toBeNull();
    expect(document.querySelector("[role=dialog]")?.textContent).toContain("1234");
    button("Regenerate", document).click();
    await settle();
    expect(stores.contacts.regenerateCard).toHaveBeenCalledTimes(1);
    expect(document.querySelector("[role=dialog]")?.textContent).toContain("The old code no longer works for new requests");
  });

  it("shows nothing until everything it lists was read, then all of it together", async () => {
    let answer: () => void = () => undefined;
    stores.server.refresh.mockReturnValue(new Promise<void>((done) => { answer = done; }));
    stores.contacts.activeContacts = [person("c", "Carol")];
    await mountPage();
    expect(target.textContent?.trim()).toBe("");
    answer();
    await settle();
    expect(target.textContent).toContain("Carol");
    expect(target.textContent).toContain("Invitation server");
  });

  it("answers a request where it waits and cancels a sent one on the person's row", async () => {
    stores.contacts.receivedPending = [{ id: "a", displayName: "Alice", color: 1, verificationCode: "1234", publicKey: "key-a", revision: 1 }];
    stores.contacts.sentPending = [{ id: "d", displayName: "Dan", color: 1, verificationCode: "5678", publicKey: "key-d", revision: 2, lastErrorCode: null }];
    await mountPage();
    expect(outline()).toEqual(EVERY_ROW);
    expect(target.textContent).toContain("Alice wants to be your contact");
    expect(target.textContent).toContain("Request sent");
    button("Accept").click();
    button("Cancel").click();
    await settle();
    expect(stores.contacts.accept.mock.lastCall?.[0]).toMatchObject({ id: "a" });
    expect(stores.contacts.cancel.mock.lastCall?.[0]).toMatchObject({ id: "d" });
  });

  it("offers search only for a long list", async () => {
    stores.contacts.activeContacts = Array.from({ length: 8 }, (_, index) => person(`${index}`, `Person ${index}`));
    await mountPage();
    expect(target.querySelector("input[type=search]")).toBeNull();
    if (component) await unmount(component);
    stores.contacts.activeContacts = Array.from({ length: 9 }, (_, index) => person(`${index}`, `Person ${index}`));
    await mountPage();
    expect(target.querySelector("input")).not.toBeNull();
  });

  it("lists blocked people after the contacts, with the way to unblock them", async () => {
    stores.contacts.blocked = [person("b", "Bob")];
    await mountPage();
    expect(outline().slice(0, 5)).toEqual(["Contacts", "Your code", "People", "Blocked people", "Invitations"]);
    expect(target.textContent).toContain("Bob");
    button("Unblock").click();
    await settle();
    expect(stores.contacts.unblock.mock.lastCall?.[0]).toMatchObject({ id: "b" });
  });

  it("has no invitation server on a phone and never reads one", async () => {
    await mountPage("android");
    expect(target.textContent).not.toContain("Invitation server");
    expect(stores.server.refresh).not.toHaveBeenCalled();
  });
});
