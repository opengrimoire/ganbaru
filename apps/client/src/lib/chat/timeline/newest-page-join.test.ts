import { describe, expect, it } from "vitest";
import type { ChatChannelPageRead, ChatMessageRead } from "$lib/chat/contracts";
import { joinNewestChannelPage } from "./newest-page-join";

const PAGE = 4;
const MAX_PAGES = 8;

function message(index: number, text = `message ${index}`): ChatMessageRead {
  return {
    itemId: `item:${String(index).padStart(4, "0")}`,
    orderKey: `k${String(index).padStart(4, "0")}`,
    normalizedMarkdown: text,
  } as ChatMessageRead;
}

/** The page of messages `[start, end)`, with the cursor of the page before it. */
function page(start: number, end: number, edits: ReadonlyMap<number, string> = new Map()): ChatChannelPageRead {
  const messages: ChatMessageRead[] = [];
  for (let index = start; index < end; index += 1) messages.push(message(index, edits.get(index)));
  return { channelId: "channel:one", messages, previousCursor: start > 0 ? String(start) : null, revision: 1 };
}

function shown(pages: readonly ChatChannelPageRead[] | null): string[] {
  return (pages ?? []).flatMap((entry) => entry.messages.map((item) => item.normalizedMarkdown));
}

/** Pages `[0, 20)` loaded four messages at a time, as scrolling back loads them. */
const LOADED = [page(0, 4), page(4, 8), page(8, 12), page(12, 16), page(16, 20)];

describe("joinNewestChannelPage", () => {
  it("keeps every loaded page when one message arrives", () => {
    const joined = joinNewestChannelPage(LOADED, page(17, 21), MAX_PAGES);
    expect(joined).toHaveLength(LOADED.length);
    expect(shown(joined)).toEqual(Array.from({ length: 21 }, (_, index) => `message ${index}`));
    expect(joined?.[0]).toBe(LOADED[0]);
    expect(joined?.at(-1)?.previousCursor).toBe("16");
  });

  it("shows edits and deletions inside the newest page and keeps older messages as loaded", () => {
    const joined = joinNewestChannelPage(LOADED, page(16, 20, new Map([[18, "edited"]])), MAX_PAGES);
    expect(shown(joined).slice(-4)).toEqual(["message 16", "message 17", "edited", "message 19"]);
    const withoutSeventeen = page(15, 20);
    withoutSeventeen.messages = withoutSeventeen.messages.filter((item) => item.itemId !== message(17).itemId);
    const removed = joinNewestChannelPage(LOADED, withoutSeventeen, MAX_PAGES);
    expect(shown(removed)).not.toContain("message 17");
    expect(shown(removed)).toHaveLength(19);
  });

  it("adds a page instead of growing the last one past a page's length", () => {
    let pages: ChatChannelPageRead[] | null = LOADED;
    for (let end = 21; end <= 28; end += 1) pages = joinNewestChannelPage(pages ?? [], page(end - PAGE, end), MAX_PAGES);
    expect(shown(pages)).toEqual(Array.from({ length: 28 }, (_, index) => `message ${index}`));
    expect(Math.max(...(pages ?? []).map((entry) => entry.messages.length))).toBeLessThan(2 * PAGE);
  });

  it("drops the oldest pages beyond the page limit", () => {
    const joined = joinNewestChannelPage(LOADED, page(19, 23), 3);
    expect(joined).toHaveLength(3);
    expect(shown(joined)[0]).toBe("message 8");
    expect(shown(joined).at(-1)).toBe("message 22");
  });

  it("asks for a full load when the newest page starts after the loaded messages end", () => {
    expect(joinNewestChannelPage(LOADED, page(30, 34), MAX_PAGES)).toBeNull();
    expect(joinNewestChannelPage([], page(30, 34), MAX_PAGES)).toBeNull();
  });

  it("takes a newest page that holds the whole channel as it is", () => {
    const whole = page(0, 3);
    expect(joinNewestChannelPage(LOADED, whole, MAX_PAGES)).toEqual([whole]);
  });
});
