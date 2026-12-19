// @vitest-environment jsdom

import { createRawSnippet, flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import type { VaultBootstrapOutcome } from "$lib/api/sync-devices";
import ConnectDialog from "./ConnectDialog.svelte";

const joinVaultThroughServer = vi.hoisted(() => vi.fn<(code: string) => Promise<VaultBootstrapOutcome>>());
const recoverVaultThroughServer = vi.hoisted(() => vi.fn<(code: string, kit: string) => Promise<VaultBootstrapOutcome>>());
vi.mock("$lib/api/sync-devices", () => ({ joinVaultThroughServer, recoverVaultThroughServer }));
const writeTextToClipboard = vi.hoisted(() => vi.fn<(text: string) => Promise<void>>());
vi.mock("$lib/utils/clipboard", () => ({ writeTextToClipboard }));

const CODE = "ganbaru-anchor:abc";
const KIT = "AAAA-BBBB-CCCC";
const ACTIVATED: VaultBootstrapOutcome = { transferId: "t", activated: true, inProgress: false };

/** jsdom has no Web Animations API, so transitions get an animation that finishes on the next microtask. */
function finishedAnimation(): Animation {
  const animation = { onfinish: null, cancel: () => undefined, currentTime: 0, playState: "finished", effect: null } as unknown as Animation;
  queueMicrotask(() => animation.onfinish?.(new Event("finish") as AnimationPlaybackEvent));
  return animation;
}

beforeAll(() => {
  Element.prototype.animate = finishedAnimation;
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

  it("copies the server setup command and confirms it on the button", async () => {
    writeTextToClipboard.mockResolvedValue(undefined);
    await chooseServer();
    const copy = target.querySelector<HTMLButtonElement>("[data-copy-command]");
    if (!copy) throw new Error("missing copy button");
    const idleLabel = copy.getAttribute("aria-label");
    copy.click();
    await vi.waitFor(() => expect(copy.getAttribute("aria-label")).not.toBe(idleLabel));
    expect(writeTextToClipboard).toHaveBeenCalledWith("ganbaru-server anchor setup");
  });

  it("keeps the copy label when the clipboard refuses", async () => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => undefined);
    writeTextToClipboard.mockRejectedValue(new Error("denied"));
    await chooseServer();
    const copy = target.querySelector<HTMLButtonElement>("[data-copy-command]");
    if (!copy) throw new Error("missing copy button");
    const idleLabel = copy.getAttribute("aria-label");
    copy.click();
    await vi.waitFor(() => expect(warn).toHaveBeenCalledOnce());
    flushSync();
    expect(copy.getAttribute("aria-label")).toBe(idleLabel);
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
    expect(target.querySelector('[role="alert"]')?.textContent).toContain("anchor is online");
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
  const serverPanel = createRawSnippet(() => ({ render: () => `<p data-server-panel>server</p>` }));

  function open(joinable: boolean): void {
    target = document.createElement("div");
    document.body.append(target);
    component = mount(ConnectDialog, {
      target,
      props: {
        sources: ["phone", "computer", "server"],
        invite,
        serverPanel,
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
    return Array.from(target.querySelectorAll<HTMLButtonElement>("button")).find((button) => button.textContent?.includes("?")) ?? null;
  }

  beforeEach(() => {
    onClose.mockReset();
  });

  afterEach(async () => {
    if (component) await unmount(component);
    target.remove();
    component = null;
  });

  it("shows how each kind of device joins this vault, starting with a phone", () => {
    open(false);
    expect(target.querySelector("[data-invite]")?.getAttribute("data-invite")).toBe("phone");
    target.querySelector<HTMLButtonElement>("#connect-tab-computer")?.click();
    flushSync();
    expect(target.querySelector("[data-invite]")?.getAttribute("data-invite")).toBe("computer");
    target.querySelector<HTMLButtonElement>("#connect-tab-server")?.click();
    flushSync();
    expect(target.querySelector("[data-server-panel]")).not.toBeNull();
    expect(target.querySelector("#pairing-code")).toBeNull();
    expect(joinLink()).toBeNull();
  });

  it("lets a computer that does not sync yet enter another computer's code instead, and come back", async () => {
    open(true);
    target.querySelector<HTMLButtonElement>("#connect-tab-computer")?.click();
    flushSync();
    joinLink()?.click();
    await tick();
    flushSync();
    expect(target.querySelector("#pairing-code")).not.toBeNull();
    await vi.waitFor(() => expect(target.querySelector("[data-invite]")).toBeNull());
    Array.from(target.querySelectorAll<HTMLButtonElement>("button")).find((button) => button.textContent?.trim() === "Back")?.click();
    flushSync();
    await vi.waitFor(() => expect(target.querySelector("#pairing-code")).toBeNull());
    expect(target.querySelector("[data-invite]")).not.toBeNull();
    expect(joinLink()).not.toBeNull();
  });

  it("closes from its own footer while a device panel shows", () => {
    open(false);
    Array.from(target.querySelectorAll<HTMLButtonElement>("button")).find((button) => button.textContent?.trim() === "Close")?.click();
    expect(onClose).toHaveBeenCalledOnce();
  });
});
