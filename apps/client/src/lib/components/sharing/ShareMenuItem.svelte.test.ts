// @vitest-environment jsdom
import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ScopeAccess } from "$lib/api/collaboration";

const loadScopeAccess = vi.fn<(scope: unknown) => Promise<ScopeAccess>>();

vi.mock("$lib/api/collaboration", () => ({
  loadScopeAccess: (scope: unknown) => loadScopeAccess(scope),
  normalizeCollaborationError: () => ({ code: "failed" }),
}));

import ShareMenuItem from "./ShareMenuItem.svelte";

const ACCESS: ScopeAccess = {
  sharing: "private",
  ownCapabilities: [],
  isOwner: true,
  members: [],
  invitations: [],
  restricted: false,
  anchoredHere: true,
  childSpacesOpen: false,
  invitationsReady: true,
  isChild: false,
  shareBlock: null,
  privateBlock: null,
  channelPrivacy: null,
  earlierShares: [],
  channelFrozen: false,
};

let component: ReturnType<typeof mount> | undefined;

beforeEach(() => {
  loadScopeAccess.mockReset();
});

afterEach(async () => {
  if (component) await unmount(component);
  component = undefined;
  document.body.replaceChildren();
});

async function settle(): Promise<void> {
  for (let round = 0; round < 4; round += 1) {
    await Promise.resolve();
    await tick();
  }
  flushSync();
}

describe("Share menu item", () => {
  it("reads the access once per mount and shows the item where this device can share", async () => {
    loadScopeAccess.mockResolvedValue(ACCESS);
    const onShare = vi.fn();
    component = mount(ShareMenuItem, { target: document.body, props: { scope: { kind: "notes_page", rootKey: "page" }, onShare } });
    await settle();
    expect(loadScopeAccess).toHaveBeenCalledOnce();
    const item = document.querySelector<HTMLButtonElement>("[data-share-menu-item]");
    expect(item).not.toBeNull();
    item?.click();
    expect(onShare).toHaveBeenCalledOnce();
  });

  it("hides the item where something blocks sharing", async () => {
    loadScopeAccess.mockResolvedValue({ ...ACCESS, isOwner: false, shareBlock: "not_shareable" });
    component = mount(ShareMenuItem, { target: document.body, props: { scope: { kind: "notes_folder", rootKey: "folder" }, onShare: vi.fn() } });
    await settle();
    expect(loadScopeAccess).toHaveBeenCalledOnce();
    expect(document.querySelector("[data-share-menu-item]")).toBeNull();
  });

  it("shows a failed read with a retry in place of the item", async () => {
    loadScopeAccess.mockRejectedValueOnce(new Error("offline")).mockResolvedValue(ACCESS);
    component = mount(ShareMenuItem, { target: document.body, props: { scope: { kind: "notes_page", rootKey: "page" }, onShare: vi.fn() } });
    await settle();
    expect(loadScopeAccess).toHaveBeenCalledOnce();
    expect(document.querySelector("[data-share-menu-item]")).toBeNull();
    const retry = document.querySelector<HTMLButtonElement>("[data-notice-retry]");
    expect(retry).not.toBeNull();
    retry?.click();
    await settle();
    expect(loadScopeAccess).toHaveBeenCalledTimes(2);
    expect(document.querySelector("[data-share-menu-item]")).not.toBeNull();
  });
});
