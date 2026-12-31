// @vitest-environment jsdom

import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ScopeAccess } from "$lib/api/collaboration";
import type { ShareRequest } from "./sharing-flow";
import ShareDialog from "./ShareDialog.svelte";

const stores = vi.hoisted(() => ({
  openServer: vi.fn<() => void>(),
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
  invitationsReady: true,
  shareBlock: null,
  privateBlock: null,
  channelPrivacy: null,
  earlierShares: [],
  channelFrozen: false,
};

vi.mock("$lib/stores/sharing.svelte", () => ({
  getSharing: () => ({
    get state() {
      return { phase: "ready", target: { scope: { kind: "notes_page", rootKey: "page:a" }, title: "Garden" }, result: { kind: "none" } };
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
  getInvitations: () => ({ data: null, start: () => undefined }),
}));
vi.mock("$lib/stores/scope-codes.svelte", () => ({
  getScopeCodes: () => ({ state: { phase: "closed" }, codes: [], open: () => undefined, close: () => undefined, refresh: () => undefined }),
}));
vi.mock("$lib/stores/preferences.svelte", () => ({ getPreferences: () => ({ profileDisplayName: "Ana" }) }));
vi.mock("$lib/stores/invitation-server.svelte", () => ({ getInvitationServer: () => ({ dialogOpen: false, openDialog: stores.openServer }) }));

describe("ShareDialog", () => {
  let anchor: HTMLButtonElement;
  let component: ReturnType<typeof mount> | undefined;
  const onClose = vi.fn<() => void>();

  beforeEach(() => {
    vi.stubGlobal("__GANBARU_BUILD_PLATFORM__", "linux");
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    stores.openServer.mockReset();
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

  it("opens the invitation server setup over the dialog when an invite is refused for lack of one", async () => {
    component = mount(ShareDialog, {
      target: document.body,
      props: { anchor, target: { scope: { kind: "notes_page", rootKey: "page:a" }, title: "Garden" }, onClose },
    });
    flushSync();
    await tick();

    const notice = document.querySelector("[data-share-dialog] [role=alert]");
    expect(notice?.textContent).toContain("Set up an invitation server first");
    const action = [...(notice?.querySelectorAll("button") ?? [])].find((button) => button.textContent === "Set up");
    expect(action).toBeDefined();
    action?.click();

    expect(stores.openServer).toHaveBeenCalledTimes(1);
    expect(onClose).not.toHaveBeenCalled();
  });
});
