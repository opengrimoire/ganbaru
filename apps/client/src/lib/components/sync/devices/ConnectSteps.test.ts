// @vitest-environment jsdom

import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { recoverVaultThroughServer } from "$lib/api/sync-devices";
import ConnectAndroidHarness from "./ConnectAndroidHarness.test.svelte";
import ConnectInlineHarness from "./ConnectInlineHarness.test.svelte";

vi.mock("$lib/api/sync-devices", () => ({
  joinVaultThroughServer: vi.fn(),
  recoverVaultThroughServer: vi.fn(),
  releaseStarterVault: vi.fn(),
  decodePairingQr: vi.fn(),
  decodeServerSetupQr: vi.fn(),
}));

/** jsdom has no Web Animations API, so transitions get an animation that finishes on the next microtask. */
function finishedAnimation(): Animation {
  const animation = { onfinish: null, cancel: () => undefined, currentTime: 0, playState: "finished", effect: null } as unknown as Animation;
  queueMicrotask(() => animation.onfinish?.(new Event("finish") as AnimationPlaybackEvent));
  return animation;
}

beforeAll(() => {
  Element.prototype.animate = finishedAnimation;
});

describe("ConnectSteps inline with ConnectSourceTabs", () => {
  let target: HTMLDivElement;
  let component: ReturnType<typeof mount> | null = null;
  const onSubmit = vi.fn();

  beforeEach(() => {
    onSubmit.mockReset();
    target = document.createElement("div");
    document.body.append(target);
    component = mount(ConnectInlineHarness, { target, props: { onSubmit } });
    flushSync();
  });

  afterEach(async () => {
    if (component) await unmount(component);
    target.remove();
    component = null;
  });

  function tab(id: string): HTMLButtonElement {
    const button = target.querySelector<HTMLButtonElement>(`#tab-${id}`);
    if (!button) throw new Error(`missing tab ${id}`);
    return button;
  }

  function press(element: HTMLElement, key: string): void {
    element.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true }));
    flushSync();
  }

  it("writes the sources into the title as a localized list and starts on the caller's panel", () => {
    expect(target.querySelector("h1")?.textContent?.replace(/\s+/g, " ").trim())
      .toBe("Connect to your phone, another computer, or a server");
    expect(target.querySelector("[data-phone-panel]")).not.toBeNull();
    expect(target.querySelector("[data-connect-submit]")).toBeNull();
    expect(target.querySelector('[role="tabpanel"]')?.getAttribute("aria-labelledby")).toBe("tab-phone");
  });

  it("switches to the computer steps from the keyboard without a modal and keeps focus on the tabs", async () => {
    tab("phone").focus();
    press(tab("phone"), "ArrowRight");
    await vi.waitFor(() => expect(document.activeElement).toBe(tab("computer")));
    expect(tab("computer").getAttribute("aria-selected")).toBe("true");
    expect(target.querySelector("#pairing-code")).not.toBeNull();
    await vi.waitFor(() => expect(target.querySelector("[data-phone-panel]")).toBeNull());
    press(tab("computer"), "End");
    await vi.waitFor(() => expect(document.activeElement).toBe(tab("server")));
    press(tab("server"), "Home");
    await vi.waitFor(() => expect(document.activeElement).toBe(tab("phone")));
  });

  it("submits a pairing code with Enter in its field", () => {
    tab("computer").click();
    flushSync();
    const input = target.querySelector<HTMLInputElement>("#pairing-code");
    if (!input) throw new Error("missing pairing field");
    input.value = " pairing-code ";
    input.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
    press(input, "Enter");
    expect(onSubmit).toHaveBeenCalledWith("pairing-code");
  });

  it("keeps one Connect button in place while switching between the computer and server steps", async () => {
    tab("computer").click();
    flushSync();
    const button = target.querySelector("[data-connect-submit]");
    expect(button?.textContent?.trim()).toBe("Connect");
    tab("server").click();
    flushSync();
    await vi.waitFor(() => expect(target.querySelector("#pairing-code")).toBeNull());
    expect(target.querySelectorAll("[data-connect-submit]")).toHaveLength(1);
    expect(target.querySelector("[data-connect-submit]")).toBe(button);
  });

  it("shows how to install a server on a first launch, where an empty one can take this computer's vault", () => {
    tab("server").click();
    flushSync();
    expect(target.textContent).toContain("What should the server run with?");
    expect(target.textContent).toContain("Exec=anchor");
    expect(target.querySelectorAll("ol > li")).toHaveLength(9);
    expect(document.activeElement).not.toBe(target.querySelector("#server-connect-code"));
  });

  it("removes the steps and their submit button when the caller's panel returns", async () => {
    tab("server").click();
    flushSync();
    expect(target.querySelector("#server-connect-code")).not.toBeNull();
    tab("phone").click();
    flushSync();
    await vi.waitFor(() => expect(target.querySelector("[data-connect-submit]")).toBeNull());
    expect(target.querySelector("#server-connect-code")).toBeNull();
    expect(target.querySelector("[data-phone-panel]")).not.toBeNull();
  });
});

describe("ConnectSteps on Android", () => {
  let target: HTMLDivElement;
  let component: ReturnType<typeof mount> | null = null;
  const onSubmit = vi.fn();

  function render(autoScan: boolean): void {
    component = mount(ConnectAndroidHarness, { target, props: { source: "computer", autoScan, onSubmit } });
    flushSync();
  }

  function modeTab(mode: "scan" | "paste"): HTMLButtonElement {
    const button = target.querySelector<HTMLButtonElement>(`#computer-code-mode-${mode}`);
    if (!button) throw new Error(`missing ${mode} tab`);
    return button;
  }

  beforeEach(() => {
    onSubmit.mockReset();
    vi.mocked(recoverVaultThroughServer).mockReset();
    target = document.createElement("div");
    document.body.append(target);
  });

  afterEach(async () => {
    if (component) await unmount(component);
    target.remove();
    component = null;
  });

  it("names scanning and pasting as tabs in the last step and starts on paste when it does not scan first", () => {
    render(false);
    expect(target.querySelector("ol > li:last-child p")?.textContent?.replace(/\s+/g, " ").trim()).toBe("Scan or paste the code");
    expect(modeTab("paste").getAttribute("aria-selected")).toBe("true");
    expect(target.querySelector("#computer-code-input")?.getAttribute("aria-labelledby")).toBe("computer-code-mode-paste");
    expect(target.querySelector("#pairing-code")).not.toBeNull();
    expect(target.querySelector("[data-connect-submit]")).not.toBeNull();
  });

  it("waits for the camera button and returns to the code field with a notice when the camera cannot start", async () => {
    render(false);
    modeTab("scan").click();
    flushSync();
    const allow = await vi.waitFor(() => {
      const button = [...target.querySelectorAll("button")].find((candidate) => candidate.textContent?.trim() === "Use camera");
      if (!button) throw new Error("missing camera button");
      return button;
    });
    allow.click();
    await vi.waitFor(() => expect(target.textContent).toContain("The camera could not start."));
    expect(target.querySelector("#pairing-code")).not.toBeNull();
    expect(modeTab("paste").getAttribute("aria-selected")).toBe("true");
  });

  function type(selector: string, value: string): void {
    const input = document.querySelector<HTMLInputElement>(selector);
    if (!input) throw new Error(`missing ${selector}`);
    input.value = value;
    input.dispatchEvent(new Event("input", { bubbles: true }));
    flushSync();
  }

  function openKitDialog(): void {
    const prompt = [...target.querySelectorAll("button")].find((button) => button.textContent?.trim() === "Use the recovery kit instead");
    if (!prompt) throw new Error("missing recovery kit prompt");
    prompt.click();
    flushSync();
  }

  it("takes the recovery kit in a modal and connects with it once the server code is in", async () => {
    vi.mocked(recoverVaultThroughServer).mockResolvedValue({ transferId: null, inProgress: false, activated: true });
    component = mount(ConnectAndroidHarness, { target, props: { source: "server", autoScan: false, onSubmit } });
    flushSync();
    type("#server-connect-code", "ganbaru-anchor:server");
    openKitDialog();
    expect(target.querySelector("#server-connect-kit")).toBeNull();
    const confirm = document.querySelector<HTMLButtonElement>("[data-kit-confirm]");
    expect(confirm?.textContent?.trim()).toBe("Connect");
    expect(confirm?.disabled).toBe(true);
    type("#recovery-kit-code", "kit-code");
    confirm?.click();
    flushSync();
    expect(document.querySelector('[role="dialog"]')).toBeNull();
    await vi.waitFor(() => expect(recoverVaultThroughServer).toHaveBeenCalledWith("ganbaru-anchor:server", "kit-code"));
  });

  it("keeps a phone's kit until the server code arrives and lets it be removed", () => {
    component = mount(ConnectAndroidHarness, { target, props: { source: "server", autoScan: false, onSubmit } });
    flushSync();
    openKitDialog();
    expect(document.querySelector("[data-kit-confirm]")?.textContent?.trim()).toBe("Done");
    type("#recovery-kit-code", "kit-code");
    document.querySelector<HTMLButtonElement>("[data-kit-confirm]")?.click();
    flushSync();
    expect(recoverVaultThroughServer).not.toHaveBeenCalled();
    expect(target.textContent).toContain("Recovery kit added.");
    [...target.querySelectorAll("button")].find((button) => button.textContent?.trim() === "Remove")?.click();
    flushSync();
    expect(target.textContent).toContain("Refused by the server?");
  });
});
