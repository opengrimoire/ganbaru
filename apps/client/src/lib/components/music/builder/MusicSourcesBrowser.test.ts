// @vitest-environment jsdom

import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import type { MusicSourceRefreshStatus } from "$lib/music/sources/refresh";
import MusicSourcesBrowser from "./MusicSourcesBrowser.svelte";

let component: ReturnType<typeof mount> | undefined;

afterEach(async () => {
  if (component) await unmount(component);
  component = undefined;
  document.body.replaceChildren();
});

/** Show the sources with the last refresh of one Spotify playlist. */
function show(refresh: Partial<MusicSourceRefreshStatus>, refreshing: boolean) {
  const onCancelRefresh = vi.fn();
  const onRetryRefresh = vi.fn();
  component = mount(MusicSourcesBrowser, {
    target: document.body,
    props: {
      nodes: [], selectedNode: null, selectedPath: [], bindings: [], refreshing, onCancelRefresh, onRetryRefresh,
      playlistRefreshes: [{
        collectionId: "mix", kind: "spotify-playlist", name: "Mix", state: "running", progress: null, tabProgress: null, error: null, ...refresh,
      }],
      onChooseFolder: vi.fn(), onAddFolder: vi.fn(), onRemoveSource: vi.fn(), onRepairSource: vi.fn(), onSelect: vi.fn(),
      onRefresh: vi.fn(), onTogglePlayback: vi.fn(), onShowLocation: vi.fn(), onSnooze: vi.fn(), onRemoveSnooze: vi.fn(), onSkipParts: vi.fn(),
    },
  });
  flushSync();
  return { onCancelRefresh, onRetryRefresh };
}

it("follows a playlist that is read again and stops it on request", () => {
  const { onCancelRefresh } = show({ tabProgress: { phase: "reading", read: 30, total: 47, hidden: false } }, true);
  expect(document.body.textContent).toContain("30 of 47 songs read");
  [...document.querySelectorAll("button")].find((button) => button.textContent === "Cancel")?.click();
  expect(onCancelRefresh).toHaveBeenCalledWith("mix");
});

it("says why a playlist was read only in part and offers to read it again", () => {
  const { onRetryRefresh } = show({ state: "partial", error: "Only 25 of 47 songs were read." }, false);
  expect(document.body.textContent).toContain("Only 25 of 47 songs were read.");
  document.querySelector<HTMLButtonElement>("[data-notice-retry]")?.click();
  expect(onRetryRefresh).toHaveBeenCalledWith("mix");
});

it("shows nothing for a playlist that was read in full", () => {
  show({ state: "completed" }, false);
  expect(document.body.textContent).not.toContain("Mix");
});
