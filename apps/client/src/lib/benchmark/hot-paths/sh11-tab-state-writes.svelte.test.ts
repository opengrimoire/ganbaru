// @vitest-environment jsdom
/**
 * SH11 (`interaction.md`): the workspace tab store writes its whole state to `localStorage` on every state change.
 *
 * Connects the real workspace tab store the way the shell does (no tab windows, so the storage key is the vault's)
 * and replays the store calls of two drag gestures:
 *
 * - A strip drag: `TitleBarTabs.svelte` calls `move` once each time the held tab crosses a neighbor, here 5 times
 *   for a tab dragged from the start of 6 tabs to the end.
 * - A split divider drag: `App.svelte` calls `resizeSplit` on every pointer move of the divider, here 30 moves.
 *
 * Counted unit: calls of `Storage.prototype.setItem`, each a full `serializeWorkspaceTabsState` of every tab. Every
 * `move` and `resizeSplit` goes through `setState`, which ends in `persist`, so at the pin the strip drag writes 5
 * times and the divider drag 30 times, one write per store call. "Done when" (one write per gesture) expects both
 * to fall to 1 once the writes are coalesced until the gesture settles.
 */
import { flushSync } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { medianTime, reportCount, reportTiming } from "$lib/benchmark/bench-kit/timer";
import { availableAppViews } from "$lib/navigation";
import type { WorkspaceLocationAdapter, WorkspaceTabs } from "$lib/stores/workspace-tabs.svelte";
import { kindLocation } from "$lib/workspace-tabs/model";

const STRIP_TABS = 6;
const DIVIDER_MOVES = 30;

const adapter: WorkspaceLocationAdapter = {
  read: () => null,
  itemTitle: () => null,
  viewTitle: () => null,
  projectName: () => null,
  paneView: (location) => location.kind,
  apply: async () => undefined,
};

let vaultCount = 0;
let cleanups: (() => void)[] = [];

async function connectTabs(): Promise<WorkspaceTabs> {
  vaultCount += 1;
  const { setActiveVaultIdentity } = await import("$lib/vault/active-vault");
  setActiveVaultIdentity(`sh11-vault-${vaultCount}`);
  const { getWorkspaceTabs } = await import("$lib/stores/workspace-tabs.svelte");
  const tabs = getWorkspaceTabs();
  cleanups.push($effect.root(() => {
    tabs.connect({ adapter, requestWindowClose: () => undefined, flushPendingEdits: async () => undefined });
  }));
  flushSync();
  return tabs;
}

/** Open tabs until the strip holds `count`, cycling through the app views. */
function openTabs(tabs: WorkspaceTabs, count: number): void {
  const kinds = availableAppViews();
  for (let index = tabs.tabs.length; index < count; index += 1) {
    tabs.openLocation(kindLocation(kinds[index % kinds.length]));
    flushSync();
  }
  if (tabs.tabs.length !== count) throw new Error(`expected ${count} tabs, found ${tabs.tabs.length}`);
}

/** Drag the first tab past every other tab, one `place` per crossing, as `slideAlongStrip` does. */
function stripDrag(tabs: WorkspaceTabs): void {
  const ids = tabs.tabs.map((tab) => tab.id);
  const [dragged, ...others] = ids;
  for (const target of others) tabs.place([dragged], { anchorIds: [target], placement: "after", pinned: false, groupId: null });
  flushSync();
}

/** Move the split divider `DIVIDER_MOVES` times, one `resizeSplit` per pointer move. */
function dividerDrag(tabs: WorkspaceTabs, run: number): void {
  for (let step = 1; step <= DIVIDER_MOVES; step += 1) {
    const offset = (step / (DIVIDER_MOVES + 1)) * 0.4;
    tabs.resizeSplit(tabs.activeTabId, run % 2 === 0 ? 0.3 + offset : 0.7 - offset);
  }
  flushSync();
}

describe("SH11 workspace tab state writes per gesture", () => {
  beforeEach(() => {
    localStorage.clear();
  });

  afterEach(() => {
    for (const cleanup of cleanups) cleanup();
    cleanups = [];
    vi.restoreAllMocks();
  });

  it("writes the whole tab state once per strip crossing", async () => {
    const tabs = await connectTabs();
    openTabs(tabs, STRIP_TABS);
    const setItem = vi.spyOn(Storage.prototype, "setItem");

    stripDrag(tabs);
    const writes = setItem.mock.calls.length;
    const bytes = setItem.mock.calls.reduce((total, [, value]) => total + value.length, 0);
    reportCount("SH11 strip drag", { crossings: STRIP_TABS - 1, writes, bytes });

    expect(writes).toBe(STRIP_TABS - 1);

    const timing = await medianTime("SH11 strip drag", () => stripDrag(tabs));
    reportTiming(timing, { writes });
  });

  it("writes the whole tab state once per divider move", async () => {
    const tabs = await connectTabs();
    openTabs(tabs, 2);
    const partner = tabs.tabs.find((tab) => tab.id !== tabs.activeTabId);
    if (!partner) throw new Error("expected a second tab");
    tabs.openInSplit(partner.id);
    flushSync();
    if (!tabs.split) throw new Error("expected a split");
    const setItem = vi.spyOn(Storage.prototype, "setItem");

    dividerDrag(tabs, 0);
    const writes = setItem.mock.calls.length;
    const bytes = setItem.mock.calls.reduce((total, [, value]) => total + value.length, 0);
    reportCount("SH11 divider drag", { moves: DIVIDER_MOVES, writes, bytes });

    expect(writes).toBe(DIVIDER_MOVES);

    const timing = await medianTime("SH11 divider drag", (run) => dividerDrag(tabs, run));
    reportTiming(timing, { writes });
  });
});
