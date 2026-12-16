// @vitest-environment jsdom

/**
 * CH12 (M3, `interaction.md`): the feed scroll handler does one read per frame.
 *
 * Mounts the real `ChatChannelFeed` over the 500-message bench channel (parsed by the real `parseChatChannelPage`),
 * waits for it to restore its position, and then fires 10 scroll events inside one frame, as a wheel or touch fling
 * delivers them before the next animation frame. jsdom has no layout, so the feed element reports a fixed geometry
 * through counting getters, and `getBoundingClientRect` is spied on to count the rectangle reads of the feed and its
 * row list.
 *
 * Counted units, per burst of 10 events in one frame:
 * - `rectReads`: `getBoundingClientRect` calls. `rememberScrollPosition` calls `syncViewport`, which reads the row
 *   list and the feed rectangles, so 2 per event: 20 at the pin.
 * - `storeWrites`: `chat.setOrganizationalScrollPosition` calls, one per event even when the position is the same:
 *   10 at the pin.
 * "Done when" (one layout read per frame) expects `rectReads` at 2 (one `syncViewport` per frame) and `storeWrites`
 * at most 1, or 0 when the position did not change.
 */
import { mount, tick, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { chatChannelFixture } from "$lib/benchmark/bench-kit/fixtures/chat";
import { medianTime, reportCount, reportTiming } from "$lib/benchmark/bench-kit/timer";
import type { ChatChannelRead } from "$lib/chat/contracts";
import { parseChatChannelPage } from "$lib/chat/validation/organizational";
import ChatChannelFeed from "$lib/components/chat/channels/ChatChannelFeed.svelte";
import { getChat } from "$lib/stores/chat.svelte";
import { ChatChannelNavigationController } from "$lib/stores/chat/channel-navigation-controller.svelte";

const MESSAGE_COUNT = 500;
const EVENTS_PER_FRAME = 10;
const FEED_HEIGHT_PX = 600;
const FEED_SCROLL_HEIGHT_PX = 40_000;
const CHANNEL_ID = "channel:bench";

/** An archived channel, so the feed mounts without the composer. */
function archivedChannel(id: string): ChatChannelRead {
  const at = "2026-08-04T00:00:00.000Z";
  return {
    id,
    conversationId: `conversation:${id}`,
    projectId: "project:bench",
    name: "bench",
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

/** Geometry reads of the feed element, counted through getters jsdom does not lay out. */
interface FeedGeometry {
  reads: number;
  scrollTop: number;
}

function installFeedGeometry(feed: HTMLElement): FeedGeometry {
  const geometry: FeedGeometry = { reads: 0, scrollTop: 0 };
  Object.defineProperty(feed, "scrollTop", {
    configurable: true,
    get: () => {
      geometry.reads += 1;
      return geometry.scrollTop;
    },
    set: (value: number) => {
      geometry.scrollTop = Math.max(0, Math.min(value, FEED_SCROLL_HEIGHT_PX - FEED_HEIGHT_PX));
    },
  });
  Object.defineProperty(feed, "clientHeight", {
    configurable: true,
    get: () => {
      geometry.reads += 1;
      return FEED_HEIGHT_PX;
    },
  });
  Object.defineProperty(feed, "scrollHeight", {
    configurable: true,
    get: () => {
      geometry.reads += 1;
      return FEED_SCROLL_HEIGHT_PX;
    },
  });
  return geometry;
}

describe("CH12: Chat feed scroll handler", () => {
  const chat = getChat();
  const originalMessages = chat.channelMessages;
  const originalSelected = chat.selectedChannelId;
  const originalMessagesChannel = chat.channelMessagesChannelId;
  let target: HTMLDivElement | undefined;
  let component: ReturnType<typeof mount> | undefined;

  afterEach(async () => {
    if (component) await unmount(component);
    target?.remove();
    component = undefined;
    target = undefined;
    chat.channelMessages = originalMessages;
    chat.selectedChannelId = originalSelected;
    chat.channelMessagesChannelId = originalMessagesChannel;
    vi.restoreAllMocks();
  });

  it("reads layout and writes the store once per scroll event", async () => {
    vi.spyOn(ChatChannelNavigationController.prototype, "find").mockImplementation(archivedChannel);
    chat.channelMessages = parseChatChannelPage(chatChannelFixture(CHANNEL_ID, MESSAGE_COUNT).page(null, MESSAGE_COUNT)).messages;
    chat.selectedChannelId = CHANNEL_ID;
    chat.channelMessagesChannelId = CHANNEL_ID;

    target = document.createElement("div");
    document.body.append(target);
    component = mount(ChatChannelFeed, { target });
    const feed = target.querySelector<HTMLElement>("[role='feed']");
    if (!feed) throw new Error("The feed did not mount.");
    const geometry = installFeedGeometry(feed);
    await tick();
    await tick();
    await Promise.resolve();

    const rect = vi.spyOn(Element.prototype, "getBoundingClientRect");
    const storeWrite = vi.spyOn(chat, "setOrganizationalScrollPosition");

    /** Fires one frame's worth of scroll events, each moving the feed by 12 pixels. */
    function scrollBurst(): void {
      for (let event = 0; event < EVENTS_PER_FRAME; event += 1) {
        geometry.scrollTop = Math.max(0, geometry.scrollTop - 12);
        feed?.dispatchEvent(new Event("scroll"));
      }
    }

    geometry.scrollTop = 20_000;
    rect.mockClear();
    storeWrite.mockClear();
    geometry.reads = 0;
    scrollBurst();
    const rectReads = rect.mock.calls.length;
    const storeWrites = storeWrite.mock.calls.length;
    const geometryReads = geometry.reads;

    const timing = await medianTime("CH12 one frame of 10 scroll events", () => {
      scrollBurst();
    }, { runs: 9, warmup: 2 });
    reportTiming(timing, { events: EVENTS_PER_FRAME, messages: MESSAGE_COUNT });
    reportCount("CH12 reads per frame of 10 scroll events", { rectReads, storeWrites, geometryReads });

    expect(rectReads).toBe(2 * EVENTS_PER_FRAME);
    expect(storeWrites).toBe(EVENTS_PER_FRAME);
  });
});
