// @vitest-environment jsdom

/**
 * Row 20: work one position-only Music frame does in the player store with 5,000 and with 50 queue entries.
 *
 * Runs the real `music-player` store over the counting IPC mock. The mock answers the native session commands the
 * way the session stream does: the subscription sends a first frame with every queue row, and each later frame is a
 * position tick that leaves the rows out (`queue: null`). Frames travel the real path: a channel notice, a
 * `music_session_read_frame` read, the frame parser, the session client, and the store's snapshot apply.
 *
 * Counted units, per position frame:
 * - `queueVisits`: queue entries the store's snooze and skip presentation visits. It runs over the whole queue, so a
 *   frame that runs it visits every entry.
 * - `snoozeClockReads`: clock reads on the frame's path. The session client reads the clock only for frames with
 *   effects, and these frames have none.
 * - Reruns of store reads a Music surface tracks, counted with `countReruns` over a run of frames.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { installCountingIpc, settle, type CountingIpc, type IpcArgs } from "$lib/benchmark/bench-kit/ipc";
import type { RerunCounter } from "$lib/benchmark/bench-kit/reruns.svelte";
import { medianTime, reportCount, reportTiming } from "$lib/benchmark/bench-kit/timer";
import { createMusicSessionFixture, type MusicSessionFixture } from "$lib/benchmark/bench-kit/fixtures/music";
import type { NativeMusicSnapshot } from "$lib/music/session/native-session";

const presentation = vi.hoisted(() => ({ visits: 0 }));

vi.mock("$lib/stores/music-player/queue-presentation", async (importOriginal) => {
  const actual = await importOriginal<typeof import("$lib/stores/music-player/queue-presentation")>();
  return {
    ...actual,
    presentMusicQueue: (...args: Parameters<typeof actual.presentMusicQueue>) => {
      presentation.visits += args[0].length;
      return actual.presentMusicQueue(...args);
    },
  };
});

const LARGE_QUEUE = 5_000;
const SMALL_QUEUE = 50;
/** Position frames counted for reruns. */
const RERUN_FRAMES = 10;
/** Position frames counted for queue visits. */
const POSITION_FRAMES = 100;
/** Position step between frames, as a playing track reports it. */
const FRAME_STEP_MS = 250;
/** Microtask turns allowed for one frame to reach the store; the whole path runs on promise callbacks. */
const MAX_FRAME_TURNS = 1_000;

type MusicPlayer = ReturnType<typeof import("$lib/stores/music-player.svelte").getMusicPlayer>;

interface FrameReceiver {
  onmessage: (value: unknown) => void;
}

function isFrameReceiver(value: unknown): value is FrameReceiver {
  return typeof value === "object" && value !== null && "onmessage" in value && typeof value.onmessage === "function";
}

function argText(args: IpcArgs, key: string): string {
  const value = args?.[key];
  if (typeof value !== "string") throw new Error(`Music bench expected text ${key}`);
  return value;
}

function argNumber(args: IpcArgs, key: string): number {
  const value = args?.[key];
  if (typeof value !== "number") throw new Error(`Music bench expected number ${key}`);
  return value;
}

/** The native Music session as the stream and command replies present it. */
class SessionStream {
  private receiver: FrameReceiver | null = null;
  private subscriptionId = "";
  private sequence = 0;
  private revision = 1;
  private positionMs = 0;
  private readonly frames = new Map<number, unknown>();

  constructor(private readonly fixture: MusicSessionFixture) {}

  readonly handlers = {
    music_session_subscribe: (args: IpcArgs) => {
      const channel = args?.channel;
      if (!isFrameReceiver(channel)) throw new Error("Music bench expected a channel");
      this.receiver = channel;
      this.subscriptionId = argText(args, "subscriptionId");
      this.send(this.fixture.queueSnapshot(this.nextRevision(), this.positionMs));
      return null;
    },
    music_session_read_frame: (args: IpcArgs) => this.frames.get(argNumber(args, "sequence")),
    music_session_acknowledge: (args: IpcArgs) => {
      this.frames.delete(argNumber(args, "sequence"));
      return null;
    },
    music_session_host: () => null,
    music_session_unsubscribe: () => null,
    music_session_command: () => this.fixture.positionSnapshot(this.nextRevision(), this.positionMs),
    /** The fixture tracks have no cover. */
    music_register_track_artwork: () => null,
    music_retain_hosted_media: () => null,
  };

  /** Send the next position tick and return its position. */
  tick(): number {
    this.positionMs += FRAME_STEP_MS;
    this.send(this.fixture.positionSnapshot(this.nextRevision(), this.positionMs));
    return this.positionMs;
  }

  private nextRevision(): number {
    this.revision += 1;
    return this.revision;
  }

  private send(snapshot: NativeMusicSnapshot): void {
    if (!this.receiver) throw new Error("Music bench stream has no subscriber");
    this.sequence += 1;
    this.frames.set(this.sequence, {
      subscriptionId: this.subscriptionId,
      sequence: this.sequence,
      effectsExpireAtMs: 0,
      snapshot,
      effects: [],
    });
    this.receiver.onmessage({ kind: "update", subscriptionId: this.subscriptionId, sequence: this.sequence });
  }
}

/** Wait on promise callbacks only, so a timed frame does not include timer delays. */
async function untilPosition(player: MusicPlayer, positionMs: number): Promise<void> {
  for (let turn = 0; turn < MAX_FRAME_TURNS; turn += 1) {
    if (player.snapshot.positionMs === positionMs) return;
    await Promise.resolve();
  }
  throw new Error(`Music bench frame at ${positionMs} ms did not reach the store`);
}

interface FrameWork {
  /** Queue entries visited over {@link POSITION_FRAMES} frames. */
  queueVisits: number;
  snoozeClockReads: number;
  /** Reruns per tracked read over {@link RERUN_FRAMES} frames. */
  reruns: Record<string, number>;
}

async function measureQueue(label: string, entryCount: number, ipcOut: (ipc: CountingIpc) => void): Promise<FrameWork> {
  const fixture = createMusicSessionFixture({ entryCount });
  const stream = new SessionStream(fixture);
  const ipc = installCountingIpc(stream.handlers);
  ipcOut(ipc);
  // Imported after the module reset with the store, so both use the same Svelte runtime and effects track its state.
  const { getMusicPlayer } = await import("$lib/stores/music-player.svelte");
  const { countReruns } = await import("$lib/benchmark/bench-kit/reruns.svelte");
  const player = getMusicPlayer();
  const counters: Record<string, RerunCounter<unknown>> = {};
  try {
    player.init();
    await vi.waitFor(() => expect(player.queue).toHaveLength(entryCount));
    await settle();
    expect(player.savedQueueEntries).toHaveLength(entryCount);

    const clock = vi.spyOn(Date, "now");
    const tickedTo = stream.tick();
    await untilPosition(player, tickedTo);
    const snoozeClockReads = clock.mock.calls.length;
    clock.mockRestore();
    await settle();

    Object.assign(counters, {
      queue: countReruns(() => player.queue),
      savedQueueEntries: countReruns(() => player.savedQueueEntries),
      activeQueueItemIds: countReruns(() => player.activeQueueItemIds),
      currentSource: countReruns(() => player.currentSource),
      loadedTitle: countReruns(() => player.loadedTitle),
      progressValue: countReruns(() => player.progressValue),
      sourceQueueSnoozedItemIds: countReruns(() => player.sourceQueueSnoozedItemIds),
      savedQueueSkippedCount: countReruns(() => Object.values(player.savedQueueSkipBreakdown).reduce((total, count) => total + count, 0)),
    });
    for (let frame = 0; frame < RERUN_FRAMES; frame += 1) {
      await untilPosition(player, stream.tick());
    }
    await settle();
    const reruns = Object.fromEntries(Object.entries(counters).map(([name, counter]) => [name, counter.reruns]));
    for (const counter of Object.values(counters)) counter.dispose();

    presentation.visits = 0;
    for (let frame = 0; frame < POSITION_FRAMES; frame += 1) {
      await untilPosition(player, stream.tick());
    }
    const queueVisits = presentation.visits;

    const timing = await medianTime(label, async () => {
      await untilPosition(player, stream.tick());
    }, { runs: 25, warmup: 5 });
    await settle();
    reportTiming(timing, { queueEntries: entryCount });
    reportCount(label, { queueEntries: entryCount, queueVisits, snoozeClockReads, ...reruns });
    return { queueVisits, snoozeClockReads, reruns };
  } finally {
    for (const counter of Object.values(counters)) counter.dispose();
    player.destroy();
    await settle();
  }
}

describe("row 20: Music position frame work", () => {
  let ipc: CountingIpc | null = null;

  beforeEach(() => {
    vi.resetModules();
  });

  afterEach(() => {
    ipc?.dispose();
    ipc = null;
  });

  it("leaves the queue and queue-wide reads alone on position frames, at any queue size", async () => {
    const large = await measureQueue("row 20 position frame, 5000-entry queue", LARGE_QUEUE, (installed) => { ipc = installed; });
    expect(ipc?.unhandled()).toEqual([]);
    ipc?.dispose();
    vi.resetModules();
    const small = await measureQueue("row 20 position frame, 50-entry queue", SMALL_QUEUE, (installed) => { ipc = installed; });
    expect(ipc?.unhandled()).toEqual([]);

    // Only the progress follows the position; the queue and what is derived from it stay put.
    const reruns = {
      queue: 0,
      savedQueueEntries: 0,
      activeQueueItemIds: 0,
      currentSource: 0,
      loadedTitle: 0,
      progressValue: RERUN_FRAMES,
      sourceQueueSnoozedItemIds: 0,
      savedQueueSkippedCount: 0,
    };
    expect(large).toEqual({ queueVisits: 0, snoozeClockReads: 0, reruns });
    expect(small).toEqual(large);
  });
});
