/**
 * CH7 (M3, `interaction.md`): streaming appends instead of replacing.
 *
 * Drives the real `ChatTimelineController` the way the Chat store does while an agent reply streams: each 75 ms flush
 * of the native ingestion writes the reply row, the native change notice reaches `refreshNativeChange`, and the store
 * calls `refreshLatest`, which reads the changed rows with `readChatTimelineSince` and merges them into the loaded
 * pages. The two timeline reads are mocked at the `$lib/api/chat` boundary with a thread that pages and answers
 * since-reads the way the native reads do: a changed row comes back whole, with its full Markdown text.
 *
 * Counted units, per flush, with 250 rows loaded (five pages of 50) and the streaming reply as the newest row:
 * - `rowsMerged`: rows passed to `mergeTimelineItems` (wrapped in a counting passthrough with `vi.mock`) during the
 *   flush. A merge through `setPages` flattens every loaded page and merges and sorts all of them again, 250 rows here;
 *   a since-read that only rewrites loaded rows replaces them where they stand and merges none. Object identity of
 *   `timeline.items` entries is not a useful count here: the deep `$state` proxy hands back the same proxy for an
 *   unchanged row either way.
 * - `textCharsReceived`: characters of row text the since-read carries for the flush. The read returns the whole reply,
 *   so this grows with the reply: at the pin it equals the reply length (800 and 8,000 characters here, a ratio of 10).
 *
 * "Done when" (per-flush work constant in the message length) expects `rowsMerged` to fall to 0 (the streamed row is
 * replaced in place without re-sorting the loaded rows) and, if append offsets are adopted, `textCharsReceived` to be the appended
 * chunk only (40 characters here) at both reply lengths, a ratio of 1.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { medianTime, reportCount, reportTiming } from "$lib/benchmark/bench-kit/timer";
import type { ChatTimelineDeltaRead, ChatTimelineItemRead, ChatTimelinePageRead } from "$lib/chat/contracts";
import { ChatTimelineController } from "$lib/stores/chat/timeline-controller.svelte";

const api = vi.hoisted(() => ({
  readPage: vi.fn<(threadId: string, cursor: string | null) => Promise<ChatTimelinePageRead>>(),
  readSince: vi.fn<(threadId: string, afterChange: number) => Promise<ChatTimelineDeltaRead>>(),
}));

const merged = vi.hoisted(() => ({ rows: 0 }));

vi.mock("$lib/chat/timeline/virtualization", async (importOriginal) => {
  const original = await importOriginal<typeof import("$lib/chat/timeline/virtualization")>();
  return {
    ...original,
    mergeTimelineItems: (...args: Parameters<typeof original.mergeTimelineItems>) => {
      merged.rows += args[0].length + args[1].length;
      return original.mergeTimelineItems(...args);
    },
  };
});

vi.mock("$lib/api/chat", async (importOriginal) => ({
  ...await importOriginal<typeof import("$lib/api/chat")>(),
  readChatTimelinePage: api.readPage,
  readChatTimelineSince: api.readSince,
}));

const THREAD_ID = "thread:bench";
const PAGE_SIZE = 50;
const LOADED_PAGES = 5;
const THREAD_ROWS = 400;
/** Characters one flush appends to the streaming reply. */
const CHUNK = "streamed words arrive in a short chunk. ";
const SHORT_REPLY = 800;
const LONG_REPLY = 8_000;

function markdownOf(row: ChatTimelineItemRead): string {
  const value = row.data.value;
  if (typeof value !== "object" || value === null || !("markdown" in value) || typeof value.markdown !== "string") {
    throw new Error("Chat bench row has no Markdown");
  }
  return value.markdown;
}

/** One agent thread whose newest row is a reply being streamed, paged newest first like the native reads. */
class StreamingThread {
  private rows: ChatTimelineItemRead[] = [];
  private clock = 0;

  constructor(replyLength: number) {
    for (let sequence = 1; sequence < THREAD_ROWS; sequence += 1) this.rows.push(this.row(sequence, `message ${sequence}`));
    this.rows.push(this.row(THREAD_ROWS, CHUNK.repeat(Math.ceil(replyLength / CHUNK.length)).slice(0, replyLength)));
  }

  /** Append one chunk to the streaming reply, as one ingestion flush writes it. */
  flush(): void {
    const reply = this.rows[this.rows.length - 1];
    this.rows[this.rows.length - 1] = this.row(reply.sequenceAnchor, `${markdownOf(reply)}${CHUNK}`);
  }

  page(cursor: string | null): ChatTimelinePageRead {
    const end = cursor === null ? this.rows.length : Number(cursor);
    const start = Math.max(0, end - PAGE_SIZE);
    return {
      threadId: THREAD_ID,
      items: this.rows.slice(start, end),
      turns: [],
      previousCursor: start > 0 ? String(start) : null,
      nextCursor: null,
      threadRevision: this.rows.length,
      changeCursor: this.clock,
    };
  }

  since(afterChange: number): ChatTimelineDeltaRead {
    return {
      threadId: THREAD_ID,
      items: this.rows.filter((row) => row.changeSequence > afterChange),
      turns: [],
      removedItemIds: [],
      changeCursor: this.clock,
      hasMore: false,
      resetRequired: false,
      threadRevision: this.rows.length,
    };
  }

  private row(sequence: number, markdown: string): ChatTimelineItemRead {
    this.clock += 1;
    return {
      activityId: `activity-${String(sequence).padStart(5, "0")}`,
      turnId: null,
      sequenceAnchor: sequence,
      changeSequence: this.clock,
      kind: "message",
      data: { schemaVersion: 1, value: { markdown } },
    };
  }
}

interface FlushWork {
  loadedRows: number;
  rowsMerged: number;
  textCharsReceived: number;
}

async function measureFlush(label: string, replyLength: number): Promise<FlushWork> {
  const thread = new StreamingThread(replyLength);
  let textCharsReceived = 0;
  api.readPage.mockImplementation(async (_threadId, cursor) => thread.page(cursor));
  api.readSince.mockImplementation(async (_threadId, afterChange) => {
    const delta = thread.since(afterChange);
    textCharsReceived += delta.items.reduce((total, row) => total + markdownOf(row).length, 0);
    return delta;
  });
  const timeline = new ChatTimelineController({ selectedThreadId: () => THREAD_ID });
  await timeline.load(THREAD_ID);
  for (let page = 1; page < LOADED_PAGES; page += 1) await timeline.loadOlder();
  expect(timeline.pages).toHaveLength(LOADED_PAGES);

  const loadedBefore = timeline.items.length;
  textCharsReceived = 0;
  merged.rows = 0;
  thread.flush();
  await timeline.refreshLatest(THREAD_ID);
  expect(timeline.items).toHaveLength(loadedBefore);
  const work = { loadedRows: timeline.items.length, rowsMerged: merged.rows, textCharsReceived };

  const timing = await medianTime(label, async () => {
    thread.flush();
    await timeline.refreshLatest(THREAD_ID);
  }, { runs: 15, warmup: 3 });
  reportTiming(timing, { replyLength });
  reportCount(label, { replyLength, ...work });
  return work;
}

describe("CH7: Chat streaming flush work", () => {
  beforeEach(() => {
    api.readPage.mockReset();
    api.readSince.mockReset();
  });

  afterEach(() => {
    vi.clearAllMocks();
  });

  it("replaces the streamed row in place and receives the whole reply on each flush", async () => {
    const short = await measureFlush("CH7 flush, 800-character reply", SHORT_REPLY);
    const long = await measureFlush("CH7 flush, 8000-character reply", LONG_REPLY);
    reportCount("CH7 ratio 8000/800", { textCharsReceived: (long.textCharsReceived / short.textCharsReceived).toFixed(2) });

    // The flushed reply is its old length plus one chunk.
    expect(short).toEqual({ loadedRows: 250, rowsMerged: 0, textCharsReceived: SHORT_REPLY + CHUNK.length });
    expect(long).toEqual({ loadedRows: 250, rowsMerged: 0, textCharsReceived: LONG_REPLY + CHUNK.length });
  });
});
