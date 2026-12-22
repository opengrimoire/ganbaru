// @vitest-environment jsdom

import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { PersonMailboxStatus } from "$lib/api/collaboration";
import { setActiveVaultIdentity } from "$lib/vault/active-vault";
import ContactsInvitationsTab from "./ContactsInvitationsTab.svelte";

const api = vi.hoisted(() => ({
  loadPersonMailbox: vi.fn<() => Promise<PersonMailboxStatus | null>>(),
}));
vi.mock("$lib/api/collaboration", async (importOriginal) => ({
  ...(await importOriginal<typeof import("$lib/api/collaboration")>()),
  loadPersonMailbox: api.loadPersonMailbox,
  createPersonMailbox: vi.fn<(code: string) => Promise<void>>(),
  onCollaborationChanged: () => Promise.resolve(() => undefined),
}));

/** An inbox that has not loaded yet, which is all the mailbox placement needs. */
const invitations = vi.hoisted(() => ({
  data: null,
  action: null,
  failure: null,
  now: 0,
  highlightedId: null,
  requestedDirection: null,
  start: () => undefined,
  setInboxVisible: () => undefined,
  takeRequestedDirection: () => null,
  clearHighlight: () => undefined,
  isUnread: () => false,
  retry: () => undefined,
  dismissError: () => undefined,
  act: () => undefined,
}));
vi.mock("$lib/stores/invitations.svelte", () => ({ getInvitations: () => invitations }));

const codes = vi.hoisted(() => ({
  waiting: [],
  redeem: { phase: "closed" },
  startWaiting: () => Promise.resolve(),
  openRedeem: () => undefined,
  removeWaiting: () => undefined,
}));
vi.mock("$lib/stores/invitation-codes.svelte", () => ({ getInvitationCodes: () => codes }));

describe("ContactsInvitationsTab", () => {
  let target: HTMLDivElement;
  let component: ReturnType<typeof mount> | undefined;
  let vaults = 0;

  beforeEach(() => {
    setActiveVaultIdentity(`vault-${++vaults}`);
    api.loadPersonMailbox.mockReset().mockResolvedValue(null);
    target = document.createElement("div");
    document.body.append(target);
  });

  afterEach(async () => {
    if (component) await unmount(component);
    component = undefined;
    target.remove();
    vi.unstubAllGlobals();
  });

  async function mountTab(platform: string): Promise<void> {
    vi.stubGlobal("__GANBARU_BUILD_PLATFORM__", platform);
    component = mount(ContactsInvitationsTab, { target });
    flushSync();
    for (let round = 0; round < 12; round += 1) await tick();
    flushSync();
  }

  it("opens with the mailbox setup above the inbox on a computer", async () => {
    await mountTab("linux");
    const sections = [...target.querySelectorAll("section")];
    expect(sections[0]?.hasAttribute("data-mailbox-setup")).toBe(true);
    expect(sections.some((section) => section.classList.contains("inbox"))).toBe(true);
    expect(api.loadPersonMailbox).toHaveBeenCalled();
  });

  it("shows nothing until the mailbox answers, then everything together", async () => {
    let answer: (mailbox: PersonMailboxStatus | null) => void = () => undefined;
    const mailbox = { relayAddress: "relay.example:7443" };
    api.loadPersonMailbox.mockResolvedValue(mailbox).mockReturnValueOnce(new Promise((resolve) => { answer = resolve; }));
    await mountTab("linux");
    expect(target.querySelector("section")).toBeNull();
    answer(mailbox);
    for (let round = 0; round < 12; round += 1) await tick();
    flushSync();
    expect(target.querySelector("[data-mailbox-setup]")?.textContent).toContain(mailbox.relayAddress);
    expect(target.querySelector("section.inbox")).not.toBeNull();
  });

  it("shows no mailbox setup on a phone and never reads the mailbox", async () => {
    await mountTab("android");
    expect(target.querySelector("[data-mailbox-setup]")).toBeNull();
    expect(target.querySelector("section.inbox")).not.toBeNull();
    expect(api.loadPersonMailbox).not.toHaveBeenCalled();
  });
});
