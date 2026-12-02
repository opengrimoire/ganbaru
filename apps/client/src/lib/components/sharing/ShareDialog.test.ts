// @vitest-environment jsdom

import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ScopeAccess } from "$lib/api/collaboration";
import type { ShareRequest } from "./sharing-flow";
import ShareDialog from "./ShareDialog.svelte";

const stores = vi.hoisted(() => ({
  openSettings: vi.fn<(section: string, options?: Record<string, unknown>) => void>(),
  sharing: { failure: null as { request: ShareRequest; error: { code: string } } | null },
}));

const PRIVATE_ACCESS: ScopeAccess = {
  sharing: "private",
  ownCapabilities: [],
  isOwner: true,
  members: [],
  invitations: [],
  restricted: false,
  anchoredHere: true,
  isChild: false,
  childSpacesOpen: true,
  shareBlock: null,
  earlierShares: [],
  channelFrozen: false,
};

vi.mock("$lib/stores/sharing.svelte", () => ({
  getSharing: () => ({
    get state() {
      return { phase: "ready", target: { scope: { kind: "notes_page", rootKey: "page:a" }, title: "Garden" }, summary: null, result: { kind: "none" } };
    },
    access: PRIVATE_ACCESS,
    choice: null,
    pending: null,
    get failure() {
      return stores.sharing.failure;
    },
    canRetry: false,
    busy: false,
    membership: "inherit",
    keepSeparate: [],
    earlierShares: [],
    earlierStillOut: [],
    open: () => undefined,
    close: () => undefined,
    refresh: () => Promise.resolve(),
    retry: () => undefined,
    dismissResult: () => undefined,
  }),
}));
vi.mock("$lib/stores/invitations.svelte", () => ({
  getInvitations: () => ({ data: null, start: () => undefined, showDirection: () => undefined }),
}));
vi.mock("$lib/stores/scope-codes.svelte", () => ({
  getScopeCodes: () => ({ state: { phase: "closed" }, codes: [], open: () => undefined, close: () => undefined, refresh: () => undefined }),
}));
vi.mock("$lib/stores/preferences.svelte", () => ({ getPreferences: () => ({ profileDisplayName: "Ana" }) }));
vi.mock("$lib/stores/settings-launcher.svelte", () => ({ getSettingsLauncher: () => ({ open: stores.openSettings }) }));

describe("ShareDialog", () => {
  let anchor: HTMLButtonElement;
  let component: ReturnType<typeof mount> | undefined;
  const onClose = vi.fn<() => void>();

  beforeEach(() => {
    vi.stubGlobal("__GANBARU_BUILD_PLATFORM__", "linux");
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    stores.openSettings.mockReset();
    onClose.mockReset();
    stores.sharing.failure = {
      request: { kind: "invite", personKey: "person", level: "can_edit", accessEndsAt: null, share: null },
      error: { code: "no_mailbox" },
    };
    anchor = document.createElement("button");
    document.body.append(anchor);
  });

  afterEach(async () => {
    if (component) await unmount(component);
    component = undefined;
    anchor.remove();
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  it("sends an invite refused for a missing mailbox to the mailbox setup in Contacts > Invitations", async () => {
    component = mount(ShareDialog, {
      target: document.body,
      props: { anchor, target: { scope: { kind: "notes_page", rootKey: "page:a" }, title: "Garden" }, onClose },
    });
    flushSync();
    await tick();

    const notice = document.querySelector("[data-share-dialog] [role=alert]");
    expect(notice?.textContent).toContain("Set up invitations in Contacts first");
    const action = [...(notice?.querySelectorAll("button") ?? [])].find((button) => button.textContent === "Set up invitations");
    expect(action).toBeDefined();
    action?.click();

    expect(onClose).toHaveBeenCalledTimes(1);
    expect(stores.openSettings).toHaveBeenCalledWith("contacts", { contactsTab: "invitations" });
  });
});
