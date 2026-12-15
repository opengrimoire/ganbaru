// @vitest-environment jsdom

import { mount, tick, unmount } from "svelte";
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
const CHANNEL_ID = "channel:rebuild";

/** An archived channel, so the feed mounts without the composer. */
function archivedChannel(id: string): ChatChannelRead {
  const at = "2026-08-04T00:00:00.000Z";
  return {
    id,
    conversationId: `conversation:${id}`,
    projectId: "project:rebuild",
    name: "rebuild",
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
  // The element prototype keeps the jsdom geometry, so dropping these overrides restores it.
  return () => {
    for (const name of ["scrollTop", "scrollHeight", "clientHeight"]) Reflect.deleteProperty(prototype, name);
  };
}

async function settle(): Promise<void> {
  await tick();
  await tick();
  await Promise.resolve();
}

describe("Chat channel feed rebuild", () => {
  const chat = getChat();
  const originalMessages = chat.channelMessages;
  const originalSelected = chat.selectedChannelId;
  const originalMessagesChannel = chat.channelMessagesChannelId;
  let restoreGeometry: () => void = () => {};
  let target: HTMLDivElement | undefined;
  let component: ReturnType<typeof mount> | undefined;

  beforeEach(() => {
    restoreGeometry = installScrollGeometry();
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

  function mountFeed(): HTMLElement {
    target ??= document.body.appendChild(document.createElement("div"));
    component = mount(ChatChannelFeed, { target });
    const feed = target.querySelector<HTMLElement>("[role='feed']");
    if (!feed) throw new Error("The feed did not mount.");
    return feed;
  }

  it("comes back at the reader's scroll position with the same loaded history and the same channel", async () => {
    vi.spyOn(ChatChannelNavigationController.prototype, "find").mockImplementation(archivedChannel);
    chat.channelMessages = parseChatChannelPage(chatChannelFixture(CHANNEL_ID, MESSAGE_COUNT).page(null, MESSAGE_COUNT)).messages;
    chat.selectedChannelId = CHANNEL_ID;
    chat.channelMessagesChannelId = CHANNEL_ID;
    const loadedHistory = chat.channelMessages;

    const first = mountFeed();
    await settle();
    expect(first.scrollTop).toBe(FEED_SCROLL_HEIGHT_PX - FEED_HEIGHT_PX);
    first.scrollTop = 7_250;
    first.dispatchEvent(new Event("scroll"));
    if (component) await unmount(component);
    component = undefined;

    const rebuilt = mountFeed();
    await settle();

    expect(rebuilt).not.toBe(first);
    expect(rebuilt.scrollTop).toBe(7_250);
    expect(chat.selectedChannelId).toBe(CHANNEL_ID);
    expect(chat.channelMessages).toBe(loadedHistory);
  });
});
