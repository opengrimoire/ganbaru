// @vitest-environment jsdom

/**
 * A sheet left open in a bottom bar place the shell keeps hidden stays out of Android Back, so Back on the shown place
 * never closes something off screen, and it answers Back again once its place shows.
 * The store is imported by path because desktop test builds alias it to the no-op variant.
 */
import { flushSync, mount, unmount } from "svelte";
import { describe, expect, it } from "vitest";
import { getMobileBackStack } from "../../stores/mobile-back-stack.svelte";
import KeptPlaceBackHarness from "./KeptPlaceBackHarness.test.svelte";

describe("Android Back in kept places", () => {
  it("skips a hidden place's layer and consumes it after the place shows again", () => {
    let hidden = $state(false);
    const handled: string[] = [];
    const target = document.body.appendChild(document.createElement("div"));
    const harness = mount(KeptPlaceBackHarness, {
      target,
      props: { hidden: () => hidden, onBack: () => handled.push("task detail") },
    });
    flushSync();
    const shell = getMobileBackStack(() => true);
    expect(shell.hasActiveLayer).toBe(true);

    hidden = true;
    flushSync();
    expect(shell.hasActiveLayer).toBe(false);
    expect(shell.consume()).toBe(false);
    expect(handled).toEqual([]);

    hidden = false;
    flushSync();
    expect(shell.hasActiveLayer).toBe(true);
    expect(shell.consume()).toBe(true);
    expect(handled).toEqual(["task detail"]);

    unmount(harness);
    target.remove();
    expect(shell.hasActiveLayer).toBe(false);
  });
});
