import type { ChatPersonalNotice } from "$lib/api/chat/notices";
import type { ChatChangeKey } from "./background-reads";
import { fitTargetTitle, type ChatNotificationText } from "./delivery";
import { getChatQuietStatus, type ChatQuietStatus } from "./quiet-status.svelte";

/** How many delivered or dismissed notice ids the coordinator remembers, oldest forgotten first. */
const MAX_REMEMBERED_NOTICES = 500;

/** What the main window supplies to the personal notice coordinator. */
export interface PersonalNoticeCoordinatorOptions {
  /**
   * Reads the recent unread notices of the current vault, newest first. `changeKey` names the native change notice
   * that asked for the read, when one did, so a shared reader can give every reader of that change one read.
   */
  list(changeKey: ChatChangeKey | null): Promise<ChatPersonalNotice[]>;
  /** Whether the person is looking at the place the notice is in now, so it needs no notification. */
  isVisible(notice: ChatPersonalNotice): boolean;
  /** Whether these notifications are on, or `null` while the Chat settings are not read, which holds them. */
  enabled(): boolean | null;
  /**
   * Delivers the notices one notification shows, newest first: those that just arrived and the still unread ones of
   * the notification before, which the new one replaces where the system allows it.
   */
  deliver(notices: ChatPersonalNotice[]): void;
  /** The quiet status to read; the window's shared one by default. */
  quietStatus?: ChatQuietStatus;
}

/** Turns personal notice reads into notifications for messages that arrived since the last read. */
export interface PersonalNoticeCoordinator {
  /**
   * Reads the notices again; the first read after {@link reset} is a silent baseline.
   *
   * @param changeKey The native change notice that asked for the read, when one did.
   */
  refresh(changeKey?: ChatChangeKey | null): void;
  /** Delivers notices held for quiet or unknown settings once both allow it, without reading again. */
  reevaluate(): void;
  /** Makes the next read a silent baseline, as after a vault switch. */
  reset(): void;
  dispose(): void;
}

/**
 * Creates the coordinator that notifies the person of mentions and direct messages. A notice is announced once:
 * when it is delivered, when the person already sees its place, or when the notifications are off. Each
 * notification also carries the still unread notices of the one before, since it replaces that one. While quiet or
 * while the settings are unknown, new notices are held and delivered together once both allow it, as long as they are
 * still unread. Overlapping reads are shared by the `list` the window passes, and a list older than one already processed is dropped.
 *
 * @param options The read, visibility, preference, and delivery of the main window.
 */
export function createPersonalNoticeCoordinator(options: PersonalNoticeCoordinatorOptions): PersonalNoticeCoordinator {
  const quietStatus = options.quietStatus ?? getChatQuietStatus();
  let disposed = false;
  let generation = 0;
  /** Ids already announced, or `null` until the baseline read of this vault. */
  let seen: Set<string> | null = null;
  let held: ChatPersonalNotice[] = [];
  /** Ids the latest notification showed, carried into the next one while they stay unread and out of sight. */
  let onScreen = new Set<string>();
  /** Counts reads asked for, so a list older than one already processed is dropped. */
  let requested = 0;
  let processedRequest = 0;
  let processedList: readonly ChatPersonalNotice[] | null = null;
  // Held notices are read again when quiet ends, so one read elsewhere meanwhile does not notify.
  const releaseQuiet = quietStatus.use(() => {
    if (held.length > 0) read();
  });

  function remember(ids: readonly string[]): void {
    if (!seen) return;
    for (const id of ids) {
      seen.delete(id);
      seen.add(id);
    }
    for (const id of seen) {
      if (seen.size <= MAX_REMEMBERED_NOTICES) break;
      seen.delete(id);
    }
  }

  function process(notices: readonly ChatPersonalNotice[]): void {
    if (disposed || !seen) return;
    const known = seen;
    const fresh = notices.filter((notice) => !known.has(notice.itemId));
    const visible = fresh.filter((notice) => options.isVisible(notice));
    remember(visible.map((notice) => notice.itemId));
    const waiting = fresh.filter((notice) => !visible.includes(notice));
    const enabled = options.enabled();
    if (enabled === false) {
      remember(waiting.map((notice) => notice.itemId));
      held = [];
      return;
    }
    if (enabled === null || (quietStatus.state?.quiet ?? true)) {
      held = waiting;
      return;
    }
    held = [];
    remember(waiting.map((notice) => notice.itemId));
    if (waiting.length === 0) return;
    const arrived = new Set(waiting.map((notice) => notice.itemId));
    const shown = notices.filter((notice) =>
      arrived.has(notice.itemId) || (onScreen.has(notice.itemId) && !options.isVisible(notice))
    );
    onScreen = new Set(shown.map((notice) => notice.itemId));
    options.deliver(shown);
  }

  function read(changeKey: ChatChangeKey | null = null): void {
    if (disposed) return;
    const readGeneration = generation;
    const request = ++requested;
    options.list(changeKey)
      .then((notices) => {
        if (disposed || readGeneration !== generation || request < processedRequest) return;
        // Requests that shared one read get the same list; it is processed once.
        if (notices === processedList) return;
        processedRequest = request;
        processedList = notices;
        if (!seen) {
          seen = new Set();
          remember(notices.map((notice) => notice.itemId));
          return;
        }
        process(notices);
      })
      .catch((error: unknown) => {
        console.error("[chat notices] read failed:", error);
      });
  }

  return {
    refresh(changeKey = null) {
      read(changeKey);
    },
    reevaluate() {
      process(held);
    },
    reset() {
      generation += 1;
      seen = null;
      held = [];
      onScreen = new Set();
      processedList = null;
    },
    dispose() {
      disposed = true;
      releaseQuiet();
    },
  };
}

/** Catalog text the notice notification builder needs, injected so it stays pure. */
export interface PersonalNoticeLabels {
  mentionTitle(author: string, channel: string): string;
  directTitle(author: string): string;
  /** The body when the device keeps message content out of notifications. */
  messageBody: string;
  messagesTitle(count: number): string;
  messagesBody(people: string): string;
  unknownAuthor: string;
  list(values: string[]): string;
  openMessage: string;
}

/**
 * Builds one notification for notices that arrived together. A single notice names its author and, for a mention,
 * its channel; several are counted and name their authors. Either opens the newest message. The message text shows
 * only when the device allows content in notifications. Returns `null` when no notice can be opened.
 *
 * @param notices Notices that arrived together, newest first.
 * @param includeContent The device preference that allows message previews in notification text.
 * @param labels Localized catalog text.
 */
export function personalNoticeText(
  notices: readonly ChatPersonalNotice[],
  includeContent: boolean,
  labels: PersonalNoticeLabels,
): ChatNotificationText | null {
  const openable = notices.filter((notice) => notice.projectId !== null);
  const newest = openable[0];
  if (!newest?.projectId) return null;
  const author = (notice: ChatPersonalNotice) => notice.authorName ?? labels.unknownAuthor;
  const target: ChatNotificationText["target"] = {
    kind: "message",
    projectId: newest.projectId,
    conversationId: newest.conversationId,
    channelId: newest.channelId,
    replyThreadId: newest.channelId === null ? null : newest.replyThreadId,
    itemId: newest.itemId,
    title: newest.channelId === null ? fitTargetTitle(author(newest)) : null,
  };
  if (openable.length === 1) {
    const title = newest.kind === "mention" && newest.channelName !== null
      ? labels.mentionTitle(author(newest), newest.channelName)
      : labels.directTitle(author(newest));
    const preview = newest.preview.trim();
    return {
      title,
      body: includeContent && preview ? preview : labels.messageBody,
      openLabel: labels.openMessage,
      target,
    };
  }
  const people = [...new Set(openable.map(author))];
  return {
    title: labels.messagesTitle(openable.length),
    body: labels.messagesBody(labels.list(people)),
    openLabel: labels.openMessage,
    target,
  };
}
