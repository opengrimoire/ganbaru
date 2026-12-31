import type { ChatQuietState } from "$lib/chat/notifications/gate";
import { readEnum, readIdentifier, readNullable, readRecord, readString } from "$lib/utils/readers";
import type { Translate } from "$lib/i18n/translator.svelte";
import type { AnnouncedSource } from "./announced";
import type { NotificationItem } from "./model";

/** How long new rows wait before they are announced, so a burst, such as one sync, becomes one notification. */
export const LIST_ANNOUNCE_COALESCE_MS = 3_000;

/** The sources about another person, which follow the invitation notification switches. */
const PEOPLE_SOURCES: ReadonlySet<string> = new Set<AnnouncedSource>(["approval", "transfer", "contactRequest"]);
/** The sources about sync, recovery, and backups, which follow the sync notification switch. */
const SYNC_SOURCES: ReadonlySet<string> = new Set<AnnouncedSource>(["conflict", "authority", "backup"]);

/** Where a list notification leads, as `show_list_notification` takes it and `list-notification-open` returns it. */
export type ListNotificationTarget =
  | { kind: "list" }
  | { kind: "invitations"; invitationId: string | null }
  | { kind: "contacts" }
  | { kind: "appUpdate" }
  | { kind: "settings"; section: "data" | "about" | "agents" };

/** The localized text and target of one list notification. */
export interface ListNotificationText {
  title: string;
  body: string;
  openLabel: string;
  target: ListNotificationTarget;
  /** The row the notification shows, which opening it marks as read; `null` for a summary of several rows. */
  rowKey: string | null;
}

/** The parts of the person's choices that shape list notifications. */
export interface ListNotificationChoices {
  /** Whether rows about another person notify at all. */
  peopleEnabled: boolean;
  /** Whether a notification about another person may name them and their item. */
  includeContent: boolean;
  /** Whether app updates notify, the update notifications switch. */
  appUpdatesEnabled: boolean;
  /** Whether an agent that cannot work notifies, the Chat switch for failures. */
  agentFailuresEnabled: boolean;
  /** Whether sync, recovery, and backup rows notify. */
  syncEnabled: boolean;
}

/** The rows to announce under `choices`: rows about another person, an agent, sync, and app updates only while their switch is on. */
export function announcedRows(items: readonly NotificationItem[], choices: ListNotificationChoices): NotificationItem[] {
  return items.filter((item) => {
    if (PEOPLE_SOURCES.has(item.source)) return choices.peopleEnabled;
    if (item.source === "agentModel") return choices.agentFailuresEnabled;
    if (item.source === "appUpdate") return choices.appUpdatesEnabled;
    if (SYNC_SOURCES.has(item.source)) return choices.syncEnabled;
    return true;
  });
}

function targetOf(item: NotificationItem): ListNotificationTarget {
  const target = item.target;
  switch (target.kind) {
    case "invitations":
    case "contacts":
    case "appUpdate":
    case "settings":
      return target;
    default:
      return { kind: "list" };
  }
}

/**
 * Splits rows announced together into notifications: an app update gets its own, since opening it installs the
 * update and a newer version takes its place; the other rows share one.
 */
export function announcementGroups(items: readonly NotificationItem[]): NotificationItem[][] {
  const updates = items.filter((item) => item.source === "appUpdate");
  const others = items.filter((item) => item.source !== "appUpdate");
  return [others, updates].filter((group) => group.length > 0);
}

/**
 * The text of the notification for `items`: one row's own title and detail, or a count that opens the list for
 * several. A row about another person names nobody unless `includeContent` allows it, so a lock screen never shows a
 * stranger's chosen name.
 *
 * @param t Translates catalog text.
 * @param items The rows to announce, at least one.
 * @param includeContent Whether rows about another person may name them.
 */
export function listNotificationText(
  t: Translate,
  items: readonly NotificationItem[],
  includeContent: boolean,
): ListNotificationText {
  const openLabel = t("notifications.system.open");
  const [only] = items;
  if (items.length !== 1 || only === undefined) {
    return { title: t("notifications.system.summary", items.length), body: "", openLabel, target: { kind: "list" }, rowKey: null };
  }
  if (PEOPLE_SOURCES.has(only.source) && !includeContent) {
    return { title: t("notifications.system.hidden"), body: "", openLabel, target: targetOf(only), rowKey: only.key };
  }
  return { title: only.title, body: only.detail, openLabel, target: targetOf(only), rowKey: only.key };
}

/** What the announcer reads and calls, injected so tests drive the clock and the quiet state. */
export interface ListAnnouncerDependencies<Timer> {
  /** The quiet state, `null` while unknown, which holds delivery. */
  quietState(): ChatQuietState | null;
  /** Asks for a fresh quiet state; the caller calls `reevaluate` once it arrives. */
  refreshQuiet(): void;
  setTimer(callback: () => void, timeoutMs: number): Timer;
  clearTimer(timer: Timer): void;
  /** Shows the notification for the rows that waited. */
  deliver(items: readonly NotificationItem[]): void;
}

/** Holds new rows until a short burst ends and the device is not quiet, then hands them over together. */
export interface ListAnnouncer {
  push(items: readonly NotificationItem[]): void;
  /** Delivers what waited, if the burst ended and the device is no longer quiet. */
  reevaluate(): void;
  /** Drops what waited, for another vault. */
  reset(): void;
}

/**
 * Creates the announcer of the main window's list notifications. Rows wait {@link LIST_ANNOUNCE_COALESCE_MS} after
 * the first of a burst, and while a Focus phase, a quiet period, or an unknown quiet state holds them; held rows are
 * delivered together once that ends.
 */
export function createListAnnouncer<Timer>(dependencies: ListAnnouncerDependencies<Timer>): ListAnnouncer {
  let pending: NotificationItem[] = [];
  let timer: Timer | null = null;

  function flush(): void {
    if (timer !== null || pending.length === 0) return;
    const quiet = dependencies.quietState();
    if (quiet === null || quiet.quiet) return;
    const items = pending;
    pending = [];
    dependencies.deliver(items);
  }

  return {
    push(items) {
      if (items.length === 0) return;
      pending = [...pending.filter((item) => !items.some((next) => next.key === item.key)), ...items];
      dependencies.refreshQuiet();
      if (timer !== null) return;
      timer = dependencies.setTimer(() => {
        timer = null;
        flush();
      }, LIST_ANNOUNCE_COALESCE_MS);
    },
    reevaluate: flush,
    reset() {
      if (timer !== null) dependencies.clearTimer(timer);
      timer = null;
      pending = [];
    },
  };
}

/** The window event a list notification emits when it is opened. */
export const LIST_NOTIFICATION_OPEN_EVENT = "list-notification-open";

const LIST_TARGET_KINDS = ["list", "invitations", "contacts", "appUpdate", "settings"] as const;
const SETTINGS_SECTIONS = ["data", "about", "agents"] as const;

/**
 * Validates the target a list notification names.
 * @param value The untrusted target.
 * @param value The untrusted event payload.
 * @throws When the payload is not a list notification target.
 */
export function parseListNotificationTarget(value: unknown, label = "List notification target"): ListNotificationTarget {
  const record = readRecord(value, label);
  const kind = readEnum(record.kind, LIST_TARGET_KINDS, `${label}.kind`);
  switch (kind) {
    case "list":
    case "contacts":
    case "appUpdate":
      return { kind };
    case "invitations":
      return {
        kind,
        invitationId: readNullable(record.invitationId, `${label}.invitationId`, readIdentifier),
      };
    case "settings":
      return { kind, section: readEnum(record.section, SETTINGS_SECTIONS, `${label}.section`) };
  }
}

/** What opening a list notification carries: where to go, and the row it showed, `null` for a summary. */
export interface ListNotificationOpen {
  target: ListNotificationTarget;
  rowKey: string | null;
}

/**
 * Validates the payload of `list-notification-open`.
 *
 * @param value The untrusted event payload.
 * @throws When the payload is not an opened list notification.
 */
export function parseListNotificationOpen(value: unknown, label = "List notification open"): ListNotificationOpen {
  const record = readRecord(value, label);
  return {
    target: parseListNotificationTarget(record.target, `${label}.target`),
    rowKey: readNullable(record.rowKey, `${label}.rowKey`, readString),
  };
}

/**
 * The rows of `held` that are still listed and unread, in their current form, so rows held through a quiet period
 * are not shown once they were read or resolved.
 *
 * @param held The rows that waited.
 * @param listed Every row listed now.
 * @param isUnread Whether the person has not read a row yet.
 */
export function stillUnreadRows(
  held: readonly NotificationItem[],
  listed: readonly NotificationItem[],
  isUnread: (item: NotificationItem) => boolean,
): NotificationItem[] {
  const current = new Map(listed.map((item) => [item.key, item]));
  return held.flatMap((item) => {
    const now = current.get(item.key);
    return now !== undefined && isUnread(now) ? [now] : [];
  });
}
