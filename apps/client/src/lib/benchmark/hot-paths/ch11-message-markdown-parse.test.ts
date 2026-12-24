// @vitest-environment jsdom

/**
 * CH11 (M3, `interaction.md`): message Markdown is parsed once.
 *
 * Mounts the real `ChatOrganizationalMessage` component for one 50-message page of the bench channel (parsed by the
 * real `parseChatChannelPage`), unmounts the page the way a channel switch or a virtualized scroll does, and mounts it
 * again. `renderOrganizationalMarkdown` is wrapped in a counting passthrough with `vi.mock`, so the real renderer
 * runs and every call is counted.
 *
 * Counted unit: `parses`, calls of `renderOrganizationalMarkdown`. Each component keeps its last render only in
 * instance state, so a remount parses every message again: 50 on the first mount and 50 on the remount at the pin.
 * "Done when" (remounting a page of messages parses nothing) expects the remount count to fall to 0, with the first
 * mount still at 50.
 */
import { mount, tick, unmount } from "svelte";
import { afterEach, describe, expect, it, vi } from "vitest";
import { chatChannelFixture } from "$lib/benchmark/bench-kit/fixtures/chat";
import { medianTime, reportCount, reportTiming } from "$lib/benchmark/bench-kit/timer";
import type { ChatMessageRead } from "$lib/chat/contracts";
import { parseChatChannelPage } from "$lib/chat/validation/organizational";
import ChatOrganizationalMessage from "$lib/components/chat/timeline/ChatOrganizationalMessage.svelte";

const counted = vi.hoisted(() => ({ parses: 0 }));

vi.mock("$lib/chat/timeline/organizational-markdown", async (importOriginal) => {
  const original = await importOriginal<typeof import("$lib/chat/timeline/organizational-markdown")>();
  return {
    ...original,
    renderOrganizationalMarkdown: (...args: Parameters<typeof original.renderOrganizationalMarkdown>) => {
      counted.parses += 1;
      return original.renderOrganizationalMarkdown(...args);
    },
  };
});

vi.mock("$lib/api/chat", async (importOriginal) => ({
  ...await importOriginal<typeof import("$lib/api/chat")>(),
  listChatConversationPeople: async () => [],
}));

vi.mock("$lib/stores/contacts.svelte", () => ({
  getContacts: () => ({
    loaded: true,
    activeContacts: [],
    blocked: [],
    requests: [],
    ensureLoaded: async () => undefined,
  }),
}));

const PAGE_SIZE = 50;

interface MountedPage {
  target: HTMLDivElement;
  components: ReturnType<typeof mount>[];
}

async function mountPage(messages: readonly ChatMessageRead[]): Promise<MountedPage> {
  const target = document.createElement("div");
  document.body.append(target);
  const components = messages.map((message) => mount(ChatOrganizationalMessage, { target, props: { message } }));
  await tick();
  return { target, components };
}

async function unmountPage(page: MountedPage): Promise<void> {
  for (const component of page.components) await unmount(component);
  page.target.remove();
}

describe("CH11: Chat message Markdown parsing", () => {
  let mounted: MountedPage | null = null;

  afterEach(async () => {
    if (mounted) await unmountPage(mounted);
    mounted = null;
  });

  it("parses every message again when a page remounts", async () => {
    const messages = parseChatChannelPage(chatChannelFixture().page(null, PAGE_SIZE)).messages;
    expect(messages).toHaveLength(PAGE_SIZE);

    counted.parses = 0;
    mounted = await mountPage(messages);
    const firstMount = counted.parses;
    expect(mounted.target.querySelectorAll(".message-copy")).toHaveLength(PAGE_SIZE);
    await unmountPage(mounted);
    mounted = null;

    counted.parses = 0;
    mounted = await mountPage(messages);
    const remount = counted.parses;
    await unmountPage(mounted);
    mounted = null;

    const timing = await medianTime("CH11 remount of a 50-message page", async () => {
      const page = await mountPage(messages);
      await unmountPage(page);
    }, { runs: 3, warmup: 1 });
    reportTiming(timing, { messages: PAGE_SIZE });
    reportCount("CH11 Markdown parses", { firstMount, remount });

    expect(firstMount).toBe(PAGE_SIZE);
    expect(remount).toBe(PAGE_SIZE);
  });
});
