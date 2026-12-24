// @vitest-environment jsdom

/**
 * Scoreboard row 19: loaded Chat channel pages kept when a new message arrives, of 5 loaded.
 *
 * Drives the real Chat store and its communication controller with the counting IPC mock: the user opens a
 * 500-message channel and scrolls back four pages, then a message arrives as an organizational native change
 * (`handleOrganizationChange`), the path an agent or another participant's message takes. Sync batches
 * (`refreshFromSync`) and other windows (`refreshFromOtherWindow`) end in the same forced channel reload, but
 * both need a fully loaded Chat store, so this bench drives the shared step they all call.
 */
import { afterEach, describe, expect, it } from "vitest";
import { getChat } from "$lib/stores/chat.svelte";
import { flushConfig } from "$lib/vault/config";
import { installCountingIpc, settle, type CountingIpc } from "../bench-kit/ipc";
import { chatChannelFixture, chatMessageItemId } from "../bench-kit/fixtures/chat";
import { createVaultConfigHandlers } from "../bench-kit/fixtures/quick-notes";
import { reportCount } from "../bench-kit/timer";

const PAGE_SIZE = 50;
const LOADED_PAGES = 5;

describe("row 19: Chat pages kept when a new message arrives", () => {
  let ipc: CountingIpc | undefined;

  afterEach(() => {
    ipc?.dispose();
    ipc = undefined;
  });

  it("keeps all 5 loaded channel pages after an organizational change", async () => {
    const channel = chatChannelFixture();
    ipc = installCountingIpc({
      ...createVaultConfigHandlers(),
      read_benchmark_state: () => null,
      select_database_target: () => "sqlite:ganbaru.sqlite",
      chat_read_channel_page: (args) => {
        const cursor = typeof args?.cursor === "string" ? args.cursor : null;
        const limit = typeof args?.limit === "number" ? args.limit : PAGE_SIZE;
        return channel.page(cursor, limit);
      },
      chat_list_review_queue: () => ({ items: [], total: 0, failureCount: 0, truncated: false }),
    });
    const chat = getChat();
    chat.selectedChannelId = channel.channelId;

    await chat.loadChannelMessages(channel.channelId);
    for (let page = 1; page < LOADED_PAGES; page += 1) await chat.loadOlderChannelMessages();
    expect(chat.channelPages).toHaveLength(LOADED_PAGES);
    expect(chat.channelPages[0].messages[0].itemId).toBe(chatMessageItemId(500 - LOADED_PAGES * PAGE_SIZE));

    // The first profile color save is a debounced startup write, not part of the message's cost.
    await settle();
    await flushConfig();
    ipc.reset();
    const arrived = channel.append();
    await chat.handleOrganizationChange();
    await settle();

    const kept = chat.channelPages.length;
    const messages = chat.channelPages.flatMap((page) => page.messages);
    reportCount("row 19 Chat pages kept of 5", {
      kept,
      messagesShown: messages.length,
      pageReads: ipc.calls("chat_read_channel_page"),
      ipcCalls: ipc.calls(),
    });
    expect(messages.at(-1)?.itemId).toBe(arrived);
    expect(kept).toBe(LOADED_PAGES);
    expect(messages).toHaveLength(LOADED_PAGES * PAGE_SIZE + 1);
    expect(ipc.counts()).toEqual({ chat_list_review_queue: 1, chat_read_channel_page: 1 });
    expect(ipc.unhandled()).toEqual([]);
  });
});
