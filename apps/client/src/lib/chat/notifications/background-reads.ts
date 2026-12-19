import * as chatApi from "$lib/api/chat";
import { listChatPersonalNotices, type ChatPersonalNotice } from "$lib/api/chat/notices";
import type { ChatReviewQueueRead } from "$lib/chat/contracts";
import { activeVaultIdentity } from "$lib/vault/active-vault";

/** The least time between the starts of two reads of one background Chat list, so a burst costs two reads. */
export const CHAT_BACKGROUND_READ_INTERVAL_MS = 250;

/** Names one native Chat change notice, so every reader it reaches shares one read. */
export type ChatChangeKey = string;

/** The key of a native Chat change notice: its thread and the newest event sequence it covers. */
export function chatChangeKey(notification: { threadId: string; sequence: number }): ChatChangeKey {
  return `${notification.threadId}:${notification.sequence}`;
}

/** A reader in the window that hears each native change notice once. */
export type ChatListReader = "chat-store" | "desktop-notifications" | "notice-notifications";

/**
 * One reader's request for a read after a change notice. Writes that change rows without a thread event repeat the
 * key of the notice before them, so a reader that already took a read for a key gets a newer read for it.
 */
export interface ChatReadClaim {
  change: ChatChangeKey;
  reader: ChatListReader;
}

/** The claim of `reader` for the notice `change`, or `null` when no notice asked for the read. */
export function chatReadClaim(change: ChatChangeKey | null, reader: ChatListReader): ChatReadClaim | null {
  return change === null ? null : { change, reader };
}

/** The change keys a read covers, with the readers that took the read for each. */
type ClaimedChanges = Map<ChatChangeKey, Set<ChatListReader>>;

function claimedChanges(claim: ChatReadClaim | null): ClaimedChanges {
  const changes: ClaimedChanges = new Map();
  if (claim) changes.set(claim.change, new Set([claim.reader]));
  return changes;
}

function addClaim(changes: ClaimedChanges, claim: ChatReadClaim): void {
  const readers = changes.get(claim.change);
  if (readers) readers.add(claim.reader);
  else changes.set(claim.change, new Set([claim.reader]));
}

/** Timers a {@link CoalescedRead} schedules its trailing read with; tests pass fake ones. */
export interface CoalescedReadClock {
  now(): number;
  setTimer(callback: () => void, delayMs: number): void;
}

const SYSTEM_CLOCK: CoalescedReadClock = {
  now: () => Date.now(),
  setTimer: (callback, delayMs) => {
    setTimeout(callback, delayMs);
  },
};

interface StartedRead<T> {
  scope: string | null;
  startedAt: number;
  /** Change keys that arrived before the read started, which its result therefore covers. */
  changes: ClaimedChanges;
  result: Promise<T>;
  settled: boolean;
}

interface PendingRead<T> {
  changes: ClaimedChanges;
  result: Promise<T>;
}

/**
 * Shares the reads of one list among every reader in a window. A request for a change the latest read already
 * covers, because the change arrived before that read started, takes that read unless the same reader already took it
 * for that change, which means a later write repeated the key. Any other request starts a read at
 * once when the list is idle and the last read started at least the interval ago; otherwise it joins the one read
 * that waits to start after both. A burst of changes therefore costs a first read with no delay and one trailing read.
 * A read never covers a request made under another vault.
 */
export class CoalescedRead<T> {
  private latest: StartedRead<T> | null = null;
  private pending: PendingRead<T> | null = null;
  private readonly listeners = new Set<(value: T) => void>();

  /**
   * @param read Reads the list.
   * @param scope The vault the reads belong to; a read is never shared across a change of it.
   * @param intervalMs Least time between the starts of two reads.
   * @param clock Time source and timer.
   */
  constructor(
    private readonly read: () => Promise<T>,
    private readonly scope: () => string | null = activeVaultIdentity,
    private readonly intervalMs = CHAT_BACKGROUND_READ_INTERVAL_MS,
    private readonly clock: CoalescedReadClock = SYSTEM_CLOCK,
  ) {}

  /**
   * Returns a read whose result reflects every change committed before the request.
   *
   * @param claim The reader and change notice that asked for the read, when a notice did.
   */
  request(claim: ChatReadClaim | null = null): Promise<T> {
    const scope = this.scope();
    const latest = this.latest?.scope === scope ? this.latest : null;
    const covering = claim ? latest?.changes.get(claim.change) : undefined;
    if (latest && claim && covering && !covering.has(claim.reader)) {
      covering.add(claim.reader);
      return latest.result;
    }
    if (this.pending) {
      if (claim) addClaim(this.pending.changes, claim);
      return this.pending.result;
    }
    const changes = claimedChanges(claim);
    if (!latest || (latest.settled && this.clock.now() - latest.startedAt >= this.intervalMs)) {
      return this.start(changes);
    }
    return this.schedule(latest, changes);
  }

  /**
   * Calls `listener` with every list a read returns while its vault is still the active one, whoever requested it.
   *
   * @returns A function that stops the calls.
   */
  subscribe(listener: (value: T) => void): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  private start(changes: ClaimedChanges): Promise<T> {
    const started: StartedRead<T> = {
      scope: this.scope(),
      startedAt: this.clock.now(),
      changes,
      result: this.readNow(),
      settled: false,
    };
    started.result.then(
      (value) => {
        started.settled = true;
        if (started.scope !== this.scope()) return;
        for (const listener of this.listeners) listener(value);
      },
      () => {
        started.settled = true;
      },
    );
    this.latest = started;
    return started.result;
  }

  /** Starts the read in this task, turning a synchronous throw into a rejected read. */
  private readNow(): Promise<T> {
    try {
      return this.read();
    } catch (error: unknown) {
      return Promise.reject(error);
    }
  }

  private schedule(latest: StartedRead<T>, changes: ClaimedChanges): Promise<T> {
    let resolveResult!: (value: T) => void;
    let rejectResult!: (reason: unknown) => void;
    const result = new Promise<T>((resolve, reject) => {
      resolveResult = resolve;
      rejectResult = reject;
    });
    const pending: PendingRead<T> = { changes, result };
    this.pending = pending;
    const delayMs = Math.max(0, latest.startedAt + this.intervalMs - this.clock.now());
    const afterLatest = () => latest.result.then(() => undefined, () => undefined);
    this.clock.setTimer(() => {
      void afterLatest().then(() => {
        if (this.pending === pending) this.pending = null;
        this.start(pending.changes).then(resolveResult, rejectResult);
      });
    }, delayMs);
    return result;
  }
}

/** The window's shared read of the vault-wide review queue. */
export const chatReviewQueueReads = new CoalescedRead<ChatReviewQueueRead>(() => chatApi.listChatReviewQueue(null));

/** The window's shared read of the person's recent unread Chat notices. */
export const chatPersonalNoticeReads = new CoalescedRead<ChatPersonalNotice[]>(() => listChatPersonalNotices());
