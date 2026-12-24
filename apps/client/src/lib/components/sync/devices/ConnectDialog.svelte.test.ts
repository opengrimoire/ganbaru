// @vitest-environment jsdom

import { createRawSnippet, flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import type { VaultBootstrapOutcome } from "$lib/api/sync-devices";
import type { SyncServerAddStep } from "$lib/api/sync";
import { SERVER_ADDRESS_COMMANDS } from "$lib/sync/server-setup";
import ConnectDialog from "./ConnectDialog.svelte";

const joinVaultThroughServer = vi.hoisted(() => vi.fn<(code: string) => Promise<VaultBootstrapOutcome>>());
const recoverVaultThroughServer = vi.hoisted(() => vi.fn<(code: string, kit: string) => Promise<VaultBootstrapOutcome>>());
vi.mock("$lib/api/sync-devices", () => ({ joinVaultThroughServer, recoverVaultThroughServer }));
const writeTextToClipboard = vi.hoisted(() => vi.fn<(text: string) => Promise<void>>());
vi.mock("$lib/utils/clipboard", () => ({ writeTextToClipboard }));

const addSyncServer = vi.hoisted(() => vi.fn<(code: string, takeAnchor: boolean) => Promise<SyncServerAddStep>>());
vi.mock("$lib/api/sync", async (importOriginal) => ({ ...(await importOriginal<typeof import("$lib/api/sync")>()), addSyncServer }));

const CODE = "ganbaru-anchor:abc";
const KIT = "AAAA-BBBB-CCCC";
const ACTIVATED: VaultBootstrapOutcome = { transferId: "t", activated: true, inProgress: false };

/** jsdom has no Web Animations API, so transitions get an animation that finishes on the next microtask. */
function finishedAnimation(): Animation {
  const animation = { onfinish: null, cancel: () => undefined, currentTime: 0, playState: "finished", effect: null } as unknown as Animation;
  queueMicrotask(() => animation.onfinish?.(new Event("finish") as AnimationPlaybackEvent));
  return animation;
}

/** The button in `root` whose visible text is `name`. */
function buttonNamed(root: ParentNode, name: string): HTMLButtonElement {
  const button = Array.from(root.querySelectorAll("button")).find((candidate) => candidate.textContent?.trim() === name);
  if (!button) throw new Error(`missing button ${name}`);
  return button;
}

/** Opens the comparison of the answers to `question`, and reads what it calls each one. */
function comparedOptions(root: ParentNode, question: string): (string | undefined)[] {
  const asked = Array.from(root.querySelectorAll("p")).find((element) => element.textContent === question);
  if (!asked?.parentElement) throw new Error(`missing question ${question}`);
  buttonNamed(asked.parentElement, "What's the difference?").click();
  flushSync();
  return Array.from(document.querySelectorAll("button[aria-pressed] > span:first-child"))
    .map((label) => label.textContent?.replace(/\s+/g, " ").trim());
}

beforeAll(() => {
  Element.prototype.animate = finishedAnimation;
  // jsdom does not lay out, so it has no scrollIntoView.
  Element.prototype.scrollIntoView = () => undefined;
});

describe("ConnectDialog", () => {
  let target: HTMLDivElement;
  let component: ReturnType<typeof mount> | null = null;
  const onSubmit = vi.fn();
  const onClose = vi.fn();
  const onServerActivated = vi.fn();

  beforeEach(() => {
    joinVaultThroughServer.mockReset();
    recoverVaultThroughServer.mockReset();
    writeTextToClipboard.mockReset();
    onSubmit.mockReset();
    onClose.mockReset();
    onServerActivated.mockReset();
    target = document.createElement("div");
    document.body.append(target);
    component = mount(ConnectDialog, {
      target,
      props: { busy: false, enrollmentCode: null, error: null, onSubmit, onEdit: vi.fn(), onClose, onServerActivated },
    });
    flushSync();
  });

  afterEach(async () => {
    if (component) await unmount(component);
    target.remove();
    component = null;
    vi.restoreAllMocks();
  });

  function field(id: string): HTMLInputElement {
    const input = target.querySelector<HTMLInputElement>(`#${id}`);
    if (!input) throw new Error(`missing field ${id}`);
    return input;
  }

  function enter(input: HTMLInputElement, value: string): void {
    input.value = value;
    input.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
  }

  function submitButton(): HTMLButtonElement {
    const button = target.querySelector<HTMLButtonElement>("[data-connect-submit]");
    if (!button) throw new Error("missing submit button");
    return button;
  }

  async function chooseServer(): Promise<void> {
    target.querySelector<HTMLButtonElement>("#connect-tab-server")?.click();
    await tick();
    flushSync();
  }

  async function showKit(): Promise<void> {
    const button = [...target.querySelectorAll<HTMLButtonElement>("button")]
      .find((candidate) => candidate.textContent?.includes("recovery kit"));
    if (!button) throw new Error("missing kit toggle");
    button.click();
    await tick();
    flushSync();
  }

  async function submit(): Promise<void> {
    submitButton().click();
    await tick();
    await vi.waitFor(() => expect(field("server-connect-code").disabled).toBe(false));
  }

  it("hands a pairing code to the panel from the computer tab", () => {
    const input = target.querySelector<HTMLInputElement>('input[type="text"]');
    if (!input) throw new Error("missing pairing field");
    expect(submitButton().disabled).toBe(true);
    enter(input, "  pairing-code \n");
    submitButton().click();
    expect(onSubmit).toHaveBeenCalledWith("pairing-code");
    expect(joinVaultThroughServer).not.toHaveBeenCalled();
  });

  it("moves between the sources with the arrow keys and keeps one tab in the tab order", async () => {
    const computer = target.querySelector<HTMLButtonElement>("#connect-tab-computer");
    const server = target.querySelector<HTMLButtonElement>("#connect-tab-server");
    if (!computer || !server) throw new Error("missing source tabs");
    expect([computer.tabIndex, server.tabIndex]).toEqual([0, -1]);
    computer.focus();
    computer.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }));
    await vi.waitFor(() => expect(document.activeElement).toBe(server));
    expect(server.getAttribute("aria-selected")).toBe("true");
    expect([computer.tabIndex, server.tabIndex]).toEqual([-1, 0]);
    expect(field("server-connect-code")).toBeTruthy();
    server.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }));
    await vi.waitFor(() => expect(document.activeElement).toBe(computer));
    expect(field("pairing-code")).toBeTruthy();
  });

  it("recommends no way to install a server that already runs", async () => {
    await chooseServer();
    expect(comparedOptions(target, "How did you install the server?")).toEqual(["Podman", "Docker", "Binary"]);
  });

  it("joins a server that already runs, so it asks what it runs with and skips where to run it and how to install it", async () => {
    await chooseServer();
    expect(target.querySelectorAll("ol > li")).toHaveLength(6);
    expect(target.textContent).toContain("How did you install the server?");
    expect(target.textContent).not.toContain("Who owns the server?");
    expect(target.textContent).not.toContain("create the data folder");
    expect(target.textContent?.match(/On the server,/g)).toHaveLength(1);
  });

  it("shows how to find the server's address, asks for it, and fills it in the command that prints the setup code", async () => {
    writeTextToClipboard.mockResolvedValue(undefined);
    await chooseServer();
    const [find, copy] = target.querySelectorAll<HTMLButtonElement>("[data-copy-command]");
    if (!find || !copy) throw new Error("missing copy button");
    find.click();
    await vi.waitFor(() => expect(writeTextToClipboard).toHaveBeenCalledWith(SERVER_ADDRESS_COMMANDS.home));
    expect(target.textContent).toMatch(/ anchor setup --endpoint <address>:43823/);
    const address = target.querySelector<HTMLInputElement>("[data-server-address]");
    if (!address) throw new Error("missing address field");
    enter(address, "192.168.1.20");
    const idleLabel = copy.getAttribute("aria-label");
    copy.click();
    await vi.waitFor(() => expect(copy.getAttribute("aria-label")).not.toBe(idleLabel));
    expect(writeTextToClipboard).toHaveBeenCalledWith(expect.stringMatching(/ anchor setup --endpoint 192\.168\.1\.20:43823$/));
  });

  it("shows a pasted setup code by its ends and joins with the whole code", async () => {
    const pasted = "ganbaru-anchor:AbCdEfGhIjKlMnOpQrSt";
    joinVaultThroughServer.mockResolvedValue(ACTIVATED);
    await chooseServer();
    const event = new Event("paste", { bubbles: true, cancelable: true });
    Object.defineProperty(event, "clipboardData", { value: { getData: () => `${pasted}\n` } });
    field("server-connect-code").dispatchEvent(event);
    flushSync();
    expect(field("server-connect-code").value).toBe("ganbaru-anchor:AbCd••••QrSt");
    expect(target.textContent).not.toContain(pasted);
    await submit();
    expect(joinVaultThroughServer).toHaveBeenCalledWith(pasted);
  });

  it("joins through the server with only the trimmed setup code", async () => {
    joinVaultThroughServer.mockResolvedValue(ACTIVATED);
    await chooseServer();
    expect(submitButton().disabled).toBe(true);
    enter(field("server-connect-code"), `  ${CODE}\n`);
    await submit();
    expect(joinVaultThroughServer).toHaveBeenCalledWith(CODE);
    expect(recoverVaultThroughServer).not.toHaveBeenCalled();
    expect(onServerActivated).toHaveBeenCalledOnce();
    expect(field("server-connect-code").value).toBe("");
  });

  it("needs the kit once it is shown and recovers with it", async () => {
    recoverVaultThroughServer.mockResolvedValue(ACTIVATED);
    await chooseServer();
    enter(field("server-connect-code"), CODE);
    await showKit();
    expect(submitButton().disabled).toBe(true);
    enter(field("server-connect-kit"), KIT);
    await submit();
    expect(recoverVaultThroughServer).toHaveBeenCalledWith(CODE, KIT);
    expect(joinVaultThroughServer).not.toHaveBeenCalled();
    expect(onServerActivated).toHaveBeenCalledOnce();
  });

  it("forgets the kit after a refusal, keeps the code, and logs nothing", async () => {
    const warn = vi.spyOn(console, "warn");
    const failure = vi.spyOn(console, "error");
    recoverVaultThroughServer.mockRejectedValue("read the recovery kit: invalid length");
    await chooseServer();
    enter(field("server-connect-code"), CODE);
    await showKit();
    enter(field("server-connect-kit"), KIT);
    await submit();
    expect(onServerActivated).not.toHaveBeenCalled();
    expect(field("server-connect-kit").value).toBe("");
    expect(field("server-connect-code").value).toBe(CODE);
    expect(target.textContent).not.toContain(KIT);
    expect(target.querySelector('[role="alert"]')?.textContent).toContain("recovery kit");
    expect(warn).not.toHaveBeenCalled();
    expect(failure).not.toHaveBeenCalled();
  });

  it("explains that the server waits for the anchor and keeps the code for a retry", async () => {
    joinVaultThroughServer.mockRejectedValue("the server holds this enrollment until the vault's anchor is online");
    await chooseServer();
    enter(field("server-connect-code"), CODE);
    await submit();
    expect(onServerActivated).not.toHaveBeenCalled();
    expect(field("server-connect-code").value).toBe(CODE);
    expect(target.querySelector('[role="alert"]')?.textContent).toContain("main device is online");
  });

  it("does not report activation while another copy is running", async () => {
    joinVaultThroughServer.mockResolvedValue({ transferId: null, activated: false, inProgress: true });
    await chooseServer();
    enter(field("server-connect-code"), CODE);
    await submit();
    expect(onServerActivated).not.toHaveBeenCalled();
    expect(target.querySelector('[role="status"]')).not.toBeNull();
  });

  it("stays open and keeps the tabs still while the server connects", async () => {
    let finish: (outcome: VaultBootstrapOutcome) => void = () => undefined;
    joinVaultThroughServer.mockReturnValue(new Promise((resolve) => { finish = resolve; }));
    await chooseServer();
    enter(field("server-connect-code"), CODE);
    submitButton().click();
    await tick();
    flushSync();
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    target.querySelector<HTMLDivElement>('[role="dialog"]')?.parentElement?.click();
    expect(onClose).not.toHaveBeenCalled();
    expect(target.querySelector<HTMLButtonElement>("#connect-tab-computer")?.disabled).toBe(true);
    finish(ACTIVATED);
    await vi.waitFor(() => expect(onServerActivated).toHaveBeenCalledOnce());
  });
});

describe("ConnectDialog adding a device", () => {
  let target: HTMLDivElement;
  let component: ReturnType<typeof mount> | null = null;
  const onClose = vi.fn();

  const invite = createRawSnippet((device: () => "phone" | "computer") => ({
    render: () => `<p data-invite>invite</p>`,
    setup: (element) => {
      $effect(() => element.setAttribute("data-invite", device()));
    },
  }));
  const addServer = { onStarted: vi.fn(), onEnded: vi.fn(() => Promise.resolve()), onAdded: vi.fn() };

  function open(joinable: boolean): void {
    target = document.createElement("div");
    document.body.append(target);
    component = mount(ConnectDialog, {
      target,
      props: {
        sources: ["phone", "computer", "server"],
        invite,
        addServer,
        joinable,
        busy: false,
        enrollmentCode: null,
        error: null,
        onSubmit: vi.fn(),
        onEdit: vi.fn(),
        onClose,
        onServerActivated: vi.fn(),
      },
    });
    flushSync();
  }

  function joinLink(): HTMLButtonElement | null {
    return Array.from(target.querySelectorAll<HTMLButtonElement>("button")).find((button) => button.textContent?.trim().startsWith("Already")) ?? null;
  }

  beforeEach(() => {
    onClose.mockReset();
    addSyncServer.mockReset();
    addServer.onStarted.mockClear();
    addServer.onEnded.mockClear();
    addServer.onAdded.mockClear();
  });

  afterEach(async () => {
    if (component) await unmount(component);
    target.remove();
    component = null;
  });

  /** Opens the server tab and enters `code` in its last step. */
  function enterServerCode(code: string): HTMLInputElement {
    open(false);
    target.querySelector<HTMLButtonElement>("#connect-tab-server")?.click();
    flushSync();
    const input = target.querySelector<HTMLInputElement>("#sync-server-code");
    if (!input) throw new Error("missing server code field");
    input.value = code;
    input.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    return input;
  }

  it("shows the server steps whole at once and adds the entered relay", async () => {
    addSyncServer.mockResolvedValue("proposed");
    enterServerCode("ganbaru-relay:abc");
    expect(stepNumbers()).toEqual(["1", "2", "3", "4", "5", "6", "7", "8", "9", "10"]);
    expect(target.querySelector("[role=checkbox], input[type=checkbox]")).toBeNull();
    buttonNamed(target, "Add server").click();
    await vi.waitFor(() => expect(addServer.onAdded).toHaveBeenCalledOnce());
    expect(addSyncServer).toHaveBeenCalledWith("ganbaru-relay:abc", false);
    expect(addServer.onStarted).toHaveBeenCalledOnce();
    expect(addServer.onEnded).toHaveBeenCalledOnce();
  });

  it("keeps the code in place while the anchor has not confirmed the server", async () => {
    addSyncServer.mockResolvedValue("waitingForAnchor");
    const input = enterServerCode(CODE);
    input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    await vi.waitFor(() => expect(target.querySelector("[role=status]")?.textContent).toContain("same code"));
    flushSync();
    expect(addSyncServer).toHaveBeenCalledWith(CODE, true);
    expect(input.value).toBe(CODE);
    expect(addServer.onAdded).not.toHaveBeenCalled();
    expect(buttonNamed(target, "Add server").disabled).toBe(false);
  });

  it("stays open while a server is added and reports a failure under the code", async () => {
    vi.spyOn(console, "warn").mockImplementation(() => undefined);
    const shown = vi.spyOn(Element.prototype, "scrollIntoView");
    let fail: (cause: Error) => void = () => undefined;
    addSyncServer.mockReturnValue(new Promise((_, reject) => { fail = reject; }));
    enterServerCode(CODE);
    buttonNamed(target, "Add server").click();
    flushSync();
    document.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
    expect(onClose).not.toHaveBeenCalled();
    fail(new Error("offline"));
    await vi.waitFor(() => expect(target.querySelector("#sync-server-outcome")?.textContent).toContain("could not be changed"));
    await vi.waitFor(() => expect(shown.mock.instances.some((element) => (element as unknown as Element).closest("#sync-server-outcome") !== null)).toBe(true));
    expect(addServer.onAdded).not.toHaveBeenCalled();
  });

  it("shows how each kind of device joins this vault, starting with a phone", () => {
    open(false);
    expect(target.querySelector("[data-invite]")?.getAttribute("data-invite")).toBe("phone");
    target.querySelector<HTMLButtonElement>("#connect-tab-computer")?.click();
    flushSync();
    expect(target.querySelector("[data-invite]")?.getAttribute("data-invite")).toBe("computer");
    target.querySelector<HTMLButtonElement>("#connect-tab-server")?.click();
    flushSync();
    expect(target.querySelector("#sync-server-code")).not.toBeNull();
    expect(target.querySelector("#pairing-code")).toBeNull();
    expect(joinLink()).toBeNull();
  });

  it("lets a computer that does not sync yet enter another computer's code instead, and come back", async () => {
    open(true);
    target.querySelector<HTMLButtonElement>("#connect-tab-computer")?.click();
    flushSync();
    expect(target.querySelector("[data-invite]")).not.toBeNull();
    target.querySelector<HTMLButtonElement>("#connect-computer-code-enter")?.click();
    await tick();
    flushSync();
    expect(target.querySelector("#pairing-code")).not.toBeNull();
    await vi.waitFor(() => expect(target.querySelector("[data-invite]")).toBeNull());
    target.querySelector<HTMLButtonElement>("#connect-computer-code-show")?.click();
    flushSync();
    await vi.waitFor(() => expect(target.querySelector("#pairing-code")).toBeNull());
    expect(target.querySelector("[data-invite]")).not.toBeNull();
  });

  it("keeps the title and the buttons outside the part that scrolls on every tab", async () => {
    open(true);
    const body = target.querySelector<HTMLElement>("[data-connect-body]");
    if (!body) throw new Error("missing scrolling part");
    const expectFixedButtons = (...names: string[]): void => {
      for (const name of names) expect(body.contains(buttonNamed(target, name)), name).toBe(false);
    };
    expect(body.contains(target.querySelector("#connect-dialog-title"))).toBe(false);
    expectFixedButtons("Close");
    target.querySelector<HTMLButtonElement>("#connect-tab-server")?.click();
    flushSync();
    expectFixedButtons("Close", "Add server");
    joinLink()?.click();
    flushSync();
    expectFixedButtons("Back", "Connect");
    target.querySelector<HTMLButtonElement>("#connect-tab-computer")?.click();
    flushSync();
    target.querySelector<HTMLButtonElement>("#connect-computer-code-enter")?.click();
    flushSync();
    expectFixedButtons("Close", "Connect");
  });

  it("starts each tab at its first step", async () => {
    open(false);
    const body = target.querySelector<HTMLElement>("[data-connect-body]");
    if (!body) throw new Error("missing scrolling part");
    target.querySelector<HTMLButtonElement>("#connect-tab-server")?.click();
    await tick();
    body.scrollTop = 120;
    target.querySelector<HTMLButtonElement>("#connect-tab-computer")?.click();
    await vi.waitFor(() => expect(body.scrollTop).toBe(0));
  });

  it("offers no other computer's code once this computer syncs", () => {
    open(false);
    target.querySelector<HTMLButtonElement>("#connect-tab-computer")?.click();
    flushSync();
    expect(target.querySelector("[data-invite]")).not.toBeNull();
    expect(target.querySelector("#connect-computer-code-enter")).toBeNull();
  });

  /** Opens the server tab once the dialog has placed its first focus. */
  async function openServerTab(): Promise<HTMLButtonElement> {
    open(false);
    await vi.waitFor(() => expect(target.contains(document.activeElement)).toBe(true));
    const server = target.querySelector<HTMLButtonElement>("#connect-tab-server");
    if (!server) throw new Error("missing server tab");
    server.focus();
    server.click();
    await tick();
    flushSync();
    return server;
  }

  /** The numbers the steps show, in order. */
  function stepNumbers(): string[] {
    return Array.from(target.querySelectorAll("ol > li > span[aria-hidden=true]"), (marker) => marker.textContent?.trim() ?? "");
  }

  /** The radio button in `root` whose label is `name`. */
  function radioNamed(root: ParentNode, name: string): HTMLInputElement {
    const radio = Array.from(root.querySelectorAll<HTMLInputElement>("input[type=radio]"))
      .find((candidate) => candidate.closest("label")?.textContent?.trim() === name);
    if (!radio) throw new Error(`missing radio ${name}`);
    return radio;
  }

  it("shows the install commands for where the server runs and what it runs with, and numbers the steps after them", () => {
    open(false);
    target.querySelector<HTMLButtonElement>("#connect-tab-server")?.click();
    flushSync();
    expect(radioNamed(target, "You").checked).toBe(true);
    expect(radioNamed(target, "Podman").checked).toBe(true);
    expect(target.textContent).toContain("Exec=anchor");
    expect(target.textContent).toContain(SERVER_ADDRESS_COMMANDS.home);
    expect(target.textContent?.match(/On the server,/g)).toHaveLength(1);
    expect(target.querySelector<HTMLInputElement>("#sync-server-code")?.placeholder).toBe("ganbaru-anchor:…");
    radioNamed(target, "A VPS provider").click();
    radioNamed(target, "Docker").click();
    flushSync();
    expect(target.textContent).not.toContain("Exec=");
    expect(target.textContent).not.toContain(SERVER_ADDRESS_COMMANDS.home);
    expect(target.querySelector<HTMLInputElement>("#sync-server-code")?.placeholder).toBe("ganbaru-relay:…");
    expect(target.textContent).toContain("sudo docker run");
    expect(target.textContent).toContain("sudo docker exec ganbaru-server /usr/local/bin/ganbaru-server relay setup --endpoint ");
    expect(stepNumbers()).toEqual(["1", "2", "3", "4", "5", "6", "7"]);
    radioNamed(target, "Binary").click();
    flushSync();
    expect(stepNumbers()).toEqual(["1", "2", "3", "4", "5", "6", "7", "8", "9", "10"]);
  });

  it("asks which VPN to use when the devices sync anywhere, and asks nothing about it for a rented server", () => {
    const question = "Which mesh VPN do you want to use?";
    open(false);
    target.querySelector<HTMLButtonElement>("#connect-tab-server")?.click();
    flushSync();
    expect(target.textContent).not.toContain(question);
    radioNamed(target, "Anywhere").click();
    flushSync();
    expect(target.textContent).toContain(question);
    expect(target.querySelector("[data-app-tooltip^=\"A mesh VPN connects your devices\"]")).not.toBeNull();
    expect(target.textContent).toContain("Install NetBird");
    expect(target.textContent).toContain("turn off Peer Session Expiration");
    expect(target.textContent).toContain(SERVER_ADDRESS_COMMANDS.netbird);
    expect(target.textContent).not.toContain(SERVER_ADDRESS_COMMANDS.home);
    expect(stepNumbers()).toEqual(Array.from({ length: 13 }, (_, index) => String(index + 1)));
    radioNamed(target, "Tailscale").click();
    flushSync();
    expect(target.textContent).toContain("Install Tailscale");
    expect(target.textContent).toContain("turn off key expiry");
    expect(target.textContent).toContain(SERVER_ADDRESS_COMMANDS.tailscale);
    expect(target.textContent).not.toContain(SERVER_ADDRESS_COMMANDS.netbird);
    expect(stepNumbers()).toEqual(Array.from({ length: 13 }, (_, index) => String(index + 1)));
    radioNamed(target, "A VPS provider").click();
    flushSync();
    expect(target.textContent).not.toContain(question);
    expect(target.textContent).not.toContain("Install Tailscale");
    expect(target.textContent).not.toContain("Where do you need your devices to sync?");
  });

  it.each([
    ["Headscale", "connect them to it", "Enter the address it printed", SERVER_ADDRESS_COMMANDS.headscale],
    ["WireGuard", "add each device to the server", "Enter the address you gave the server in WireGuard", null],
    ["Another one", "which has to let them reach each other", "Enter the address the server has in your VPN", null],
  ])("connects the devices with %s, with a command for the address only where one can print it", (vpn, connect, address, command) => {
    open(false);
    target.querySelector<HTMLButtonElement>("#connect-tab-server")?.click();
    flushSync();
    radioNamed(target, "Anywhere").click();
    flushSync();
    radioNamed(target, vpn).click();
    flushSync();
    expect(target.textContent).toContain(connect);
    expect(target.textContent).toContain(address);
    for (const known of new Set(Object.values(SERVER_ADDRESS_COMMANDS))) {
      if (known !== null) expect(target.textContent?.includes(known)).toBe(known === command);
    }
    expect(stepNumbers()).toEqual(Array.from({ length: command ? 12 : 11 }, (_, index) => String(index + 1)));
  });

  it("moves between the binary's architectures with the arrow keys", async () => {
    const server = await openServerTab();
    radioNamed(target, "Binary").click();
    flushSync();
    const [first, second] = target.querySelectorAll<HTMLButtonElement>("ol [role=tab]");
    if (!first || !second) throw new Error("missing architecture tabs");
    expect(first.getAttribute("aria-selected")).toBe("true");
    first.focus();
    first.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true }));
    await vi.waitFor(() => expect(document.activeElement).toBe(second));
    expect(second.getAttribute("aria-selected")).toBe("true");
    expect(server.getAttribute("aria-selected")).toBe("true");
  });

  it("keeps the first steps in view when the server tab opens", async () => {
    const server = await openServerTab();
    expect(document.activeElement).toBe(server);
  });

  it("recommends NetBird where the VPNs are compared", async () => {
    await openServerTab();
    radioNamed(target, "Anywhere").click();
    flushSync();
    expect(comparedOptions(target, "Which mesh VPN do you want to use?"))
      .toEqual(["NetBird (recommended)", "Tailscale", "Headscale", "WireGuard", "Another one"]);
  });

  it("recommends Podman where the ways to install a server are compared, and not in the step", async () => {
    await openServerTab();
    expect(target.textContent).not.toContain("(recommended)");
    expect(comparedOptions(target, "How do you want to install it?"))
      .toEqual(["Podman (recommended)", "Docker", "Binary"]);
  });

  it("explains the places a server can run in and takes the one picked there", async () => {
    open(false);
    target.querySelector<HTMLButtonElement>("#connect-tab-server")?.click();
    flushSync();
    buttonNamed(target, "What's the difference?").click();
    flushSync();
    const rented = Array.from(document.querySelectorAll<HTMLButtonElement>("button[aria-pressed]"))
      .find((button) => button.textContent?.includes("A VPS provider"));
    if (!rented) throw new Error("missing rented server");
    expect(rented.getAttribute("aria-pressed")).toBe("false");
    rented.click();
    await vi.waitFor(() => expect(document.querySelector("button[aria-pressed]")).toBeNull());
    expect(radioNamed(target, "A VPS provider").checked).toBe(true);
    expect(onClose).not.toHaveBeenCalled();
  });

  it("does not add the server when Enter is pressed on a choice or in the address", () => {
    enterServerCode(CODE);
    const address = target.querySelector<HTMLInputElement>("[data-server-address]");
    if (!address) throw new Error("missing address field");
    for (const input of [radioNamed(target, "Docker"), address]) {
      input.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true }));
    }
    expect(addSyncServer).not.toHaveBeenCalled();
  });

  it("closes from its own footer while a device panel shows", () => {
    open(false);
    Array.from(target.querySelectorAll<HTMLButtonElement>("button")).find((button) => button.textContent?.trim() === "Close")?.click();
    expect(onClose).toHaveBeenCalledOnce();
  });
});
