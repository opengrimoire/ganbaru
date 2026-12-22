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
  server: { setup: { phase: "none" }, openDialog: vi.fn<() => void>(), refresh: vi.fn<() => Promise<void>>(), read: () => Promise.resolve(), follow: () => () => undefined },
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
    Object.assign(stores.contacts, { activeContacts: [], blocked: [], receivedPending: [], sentPending: [] });
    stores.contacts.ensureLoaded.mockReset().mockResolvedValue(undefined);
    for (const change of [stores.contacts.accept, stores.contacts.decline, stores.contacts.cancel, stores.contacts.unblock]) change.mockReset().mockResolvedValue(undefined);
    stores.server.refresh.mockReset().mockResolvedValue(undefined);
    stores.server.openDialog.mockReset();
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

  async function mountPage(platform = "linux"): Promise<void> {
    vi.stubGlobal("__GANBARU_BUILD_PLATFORM__", platform);
    component = mount(ContactsSection, { target });
    flushSync();
    await settle();
  }

  function button(label: string): HTMLButtonElement {
    const found = [...target.querySelectorAll<HTMLButtonElement>("button")].find((entry) => entry.textContent?.trim() === label);
    if (!found) throw new Error(`the ${label} button is missing`);
    return found;
  }

  function headings(): string[] {
    return [...target.querySelectorAll("h3")].map((heading) => heading.textContent ?? "");
  }

  it("starts with one line, the add button, and the server row", async () => {
    await mountPage();
    expect(target.textContent).toContain("Share projects, notes, and chats with people you add");
    expect(headings()).toEqual([]);
    expect([...target.querySelectorAll("button")].map((entry) => entry.textContent?.trim())).toEqual(["Add contact", "Set up"]);
    button("Set up").click();
    expect(stores.server.openDialog).toHaveBeenCalledTimes(1);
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
    expect(headings()).toEqual(["Waiting for you", "People"]);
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

  it("folds blocked people into one row that opens in place", async () => {
    stores.contacts.blocked = [person("b", "Bob")];
    await mountPage();
    expect(target.textContent).not.toContain("Bob");
    button("Blocked (1)").click();
    flushSync();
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
