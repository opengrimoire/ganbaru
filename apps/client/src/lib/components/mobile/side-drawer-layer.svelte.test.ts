// @vitest-environment jsdom

/**
 * A side drawer shows its layer and mounts its lazy content only while it is on screen, answers Android Back while open,
 * and closes when it can no longer show. The back stack is imported by path because desktop test builds alias it to the
 * no-op variant.
 */
import { flushSync, mount, unmount } from "svelte";
import { afterEach, describe, expect, it } from "vitest";
import { getMobileBackStack } from "../../stores/mobile-back-stack.svelte";
import SideDrawerHarness from "./SideDrawerHarness.test.svelte";

function layerOf(): HTMLElement {
  const layer = document.querySelector<HTMLElement>('[data-mobile-side-drawer="end"]');
  if (!layer) throw new Error("The drawer layer is not on the page");
  return layer;
}

/** Reads the harness state through a closure, as the drawer does. */
function harnessOpen(read: () => boolean): boolean {
  return read();
}

afterEach(() => {
  document.body.replaceChildren();
});

describe("MobileSideDrawer", () => {
  it("keeps a closed drawer hidden and its lazy content unmounted", () => {
    const target = document.body.appendChild(document.createElement("div"));
    const harness = mount(SideDrawerHarness, {
      target,
      props: { open: () => false, enabled: () => true, onOpen: () => undefined, onClose: () => undefined },
    });
    flushSync();
    expect(layerOf().inert).toBe(true);
    expect(layerOf().classList.contains("active")).toBe(false);
    expect(document.querySelector("[data-drawer-content]")).toBeNull();
    void unmount(harness);
  });

  it("shows an open drawer with its content and closes it on Back", () => {
    let open = $state(false);
    const target = document.body.appendChild(document.createElement("div"));
    const harness = mount(SideDrawerHarness, {
      target,
      props: { open: () => open, enabled: () => true, onOpen: () => { open = true; }, onClose: () => { open = false; } },
    });
    flushSync();
    open = true;
    flushSync();
    expect(layerOf().inert).toBe(false);
    expect(layerOf().classList.contains("active")).toBe(true);
    expect(document.querySelector("[data-drawer-content]")).not.toBeNull();

    expect(getMobileBackStack(() => true).consume()).toBe(true);
    flushSync();
    expect(harnessOpen(() => open)).toBe(false);
    void unmount(harness);
  });

  it("closes an open drawer once it can no longer show", () => {
    let open = $state(true);
    let enabled = $state(true);
    const target = document.body.appendChild(document.createElement("div"));
    const harness = mount(SideDrawerHarness, {
      target,
      props: { open: () => open, enabled: () => enabled, onOpen: () => { open = true; }, onClose: () => { open = false; } },
    });
    flushSync();
    expect(layerOf().inert).toBe(false);
    enabled = false;
    flushSync();
    expect(harnessOpen(() => open)).toBe(false);
    expect(layerOf().inert).toBe(true);
    expect(document.querySelector("[data-drawer-content]")).toBeNull();
    void unmount(harness);
  });
});
