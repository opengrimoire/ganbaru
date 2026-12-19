// @vitest-environment jsdom

import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import MobilePairingScanner from "./MobilePairingScanner.svelte";

const camera = vi.hoisted(() => ({
  allowed: vi.fn<() => Promise<boolean>>(),
  start: vi.fn<() => Promise<void>>(),
  scanFrame: vi.fn<() => Promise<string>>(),
}));

vi.mock("$lib/vault/pairing-camera", () => ({
  cameraAllowedWithoutAsking: () => camera.allowed(),
  PairingCameraScanner: class {
    start(): Promise<void> {
      return camera.start();
    }

    scanFrame(): Promise<string> {
      return camera.scanFrame();
    }

    stop(): void {}
  },
}));

describe("MobilePairingScanner", () => {
  let target: HTMLDivElement;
  let component: ReturnType<typeof mount> | null = null;

  beforeEach(() => {
    vi.useFakeTimers();
    camera.allowed.mockReset();
    camera.allowed.mockResolvedValue(false);
    camera.start.mockReset();
    camera.start.mockResolvedValue(undefined);
    camera.scanFrame.mockReset();
    camera.scanFrame.mockRejectedValue(new Error("no code in frame"));
    target = document.createElement("div");
    document.body.append(target);
  });

  afterEach(async () => {
    if (component) await unmount(component);
    component = null;
    target.remove();
    vi.useRealTimers();
  });

  it("waits for a tap in the preview before asking for the camera", async () => {
    camera.allowed.mockResolvedValue(false);
    component = mount(MobilePairingScanner, { target, props: { startOnRequest: true, onInvitation: vi.fn(), onError: vi.fn() } });
    flushSync();
    await vi.advanceTimersByTimeAsync(0);
    expect(camera.start).not.toHaveBeenCalled();

    target.querySelector("button")?.click();
    flushSync();
    await vi.advanceTimersByTimeAsync(0);
    flushSync();
    expect(camera.start).toHaveBeenCalledTimes(1);
    expect(target.querySelector("button")).toBeNull();
  });

  it("starts at once when the camera needs no asking", async () => {
    camera.allowed.mockResolvedValue(true);
    component = mount(MobilePairingScanner, { target, props: { startOnRequest: true, onInvitation: vi.fn(), onError: vi.fn() } });
    flushSync();
    await vi.advanceTimersByTimeAsync(0);
    flushSync();
    expect(camera.start).toHaveBeenCalledTimes(1);
    expect(target.querySelector("button")).toBeNull();
  });

  it("offers the button again when the camera is refused", async () => {
    camera.allowed.mockResolvedValue(false);
    camera.start.mockRejectedValue(new Error("permission denied"));
    const onError = vi.fn();
    component = mount(MobilePairingScanner, { target, props: { startOnRequest: true, onInvitation: vi.fn(), onError } });
    flushSync();
    target.querySelector("button")?.click();
    flushSync();
    await vi.advanceTimersByTimeAsync(0);
    flushSync();
    expect(onError).toHaveBeenCalledTimes(1);
    expect(target.querySelector("button")).not.toBeNull();
  });


  it("resumes scanning once a pause for a running connection ends", async () => {
    const props = $state({ disabled: false });
    const onInvitation = vi.fn();
    component = mount(MobilePairingScanner, {
      target,
      props: {
        get disabled() {
          return props.disabled;
        },
        onInvitation,
        onError: () => undefined,
      },
    });
    flushSync();
    await vi.advanceTimersByTimeAsync(200);
    expect(camera.scanFrame).toHaveBeenCalledTimes(1);

    props.disabled = true;
    flushSync();
    await vi.advanceTimersByTimeAsync(1_000);
    const scansWhileDisabled = camera.scanFrame.mock.calls.length;
    await vi.advanceTimersByTimeAsync(1_000);
    expect(camera.scanFrame).toHaveBeenCalledTimes(scansWhileDisabled);

    camera.scanFrame.mockResolvedValue("ganbaru-anchor:code");
    props.disabled = false;
    flushSync();
    await vi.advanceTimersByTimeAsync(200);
    expect(onInvitation).toHaveBeenCalledWith("ganbaru-anchor:code");
  });
});
