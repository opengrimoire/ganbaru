import { untrack } from "svelte";
import { stillUnreadRows } from "$lib/notifications/announcer";
import { onCollaborationChanged } from "$lib/api/collaboration";
import { chatPersonalNoticeReads, chatReviewQueueReads } from "$lib/chat/notifications/background-reads";
import { listRecentNotesMentions } from "$lib/api/notes/collaboration";
import { listenSyncApplied } from "$lib/api/sync";
import { attentionSignals, type ChatAttentionSignal } from "$lib/chat/notifications/gate";
import { listChatAgents, readChatAgent } from "$lib/api/chat/coordination";
import { listenForProviderActivity, readChatSettings } from "$lib/api/chat/settings";
import { channelAgentModels, type ChannelAgentModels } from "$lib/chat/agents/agent-model";
import { chatAgentCompany } from "$lib/chat/agents/identity";
import { CHAT_SYNC_TABLES } from "$lib/chat/sync-presentation";
import { getLocalization } from "$lib/i18n/translator.svelte";
import { isNotesSyncTable } from "$lib/notes/sync-presentation";
import { availableAppUpdate, startAppUpdateChecks } from "$lib/notifications/device-updates";
import {
  agentModelItems,
  agentModelKey,
  appUpdateItems,
  assignmentItems,
  authorityItems,
  backupItems,
  conflictItems,
  contactRequestItems,
  invitationItems,
  isUnread,
  messageItems,
  noteMentionItems,
  orderNotifications,
  type NotificationItem,
  type NotificationSource,
} from "$lib/notifications/model";
import { PolledSource } from "$lib/notifications/polled-source.svelte";
import {
  firstSeenStorageKey,
  parseFirstSeen,
  recordFirstSeen,
  serializeFirstSeen,
  withFirstSeen,
  type FirstSeen,
} from "$lib/notifications/first-seen";
import { markRead, parseRead, pruneRead, readStorageKey, serializeRead } from "$lib/notifications/read-state";
import {
  announcedStorageKey,
  announcementPass,
  parseAnnounced,
  serializeAnnounced,
  type Announced,
} from "$lib/notifications/announced";
import { getContacts } from "$lib/stores/contacts.svelte";
import { getInvitations } from "$lib/stores/invitations.svelte";
import { getSync } from "$lib/stores/sync.svelte";
import { getSyncAuthorityState } from "$lib/stores/sync-authority.svelte";
import { syncPresentations } from "$lib/sync/presentations";
import { syncConflictLines } from "$lib/sync/status";
import { activeVaultIdentity, onActiveVaultIdentityChange } from "$lib/vault/active-vault";
import { getAutomaticBackupStatus } from "$lib/vault/automatic-backup";
import { listenForAutomaticBackupChanges } from "$lib/vault/automatic-backup-events";

/**
 * The notifications panel of the main window: what waits for this person or happened to them, gathered from the
 * features that own it. Nothing is stored except which rows were read on this device and when it first listed a row
 * without a time of its own, so a row leaves the panel when its feature resolves it. Reminders, Focus changes, and other repeated announcements stay out on purpose; see
 * `docs/features/notifications.md`.
 */

const { t } = getLocalization();
const invitations = getInvitations();
const contacts = getContacts();
const sync = getSync();
const authority = getSyncAuthorityState();

/** Reads which agents of the person's channels lost their model. */
async function readAgentModels(): Promise<ChannelAgentModels> {
  const [agents, archived, settings] = await Promise.all([listChatAgents(false), listChatAgents(true), readChatSettings()]);
  return channelAgentModels([...agents, ...archived], settings);
}

// The Chat lists read through the window's shared reads and also show what the Chat readers of a change read.
const notices = new PolledSource("Chat messages", () => chatPersonalNoticeReads.request());
const reviewQueue = new PolledSource(
  "agent work",
  async () => attentionSignals(await chatReviewQueueReads.request()).signals,
);
const mentions = new PolledSource("Notes mentions", listRecentNotesMentions);
const backup = new PolledSource("backup status", getAutomaticBackupStatus);
const agentModels = new PolledSource("agent models", readAgentModels);
const polled = [notices, reviewQueue, mentions, backup, agentModels] as const;

function readStored(): ReadonlySet<string> {
  const vaultId = activeVaultIdentity();
  if (vaultId === null) return parseRead(null);
  try {
    return parseRead(localStorage.getItem(readStorageKey(vaultId)));
  } catch (cause: unknown) {
    console.warn("[notifications] read marks could not be loaded", cause);
    return parseRead(null);
  }
}

/** When this device first listed each row without a time of its own, for the active vault. */
function firstSeenStored(): FirstSeen {
  const vaultId = activeVaultIdentity();
  if (vaultId === null) return parseFirstSeen(null);
  try {
    return parseFirstSeen(localStorage.getItem(firstSeenStorageKey(vaultId)));
  } catch (cause: unknown) {
    console.warn("[notifications] first-seen times could not be loaded", cause);
    return parseFirstSeen(null);
  }
}

/** Replaces the first-seen times and stores them for the active vault. */
function updateFirstSeen(next: FirstSeen): void {
  if (next === firstSeen) return;
  firstSeen = next;
  const vaultId = activeVaultIdentity();
  if (vaultId === null) return;
  try {
    localStorage.setItem(firstSeenStorageKey(vaultId), serializeFirstSeen(next));
  } catch (cause: unknown) {
    console.warn("[notifications] first-seen times could not be saved", cause);
  }
}

/** Which rows this device already announced with a desktop notification, for the active vault. */
function announcedStored(): Announced {
  const vaultId = activeVaultIdentity();
  if (vaultId === null) return parseAnnounced(null);
  try {
    return parseAnnounced(localStorage.getItem(announcedStorageKey(vaultId)));
  } catch (cause: unknown) {
    console.warn("[notifications] announced rows could not be loaded", cause);
    return parseAnnounced(null);
  }
}

/** Replaces the announced rows and stores them for the active vault. */
function updateAnnounced(next: Announced): void {
  if (next === announced) return;
  announced = next;
  const vaultId = activeVaultIdentity();
  if (vaultId === null) return;
  try {
    localStorage.setItem(announcedStorageKey(vaultId), serializeAnnounced(next));
  } catch (cause: unknown) {
    console.warn("[notifications] announced rows could not be saved", cause);
  }
}

let read = $state.raw<ReadonlySet<string>>(readStored());
let firstSeen = $state.raw<FirstSeen>(firstSeenStored());
/** Read without tracking, since only the announcement pass writes it. */
let announced: Announced = announcedStored();
/** Where new rows to announce go, while the main window announces. */
let announcer: NotificationsAnnouncer | null = null;
let stopRunning: (() => void) | null = null;

/** Replaces the read marks and stores them for the active vault. */
function updateRead(next: ReadonlySet<string>): void {
  if (next === read) return;
  read = next;
  const vaultId = activeVaultIdentity();
  if (vaultId === null) return;
  try {
    localStorage.setItem(readStorageKey(vaultId), serializeRead(next));
  } catch (cause: unknown) {
    console.warn("[notifications] read marks could not be saved", cause);
  }
}

/**
 * The avatar icon family of each agent the agent work rows name, read once per agent. A failed read keeps the
 * generic agent tile, which is why it stores null rather than retrying.
 */
let agentIcons = $state.raw<ReadonlyMap<string, string | null>>(new Map());
/** Agents being read, so a list that changes during a read asks for each one once. */
const agentIconReads = new Set<string>();
/** Bumped when the vault changes, so a read for the previous vault is dropped. */
let agentIconGeneration = 0;

/** Reads the avatar of every agent in `signals` that is not known or being read yet. */
function readAgentIcons(signals: readonly ChatAttentionSignal[]): void {
  const generation = agentIconGeneration;
  for (const agentId of new Set(signals.map((signal) => signal.agentParticipantId))) {
    if (agentIcons.has(agentId) || agentIconReads.has(agentId)) continue;
    agentIconReads.add(agentId);
    void readChatAgent(agentId).then(
      (agent) => chatAgentCompany(agentId, [agent], null)?.iconFamilyId ?? null,
      (cause: unknown) => {
        console.warn("[notifications] an agent's avatar could not be read", cause);
        return null;
      },
    ).then((iconFamilyId) => {
      agentIconReads.delete(agentId);
      if (generation !== agentIconGeneration) return;
      agentIcons = new Map([...agentIcons, [agentId, iconFamilyId]]);
    });
  }
}

/** Forgets the agent avatars, for another vault or to see a changed model. */
function forgetAgentIcons(): void {
  agentIconGeneration += 1;
  agentIconReads.clear();
  agentIcons = new Map();
}

/** Every real notification as its feature reports it, before rows without a time get the time they were first seen. */
const reported = $derived.by((): NotificationItem[] => {
  const inbox = invitations.data;
  return [
    ...(inbox === null ? [] : invitationItems(t, inbox, invitations.now)),
    ...contactRequestItems(t, contacts.receivedPending),
    ...assignmentItems(t, reviewQueue.value ?? [], (agentId) => agentIcons.get(agentId) ?? null),
    ...agentModelItems(t, agentModels.value?.withdrawn ?? []),
    ...messageItems(t, notices.value ?? []),
    ...noteMentionItems(t, mentions.value ?? []),
    ...conflictItems(t, syncConflictLines(t, syncPresentations, sync.status)),
    ...authorityItems(t, {
      kitPending: authority.pendingKit !== null,
      contests: authority.contests?.contests ?? [],
      lateChanges: authority.lateChanges,
      lateTotal: authority.lateTotal,
    }),
    ...backupItems(t, backup.value?.failure ?? null),
    ...appUpdateItems(t, availableAppUpdate()),
  ];
});
const listed = $derived(withFirstSeen(reported, firstSeen));

/** What was read here, plus what was seen in the invitations inbox, which reads the same items. */
const effectiveRead = $derived.by((): ReadonlySet<string> => {
  const seen = listed.flatMap((item) => item.keys.filter((key) => invitations.isSeen(key)));
  return seen.length === 0 ? read : new Set([...read, ...seen]);
});
/** The localStorage key of the device choice to list read notifications too. */
const SHOW_READ_STORAGE_KEY = "ganbaru:notifications-show-read";

function showReadStored(): boolean {
  try {
    return localStorage.getItem(SHOW_READ_STORAGE_KEY) !== "false";
  } catch (cause: unknown) {
    console.warn("[notifications] the read rows choice could not be loaded", cause);
    return true;
  }
}

let showRead = $state(showReadStored());

/** Lists read notifications too, or only unread ones, and remembers the choice on this device. */
function setShowRead(next: boolean): void {
  showRead = next;
  try {
    localStorage.setItem(SHOW_READ_STORAGE_KEY, String(next));
  } catch (cause: unknown) {
    console.warn("[notifications] the read rows choice could not be saved", cause);
  }
}

const items = $derived(orderNotifications(listed, effectiveRead));
const shown = $derived(showRead ? items : items.filter((item) => isUnread(item, effectiveRead)));
const unread = $derived(listed.filter((item) => isUnread(item, effectiveRead)).length);

/** The sources whose list is complete, so a read mark they no longer list can be forgotten. */
const readySources = $derived.by((): ReadonlySet<NotificationSource> => {
  const ready = new Set<NotificationSource>();
  if (invitations.data !== null) ready.add("invitation").add("approval").add("transfer");
  if (contacts.loaded) ready.add("contactRequest");
  if (reviewQueue.phase === "ready") ready.add("assignment");
  if (agentModels.phase === "ready") ready.add("agentModel");
  if (notices.phase === "ready") ready.add("message");
  if (mentions.phase === "ready") ready.add("note");
  if (backup.phase === "ready") ready.add("backup");
  // The status reads as off with no conflicts until the sync service answers.
  if (sync.loaded && sync.status.state === "idle") ready.add("conflict");
  if (authority.authority !== null && !authority.loadFailed) ready.add("authority");
  // Without a finished check there is no version to compare the old marks with.
  if (availableAppUpdate() !== null) ready.add("appUpdate");
  return ready;
});

/** Keys of rows a ready source cannot judge now, so a provider that is signed out for a while announces nothing twice. */
const heldKeys = $derived<ReadonlySet<string>>(new Set((agentModels.value?.undecided ?? []).map(agentModelKey)));

const inboxLoadFailed = $derived(invitations.failure !== null && invitations.failure.action === null);
const contactsLoadFailed = $derived(!contacts.loaded && contacts.error !== null);
const failed = $derived(
  polled.some((source) => source.phase === "failed") || inboxLoadFailed || contactsLoadFailed,
);
const loading = $derived(
  polled.some((source) => source.value === null && source.phase === "loading")
  || invitations.state.phase === "loading"
  || (!contacts.loaded && contacts.loading),
);

/** Reads the lists that have no change signal of their own again. */
function refresh(): void {
  if (activeVaultIdentity() === null) return;
  for (const source of polled) void source.refresh();
  void contacts.refresh();
}

/** Reads the Chat lists again after a Chat change. */
function refreshChat(): void {
  if (stopRunning === null || activeVaultIdentity() === null) return;
  void notices.refresh();
  void reviewQueue.refresh();
}

/** Runs every read that failed again. */
function retry(): void {
  for (const source of polled) if (source.phase === "failed") void source.refresh();
  if (inboxLoadFailed) invitations.retry();
  if (contactsLoadFailed) void contacts.refresh();
}

/** Keeps the result of a listener that may resolve after the store stopped. */
function keepListener(stops: (() => void)[], label: string, listener: Promise<() => void>, stopped: () => boolean): void {
  listener.then(
    (stop) => {
      if (stopped()) stop();
      else stops.push(stop);
    },
    (cause: unknown) => console.warn(`[notifications] ${label} could not be observed`, cause),
  );
}

/**
 * Starts gathering notifications; calling it again while it runs changes nothing. Only the main window runs it.
 *
 * @returns A function that stops it.
 */
function start(): () => void {
  if (stopRunning !== null) return stopRunning;
  let stopped = false;
  const stops: (() => void)[] = [
    sync.subscribe(),
    startAppUpdateChecks(),
    chatPersonalNoticeReads.subscribe((value) => notices.observe(value)),
    chatReviewQueueReads.subscribe((value) => reviewQueue.observe(attentionSignals(value).signals)),
  ];
  const isStopped = () => stopped;

  invitations.start();
  keepListener(stops, "applied sync changes", listenSyncApplied((tables) => {
    if (tables.some((table) => CHAT_SYNC_TABLES.includes(table))) refreshChat();
    if (tables.some(isNotesSyncTable)) void mentions.refresh();
  }), isStopped);
  keepListener(stops, "automatic backups", listenForAutomaticBackupChanges(() => void backup.refresh()), isStopped);
  // A probe refreshes a provider's catalog and ends with this event.
  keepListener(stops, "provider activity", listenForProviderActivity(() => void agentModels.refresh()), isStopped);
  // Loading also starts the store's own listener for contact changes that sync applies.
  void contacts.ensureLoaded();
  // A contact request from another person arrives with no sync change.
  keepListener(stops, "contact requests", onCollaborationChanged(() => void contacts.refresh()), isStopped);

  const refreshWhenVisible = () => {
    if (document.visibilityState === "visible") refresh();
  };
  document.addEventListener("visibilitychange", refreshWhenVisible);
  stops.push(() => document.removeEventListener("visibilitychange", refreshWhenVisible));

  stops.push(onActiveVaultIdentityChange(() => {
    for (const source of polled) source.reset();
    forgetAgentIcons();
    announced = announcedStored();
    announcer?.reset();
    read = readStored();
    firstSeen = firstSeenStored();
    refresh();
  }));

  stops.push($effect.root(() => {
    // A vault that never synced has no contests, late changes, or kit to ask about.
    const syncing = $derived(sync.status.state !== "off");
    $effect(() => (syncing ? authority.subscribe() : undefined));
    $effect(() => {
      updateRead(pruneRead(read, new Set([...listed.flatMap((item) => item.keys), ...heldKeys]), readySources));
    });
    $effect(() => readAgentIcons(reviewQueue.value ?? []));
    $effect(() => {
      updateFirstSeen(recordFirstSeen(firstSeen, reported, readySources, Date.now(), heldKeys));
    });
  }));

  stopRunning = () => {
    stopped = true;
    stopRunning = null;
    for (const stop of stops) stop();
  };
  read = readStored();
  firstSeen = firstSeenStored();
  refresh();
  return stopRunning;
}

/** Receives the rows a desktop notification should announce, and forgets what waited when the vault changes. */
export interface NotificationsAnnouncer {
  announce(items: readonly NotificationItem[]): void;
  reset(): void;
}

/**
 * Hands each new unread row of the sources without a notification of their own to `target`, once per device, while
 * the store runs. Only the desktop main window calls it.
 *
 * @returns A function that stops announcing.
 */
function startAnnouncing(target: NotificationsAnnouncer): () => void {
  announcer = target;
  announced = announcedStored();
  const stopEffects = $effect.root(() => {
    $effect(() => {
      const pass = announcementPass(
        announced,
        reported,
        readySources,
        (item) => isUnread(item, effectiveRead),
        heldKeys,
      );
      untrack(() => {
        updateAnnounced(pass.announced);
        if (pass.announce.length > 0) announcer?.announce(pass.announce);
      });
    });
  });
  return () => {
    stopEffects();
    if (announcer === target) announcer = null;
    target.reset();
  };
}

/** The rows of `items` that are still listed and unread, so rows held through a quiet period are not shown stale. */
function stillUnread(items: readonly NotificationItem[]): NotificationItem[] {
  return stillUnreadRows(items, reported, (item) => isUnread(item, effectiveRead));
}

/** The notifications of the active vault and what marks them as read. */
export function getNotifications() {
  return {
    /** The rows to show, unread first and then newest first; read rows only while they are shown. */
    get items(): readonly NotificationItem[] { return shown; },
    /** Whether read rows are listed too. */
    get showRead(): boolean { return showRead; },
    setShowRead,
    get unread(): number { return unread; },
    /** Whether a first list is still loading. */
    get loading(): boolean { return loading; },
    /** Whether some list could not load; the rows of the others still show. */
    get failed(): boolean { return failed; },
    isUnread(item: NotificationItem): boolean { return isUnread(item, effectiveRead); },
    markRead(item: NotificationItem): void { updateRead(markRead(read, item.keys)); },
    /**
     * Marks the Notes mention rows of a page as read, for a page on screen. Reads the rows, so an effect calling it
     * also reads mentions that arrive while the page shows. Only the window that keeps the list marks them.
     */
    markNotesPageSeen(pageId: string): void {
      const keys = listed.flatMap((item) => item.target.kind === "notes" && item.target.pageId === pageId ? item.keys : []);
      if (stopRunning !== null && keys.length > 0) untrack(() => updateRead(markRead(read, keys)));
    },
    /** Marks the row of an agent assignment read, for its Chat notification opened outside the list. */
    markAssignmentRead(assignmentId: string): void {
      const keys = listed.flatMap((item) => item.target.kind === "chat"
        && item.target.target.kind === "assignment"
        && item.target.target.assignmentId === assignmentId ? item.keys : []);
      if (keys.length > 0) updateRead(markRead(read, keys));
    },
    /** Marks the listed row with this key as read, for a notification opened outside the list. */
    markReadByKey(key: string): void {
      const item = listed.find((candidate) => candidate.key === key);
      if (item) updateRead(markRead(read, item.keys));
    },
    readAll(): void { updateRead(markRead(read, listed.flatMap((item) => item.keys))); },
    start,
    startAnnouncing,
    stillUnread,
    refresh,
    refreshChat,
    retry,
  };
}
