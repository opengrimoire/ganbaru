import type { ChatChannelPageRead, ChatMessageRead } from "$lib/chat/contracts";
import { compareOrderKeyThenId } from "$lib/utils/order-key";

function orderedBefore(message: ChatMessageRead, boundary: ChatMessageRead): boolean {
  return compareOrderKeyThenId(message.orderKey, message.itemId, boundary.orderKey, boundary.itemId) < 0;
}

/**
 * Joins a fresh read of a channel's newest page to the pages loaded before it, so a change reads one bounded page and
 * keeps the older history the person scrolled back to. The newest page replaces every loaded message from its first
 * message on, which shows new, edited, and deleted messages in that range; loaded messages before it stay as they are.
 * A trimmed last page shorter than a page joins the newest page, so a message arriving does not add a page.
 *
 * @param loaded The loaded pages, oldest first.
 * @param newest The newest page just read.
 * @param maxPages The most pages to keep; the oldest pages go first.
 * @returns The joined pages, or `null` when the newest page starts after the loaded messages end, so joining would
 * leave a gap and the channel must load again from its newest page.
 */
export function joinNewestChannelPage(
  loaded: readonly ChatChannelPageRead[],
  newest: ChatChannelPageRead,
  maxPages: number,
): ChatChannelPageRead[] | null {
  const boundary = newest.messages[0];
  if (!boundary || newest.previousCursor === null) return [newest];
  if (!loaded.some((page) => page.messages.some((message) => message.itemId === boundary.itemId))) return null;
  const kept: ChatChannelPageRead[] = [];
  for (const page of loaded) {
    const messages = page.messages.filter((message) => orderedBefore(message, boundary));
    if (messages.length === 0) continue;
    kept.push(messages.length === page.messages.length ? page : { ...page, messages });
  }
  const last = kept.at(-1);
  if (!last) return [newest];
  const joined = last.messages.length < newest.messages.length
    ? [...kept.slice(0, -1), { ...newest, messages: [...last.messages, ...newest.messages], previousCursor: last.previousCursor }]
    : [...kept, newest];
  return joined.slice(-maxPages);
}
