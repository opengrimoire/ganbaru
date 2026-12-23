// @vitest-environment jsdom

import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { CollaborationError, type PersonMailboxStatus } from "$lib/api/collaboration";
import { SyncCompanionError, type SyncCompanionOn } from "$lib/api/sync";
import { setActiveVaultIdentity } from "$lib/vault/active-vault";
import { getInvitationServer } from "$lib/stores/invitation-server.svelte";
import InvitationServerDialog from "./InvitationServerDialog.svelte";

const api = vi.hoisted(() => ({
  loadPersonMailbox: vi.fn<() => Promise<PersonMailboxStatus | null>>(),
  createPersonMailbox: vi.fn<(code: string) => Promise<void>>(),
  loadVaultRelay: vi.fn<() => Promise<PersonMailboxStatus | null>>(),
  createPersonMailboxOnVaultRelay: vi.fn<() => Promise<void>>(),
  getSyncCompanionHost: vi.fn<() => Promise<string | null>>(),
  turnOnSyncCompanion: vi.fn<(address: string) => Promise<SyncCompanionOn>>(),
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

vi.mock("$lib/api/sync", async (importOriginal) => ({
  ...(await importOriginal<typeof import("$lib/api/sync")>()),
  getSyncCompanionHost: api.getSyncCompanionHost,
  turnOnSyncCompanion: api.turnOnSyncCompanion,
}));

const RELAY = "relay.example:7443";
const CODE = "ganbaru-relay:setup";
const VAULT_RELAY = "vault-relay.example:7443";
const NETWORK_ADDRESS = "whose owner can see your network address";

/** Settles the reads a mount or a click starts and renders what they resolved to. */
async function settle(): Promise<void> {
  for (let round = 0; round < 8; round += 1) {
    await tick();
    await Promise.resolve();
  }
  flushSync();
}

/** jsdom has no Web Animations API, so transitions get an animation that finishes on the next microtask. */
function finishedAnimation(): Animation {
  const animation = { onfinish: null, cancel: () => undefined, currentTime: 0, playState: "finished", effect: null } as unknown as Animation;
  queueMicrotask(() => animation.onfinish?.(new Event("finish") as AnimationPlaybackEvent));
  return animation;
}

beforeAll(() => {
  Element.prototype.animate = finishedAnimation;
});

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
    api.getSyncCompanionHost.mockReset().mockResolvedValue(null);
    api.turnOnSyncCompanion.mockReset().mockResolvedValue({ step: "done", addressAnswered: true });
    api.changed = null;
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

  it("puts focus on the code field when it lands without a mailbox and opens the steps that set up a relay", async () => {
    await mountSetup();
    expect(document.activeElement).toBe(codeInput());
    const guide = [...dialog().querySelectorAll("button")].find((button) => button.textContent?.includes("How to get one"));
    guide?.click();
    await vi.waitFor(() => expect(document.body.textContent).toContain(" relay setup --endpoint "));
    expect(document.body.textContent).not.toContain(" anchor setup ");
    const docker = [...document.querySelectorAll<HTMLInputElement>("input[type=radio]")]
      .find((radio) => radio.closest("label")?.textContent?.trim() === "Docker");
    docker?.click();
    await vi.waitFor(() => expect(document.body.textContent).toContain("sudo docker exec ganbaru-server /usr/local/bin/ganbaru-server relay setup "));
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
    expect(dialog().textContent).toContain("This vault's server can't be used anymore");
    expect(retryButton()?.getAttribute("aria-label")).toBe("Check again");

    api.loadVaultRelay.mockResolvedValue(null);
    retryButton()?.click();
    await settle();
    expect(api.createPersonMailboxOnVaultRelay).toHaveBeenCalledTimes(1);
    expect(vaultButton()).toBeNull();
    expect(dialog().querySelector("form")).not.toBeNull();
  });

  describe("with a full copy that does not deliver to other people yet", () => {
    const HOST = "192.168.1.20";
    const PUBLIC = "home.example.com";

    function buttonNamed(name: string): HTMLButtonElement {
      const button = [...dialog().querySelectorAll<HTMLButtonElement>("button")].find((entry) => entry.textContent?.trim() === name);
      if (button === undefined) throw new Error(`the ${name} button is missing`);
      return button;
    }

    beforeEach(() => {
      // jsdom runs no animations, so the commands swap as with reduced motion.
      vi.stubGlobal("matchMedia", (query: string) => ({ matches: query.includes("prefers-reduced-motion"), media: query }));
    });

    afterEach(() => vi.unstubAllGlobals());

    async function openFullCopy(): Promise<void> {
      api.getSyncCompanionHost.mockResolvedValue(HOST);
      await mountSetup();
      vaultButton()?.click();
      await settle();
    }

    it("fills in the server's own address only when other people can reach it", async () => {
      api.getSyncCompanionHost.mockResolvedValue(PUBLIC);
      await mountSetup();
      vaultButton()?.click();
      await settle();
      expect(codeInput().value).toBe(PUBLIC);
    });

    it("asks for the address first and turns nothing on yet", async () => {
      await openFullCopy();
      expect(codeInput().value).toBe("");
      expect(createButton().disabled).toBe(true);
      expect(document.activeElement).toBe(codeInput());
      expect(dialog().textContent).not.toContain("Only people on the same network");
      enterCode(HOST);
      expect(dialog().textContent).toContain("Only people on the same network can reach this address");
      expect(dialog().textContent).not.toContain("setup code");
      expect(api.turnOnSyncCompanion).not.toHaveBeenCalled();
      enterCode(PUBLIC);
      expect(dialog().textContent).not.toContain("Only people on the same network");
      enterCode(" ");
      expect(createButton().disabled).toBe(true);
    });

    it("shows the port commands for the way the server was installed", async () => {
      await openFullCopy();
      expect(dialog().textContent).toContain("PublishPort=43824:43824");
      buttonNamed("Docker").click();
      await vi.waitFor(() => expect(dialog().textContent).toContain("-p 43824:43824"));
      await vi.waitFor(() => expect(dialog().textContent).not.toContain("ufw"));
    });

    it("moves between the install kinds with the arrow keys", async () => {
      await openFullCopy();
      buttonNamed("Podman").focus();
      buttonNamed("Podman").dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true, cancelable: true }));
      await settle();
      expect(buttonNamed("Docker").getAttribute("aria-selected")).toBe("true");
    });

    it("turns delivery on at the typed address, creates the mailbox there, and stays on its screen meanwhile", async () => {
      let finish: (on: SyncCompanionOn) => void = () => undefined;
      api.turnOnSyncCompanion.mockReturnValue(new Promise((done) => { finish = done; }));
      await openFullCopy();
      enterCode(PUBLIC);
      submitForm();
      expect(createButton().textContent).toContain("Setting up");
      expect(buttonNamed("Back").disabled).toBe(true);
      expect(codeInput().disabled).toBe(true);
      api.loadPersonMailbox.mockResolvedValue({ relayAddress: `${PUBLIC}:43824` });
      finish({ step: "done", addressAnswered: false });
      await settle();
      expect(api.turnOnSyncCompanion).toHaveBeenCalledWith(PUBLIC);
      expect(api.createPersonMailboxOnVaultRelay).toHaveBeenCalledTimes(1);
      expect(dialog().querySelector("[role=status]")?.textContent).toContain(`Invitations go through ${PUBLIC}:43824`);
      expect(dialog().textContent).toContain("Couldn't check from here");
    });

    it.each([
      ["addressClosed", "Nothing answers at that address", true],
      ["unsupported", "Linux 5.13 or later with Landlock; a separate encrypted server works too", true],
      ["portTaken", "uses port 43824", true],
      ["noSpace", "enough free space", true],
      ["invalidAddress", "Enter only the address", false],
    ] as const)("shows %s below the address and keeps it", async (problem, message, retries) => {
      api.turnOnSyncCompanion.mockRejectedValueOnce(new SyncCompanionError(problem));
      await openFullCopy();
      enterCode(PUBLIC);
      submitForm();
      await settle();
      expect(dialog().querySelector("[role=alert]")?.textContent).toContain(message);
      expect(codeInput().value).toBe(PUBLIC);
      expect(retryButton() !== null).toBe(retries);
      expect(api.createPersonMailboxOnVaultRelay).not.toHaveBeenCalled();
    });

    it("goes back to the choice without a trace of the failed try", async () => {
      api.turnOnSyncCompanion.mockRejectedValueOnce(new SyncCompanionError("addressClosed"));
      await openFullCopy();
      submitForm();
      await settle();
      buttonNamed("Back").click();
      await settle();
      expect(dialog().querySelector("[role=alert]")).toBeNull();
      expect(dialog().textContent).toContain("Or another server's setup code");
      expect(document.activeElement).toBe(vaultButton());
      enterCode(CODE);
      submitForm();
      expect(api.createPersonMailbox).toHaveBeenCalledWith(CODE);
      expect(dialog().textContent).toContain("setup code");
    });

    it("turns the delivery of an existing mailbox on again at the address people had", async () => {
      api.getSyncCompanionHost.mockResolvedValue(HOST);
      api.loadPersonMailbox.mockResolvedValue({ relayAddress: `${PUBLIC}:43824` });
      await mountSetup();
      expect(codeInput().value).toBe(PUBLIC);
      expect(dialog().textContent).not.toContain("setup code");
      expect(buttonNamed("Cancel").disabled).toBe(false);
      api.getSyncCompanionHost.mockResolvedValue(null);
      submitForm();
      await settle();
      expect(api.turnOnSyncCompanion).toHaveBeenCalledWith(PUBLIC);
      expect(dialog().querySelector("[role=status]")?.textContent).toContain(`Invitations go through ${PUBLIC}:43824`);
      expect(dialog().textContent).not.toContain("Share your contact code again");
    });

    it("turns the delivery on for shared items and leaves a mailbox on another server where it is", async () => {
      api.getSyncCompanionHost.mockResolvedValue(HOST);
      api.loadPersonMailbox.mockResolvedValue({ relayAddress: RELAY });
      api.createPersonMailboxOnVaultRelay.mockRejectedValue(new CollaborationError("mailbox_exists", "another server"));
      await mountSetup();
      expect(codeInput().value).toBe("");
      api.getSyncCompanionHost.mockResolvedValue(null);
      enterCode(PUBLIC);
      submitForm();
      await settle();
      expect(dialog().querySelector("[role=alert]")).toBeNull();
      expect(dialog().querySelector("[role=status]")?.textContent).toContain(`Invitations go through ${RELAY}`);
    });
  });
});
