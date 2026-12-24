import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ChatPersonalNotice } from "$lib/api/chat/notices";
import type { ChatQuietStateRead } from "$lib/chat/contracts";
import {
  createPersonalNoticeCoordinator,
  personalNoticeText,
  type PersonalNoticeCoordinator,
  type PersonalNoticeLabels,
} from "./personal-notices";
import { ChatQuietStatus } from "./quiet-status.svelte";

function notice(id: string, overrides: Partial<ChatPersonalNotice> = {}): ChatPersonalNotice {
  return {
    itemId: id,
    conversationId: "conversation:design",
    kind: "mention",
    projectId: "project:one",
    channelId: "channel:design",
    channelName: "design",
    replyThreadId: null,
    authorName: "Bob",
    preview: `Message ${id}`,
    createdAt: "2026-11-12T10:00:00.000Z",
    unreadCount: 1,
    ...overrides,
  };
}

/** The main window as the coordinator sees it: the native notice list, preferences, quiet state, and visibility. */
interface MainWindow {
  coordinator: PersonalNoticeCoordinator;
  delivered: string[][];
  native: ChatPersonalNotice[];
  enabled: boolean | null;
  quiet: boolean;
  visible: Set<string>;
  quietStatus: ChatQuietStatus;
}

describe("personal notice coordinator", () => {
  let windows: MainWindow[] = [];

  function start(): MainWindow {
    const window = {
      delivered: [] as string[][],
      native: [] as ChatPersonalNotice[],
      enabled: true as boolean | null,
      quiet: false,
      visible: new Set<string>(),
    };
    const quietStatus = new ChatQuietStatus({
      read: (): Promise<ChatQuietStateRead> => Promise.resolve({ quiet: window.quiet, reason: null, endsAt: null }),
    });
    const coordinator = createPersonalNoticeCoordinator({
      list: async () => {
        await Promise.resolve();
        return [...window.native];
      },
      isVisible: (entry) => window.visible.has(entry.itemId),
      enabled: () => window.enabled,
      deliver: (notices) => window.delivered.push(notices.map((entry) => entry.itemId)),
      quietStatus,
    });
    const created = Object.assign(window, { coordinator, quietStatus });
    windows.push(created);
    return created;
  }

  async function settle(): Promise<void> {
    await vi.advanceTimersByTimeAsync(0);
  }

  beforeEach(() => {
    vi.useFakeTimers();
    vi.stubGlobal("window", new EventTarget());
    vi.spyOn(console, "error").mockImplementation(() => {});
  });

  afterEach(() => {
    for (const window of windows) window.coordinator.dispose();
    windows = [];
    vi.useRealTimers();
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it("stays silent for what was already unread at startup and announces each later message once", async () => {
    const test = start();
    test.native = [notice("old")];
    await settle();
    test.coordinator.refresh();
    await settle();
    expect(test.delivered).toEqual([]);

    test.native = [notice("new"), notice("old")];
    test.coordinator.refresh();
    await settle();
    test.coordinator.refresh();
    await settle();
    expect(test.delivered).toEqual([["new"]]);
  });

  it("carries the still unread messages of the previous notification into the next one", async () => {
    const test = start();
    await settle();
    test.coordinator.refresh();
    await settle();
    for (const native of [["a"], ["b", "a"], ["c", "b"], ["d", "c", "b"]]) {
      test.native = native.map((id) => notice(id));
      if (native[0] === "d") test.visible.add("b");
      test.coordinator.refresh();
      await settle();
    }
    expect(test.delivered).toEqual([["a"], ["b", "a"], ["c", "b"], ["d", "c"]]);
  });

  it("does not notify a message whose place the person is looking at", async () => {
    const test = start();
    await settle();
    test.coordinator.refresh();
    await settle();
    test.native = [notice("seen")];
    test.visible.add("seen");
    test.coordinator.refresh();
    await settle();
    test.visible.clear();
    test.coordinator.refresh();
    await settle();
    expect(test.delivered).toEqual([]);
  });

  it("holds messages while quiet and delivers those still unread once quiet ends", async () => {
    const test = start();
    test.quiet = true;
    await settle();
    test.coordinator.refresh();
    await settle();
    test.native = [notice("b"), notice("a")];
    test.coordinator.refresh();
    await settle();
    expect(test.delivered).toEqual([]);

    // One was read on another device meanwhile, which only the read when quiet ends sees.
    test.native = [notice("b")];
    test.quiet = false;
    test.quietStatus.refresh();
    await settle();
    expect(test.delivered).toEqual([["b"]]);
  });

  it("holds messages until the settings are read and drops them when the notifications are off", async () => {
    const test = start();
    test.enabled = null;
    await settle();
    test.coordinator.refresh();
    await settle();
    test.native = [notice("a")];
    test.coordinator.refresh();
    await settle();
    expect(test.delivered).toEqual([]);
    test.enabled = true;
    test.coordinator.reevaluate();
    expect(test.delivered).toEqual([["a"]]);

    test.enabled = false;
    test.native = [notice("b"), notice("a")];
    test.coordinator.refresh();
    await settle();
    test.enabled = true;
    test.coordinator.reevaluate();
    test.coordinator.refresh();
    await settle();
    expect(test.delivered).toEqual([["a"]]);
  });

  it("takes a fresh silent baseline after a vault switch and ignores a read of the previous vault", async () => {
    const test = start();
    await settle();
    test.coordinator.refresh();
    await settle();
    test.native = [notice("previous")];
    test.coordinator.refresh();
    test.coordinator.reset();
    await settle();
    expect(test.delivered).toEqual([]);

    test.coordinator.refresh();
    await settle();
    test.native = [notice("next"), notice("previous")];
    test.coordinator.refresh();
    await settle();
    expect(test.delivered).toEqual([["next"]]);
  });
});

const labels: PersonalNoticeLabels = {
  mentionTitle: (author, channel) => `${author} in ${channel}`,
  directTitle: (author) => `${author} wrote`,
  messageBody: "Open to read",
  messagesTitle: (count) => `${count} messages`,
  messagesBody: (people) => `From ${people}`,
  unknownAuthor: "Someone",
  list: (values) => values.join(" and "),
  openMessage: "Open",
};

describe("personal notice text", () => {
  it("shows the preview only when the device allows content", () => {
    expect(personalNoticeText([notice("a")], true, labels)).toMatchObject({ title: "Bob in design", body: "Message a" });
    expect(personalNoticeText([notice("a")], false, labels)).toMatchObject({ body: "Open to read" });
  });

  it("opens a direct message by its conversation with the author as its title", () => {
    const direct = notice("a", { kind: "direct", channelId: null, channelName: null, authorName: null });
    expect(personalNoticeText([direct], false, labels)).toEqual({
      title: "Someone wrote",
      body: "Open to read",
      openLabel: "Open",
      target: {
        kind: "message",
        projectId: "project:one",
        conversationId: "conversation:design",
        channelId: null,
        replyThreadId: null,
        itemId: "a",
        title: "Someone",
      },
    });
  });

  it("counts several messages, names each author once, and opens the newest", () => {
    const text = personalNoticeText(
      [notice("b", { replyThreadId: "reply-thread:1" }), notice("a", { authorName: "Eve" }), notice("c")],
      true,
      labels,
    );
    expect(text).toMatchObject({
      title: "3 messages",
      body: "From Bob and Eve",
      target: { itemId: "b", channelId: "channel:design", replyThreadId: "reply-thread:1", title: null },
    });
  });

  it("cuts a long direct title to the bytes a target carries without splitting a character", () => {
    const direct = notice("a", { kind: "direct", channelId: null, channelName: null, authorName: "\u00e9".repeat(200) });
    const title = personalNoticeText([direct], false, labels)?.target;
    if (title?.kind !== "message" || title.title === null) throw new Error("A direct notice opens by its title");
    expect(new TextEncoder().encode(title.title).byteLength).toBe(256);
    expect(title.title).toBe("\u00e9".repeat(128));
  });

  it("builds nothing for a message without a project to open", () => {
    expect(personalNoticeText([notice("a", { projectId: null })], true, labels)).toBeNull();
  });
});
