// @vitest-environment jsdom

import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { chatChannelFixture } from "$lib/benchmark/bench-kit/fixtures/chat";
import type { ChatChannelRead } from "$lib/chat/contracts";
import { parseChatChannelPage } from "$lib/chat/validation/organizational";
import ChatChannelFeed from "./ChatChannelFeed.svelte";
import { getChat } from "$lib/stores/chat.svelte";
import { ChatChannelNavigationController } from "$lib/stores/chat/channel-navigation-controller.svelte";

const MESSAGE_COUNT = 200;
const FEED_HEIGHT_PX = 600;
const FEED_SCROLL_HEIGHT_PX = 16_000;
const READER_SCROLL_TOP_PX = 7_250;
const CHANNEL_ID = "channel:kept";

let paneShown = $state(true);
/** The pane the feed renders in, shown or hidden by the test. */
const pane = {
  shown: (): boolean => paneShown,
  set(value: boolean): void {
    paneShown = value;
  },
};

// The feed reads the pane only after mount, once the module above has run.
vi.mock("$lib/workspace-tabs/pane-shown", () => ({
  getWorkspacePaneShown: () => () => pane.shown(),
}));

/** An archived channel, so the feed mounts without the composer. */
function archivedChannel(id: string): ChatChannelRead {
  const at = "2026-08-04T00:00:00.000Z";
  return {
    id,
    conversationId: `conversation:${id}`,
    projectId: "project:kept",
    name: "kept",
    topic: "",
    isDefault: false,
    memberships: [],
    messageCount: MESSAGE_COUNT,
    unreadCount: 0,
    unreadReplyCount: 0,
    unseenFailure: false,
    audience: "project",
    latestPreview: null,
    lastActivityAt: at,
    attentionState: null,
    revision: 1,
    archivedAt: at,
    createdAt: at,
    updatedAt: at,
  };
}

/** Gives every element a scroll geometry, since jsdom does not lay out. */
function installScrollGeometry(): () => void {
  const scrollTops = new WeakMap<Element, number>();
  const prototype = HTMLElement.prototype;
  Object.defineProperty(prototype, "scrollTop", {
    configurable: true,
    get(this: Element) { return scrollTops.get(this) ?? 0; },
    set(this: Element, value: number) {
      scrollTops.set(this, Math.max(0, Math.min(value, FEED_SCROLL_HEIGHT_PX - FEED_HEIGHT_PX)));
    },
  });
  Object.defineProperty(prototype, "scrollHeight", { configurable: true, get: () => FEED_SCROLL_HEIGHT_PX });
  Object.defineProperty(prototype, "clientHeight", { configurable: true, get: () => FEED_HEIGHT_PX });
  return () => {
    for (const name of ["scrollTop", "scrollHeight", "clientHeight"]) Reflect.deleteProperty(prototype, name);
  };
}

async function settle(): Promise<void> {
  await tick();
  await tick();
  await Promise.resolve();
}

describe("Chat channel feed in a kept pane", () => {
  const chat = getChat();
  const originalMessages = chat.channelMessages;
  const originalSelected = chat.selectedChannelId;
  const originalMessagesChannel = chat.channelMessagesChannelId;
  let restoreGeometry: () => void = () => {};
  let target: HTMLDivElement | undefined;
  let component: ReturnType<typeof mount> | undefined;

  beforeEach(() => {
    restoreGeometry = installScrollGeometry();
    pane.set(true);
  });

  afterEach(async () => {
    if (component) await unmount(component);
    target?.remove();
    component = undefined;
    target = undefined;
    restoreGeometry();
    chat.channelMessages = originalMessages;
    chat.selectedChannelId = originalSelected;
    chat.channelMessagesChannelId = originalMessagesChannel;
    vi.restoreAllMocks();
  });

  it("goes back to the reader's position when the pane shows again after its box lost the scroll offset", async () => {
    vi.spyOn(ChatChannelNavigationController.prototype, "find").mockImplementation(archivedChannel);
    chat.channelMessages = parseChatChannelPage(chatChannelFixture(CHANNEL_ID, MESSAGE_COUNT).page(null, MESSAGE_COUNT)).messages;
    chat.selectedChannelId = CHANNEL_ID;
    chat.channelMessagesChannelId = CHANNEL_ID;
    target = document.body.appendChild(document.createElement("div"));
    component = mount(ChatChannelFeed, { target });
    const feed = target.querySelector<HTMLElement>("[role='feed']");
    if (!feed) throw new Error("The feed did not mount.");
    await settle();
    feed.scrollTop = READER_SCROLL_TOP_PX;
    feed.dispatchEvent(new Event("scroll"));

    pane.set(false);
    flushSync();
    // A box without layout comes back at its start in some engines.
    feed.scrollTop = 0;
    pane.set(true);
    flushSync();
    await settle();

    expect(feed.scrollTop).toBe(READER_SCROLL_TOP_PX);
  });
});
