import {
  confirmSyncRecoveryKitSaved,
  discardSyncLateChange,
  forceSyncAnchor,
  getSyncAuthority,
  getSyncContests,
  getSyncRecoveryKitState,
  liftSyncQuarantine,
  listenSyncApplied,
  listenSyncStatus,
  listSyncLateChanges,
  listSyncOutbox,
  objectSyncContest,
  promoteSyncDevice,
  quarantineSyncDevice,
  regenerateSyncRecoveryKit,
  removeSyncDevice,
  resetSyncState,
  restoreSyncLateChange,
  resumeSyncRecords,
  rotateSyncRecoveryKit,
  takeSyncAnchor,
  useSyncRecoveryKit,
  yieldSyncContest,
  type SyncAuthorityView,
  type SyncContests,
  type SyncForceAnchorRequest,
  type SyncLateChange,
  type SyncOutboxEntry,
  type SyncPendingRecoveryKit,
  type SyncStatusView,
} from "$lib/api/sync";
import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
import { onActiveVaultIdentityChange } from "$lib/vault/active-vault";

/** Only desktops hold admin keys and recovery seeds, so only they ask for a pending kit. */
const KIT_CAPABLE = BUILD_PLATFORM_PROFILE.shell === "desktop";

let authority = $state<SyncAuthorityView | null>(null);
let contests = $state<SyncContests | null>(null);
let outbox = $state<SyncOutboxEntry[]>([]);
let lateChanges = $state<SyncLateChange[]>([]);
let lateTotal = $state(0);
let pendingKit = $state<SyncPendingRecoveryKit | null>(null);
let loadFailed = $state(false);
/** Whether a read of the active vault's state has finished, also when it failed or found no sync space. */
let settled = $state(false);
let generation = 0;
/** Number of the latest load; an earlier load that finishes after it is discarded. */
let latestLoad = 0;
let subscribers = 0;
let lastStatusKey: string | null = null;
let stopListening: (() => void) | null = null;

onActiveVaultIdentityChange(() => {
  generation += 1;
  authority = null;
  contests = null;
  outbox = [];
  lateChanges = [];
  lateTotal = 0;
  pendingKit = null;
  loadFailed = false;
  settled = false;
  lastStatusKey = null;
  if (subscribers > 0) void refresh();
});

/**
 * Reloads the authorization state, the contests, the outbox, the late changes, and, on an admin desktop, the
 * recovery kit that waits to be saved. A vault change or a later load discards its results.
 */
async function refresh(): Promise<void> {
  const expected = generation;
  const load = ++latestLoad;
  try {
    const [nextAuthority, nextContests, nextOutbox, nextLate] = await Promise.all([
      getSyncAuthority(),
      getSyncContests(),
      listSyncOutbox(),
      listSyncLateChanges(),
    ]);
    const nextKit = KIT_CAPABLE && nextAuthority?.ownIsAdmin ? (await getSyncRecoveryKitState()).pending : null;
    if (expected !== generation || load !== latestLoad) return;
    authority = nextAuthority;
    contests = nextContests;
    outbox = nextOutbox;
    lateChanges = nextLate.changes;
    lateTotal = nextLate.total;
    pendingKit = nextKit;
    loadFailed = false;
    settled = true;
  } catch (cause: unknown) {
    if (expected !== generation || load !== latestLoad) return;
    console.warn("sync authority state could not be loaded", cause);
    loadFailed = true;
    settled = true;
  }
}

/** Identifies the status changes after which the authorization state can differ. */
function statusKey(status: SyncStatusView): string {
  return `${status.state}:${status.lastExchangeAtMs ?? "never"}:${status.unconfirmed}`;
}

function onStatus(status: SyncStatusView): void {
  const key = statusKey(status);
  if (key === lastStatusKey) return;
  lastStatusKey = key;
  void refresh();
}

async function startListening(): Promise<void> {
  const stops = await Promise.all([listenSyncStatus(onStatus), listenSyncApplied(() => void refresh())]);
  const stop = () => {
    for (const stopOne of stops) stopOne();
  };
  if (subscribers === 0 || stopListening) {
    stop();
    return;
  }
  stopListening = stop;
}

/**
 * Keeps the authorization state current while at least one caller is subscribed.
 *
 * @returns A function that ends this subscription.
 */
function subscribe(): () => void {
  subscribers += 1;
  if (subscribers === 1) {
    void startListening().catch((cause: unknown) => {
      console.warn("sync authority events could not be observed", cause);
    });
    void refresh();
  }
  let active = true;
  return () => {
    if (!active) return;
    active = false;
    subscribers -= 1;
    if (subscribers > 0) return;
    stopListening?.();
    stopListening = null;
    lastStatusKey = null;
  };
}

/** Runs `action` and reloads the state afterwards, unless the vault changed meanwhile. */
async function thenRefresh<T>(action: () => Promise<T>): Promise<T> {
  const expected = generation;
  try {
    return await action();
  } finally {
    if (expected === generation) await refresh();
  }
}

function lateTarget(change: SyncLateChange) {
  return { removalRevision: change.removalRevision, table: change.table, rowKey: change.rowKey };
}

/** Authorization state of the active vault's sync space and the commands that change it. */
export function getSyncAuthorityState() {
  return {
    get authority(): SyncAuthorityView | null { return authority; },
    /** Open handover contests and the record store's storage state. */
    get contests(): SyncContests | null { return contests; },
    get outbox(): SyncOutboxEntry[] { return outbox; },
    get lateChanges(): SyncLateChange[] { return lateChanges; },
    /** Every late change waiting for a decision, including those past the listed bound. */
    get lateTotal(): number { return lateTotal; },
    get pendingKit(): SyncPendingRecoveryKit | null { return pendingKit; },
    get loadFailed(): boolean { return loadFailed; },
    /** Whether a first read finished, with or without a result. */
    get settled(): boolean { return settled; },
    subscribe,
    refresh,
    removeDevice: (deviceId: string) => thenRefresh(() => removeSyncDevice(deviceId)),
    quarantineDevice: (deviceId: string) => thenRefresh(() => quarantineSyncDevice(deviceId)),
    liftQuarantine: (deviceId: string) => thenRefresh(() => liftSyncQuarantine(deviceId)),
    promoteDevice: (deviceId: string) => thenRefresh(() => promoteSyncDevice(deviceId)),
    takeAnchor: () => thenRefresh(takeSyncAnchor),
    forceAnchor: (request: SyncForceAnchorRequest) => thenRefresh(() => forceSyncAnchor(request)),
    restoreLateChange: (change: SyncLateChange) => thenRefresh(() => restoreSyncLateChange(lateTarget(change))),
    discardLateChange: (change: SyncLateChange) => thenRefresh(() => discardSyncLateChange(lateTarget(change))),
    regenerateKit: () => thenRefresh(regenerateSyncRecoveryKit),
    /** Replaces the printed kit with a new one its current code signs. */
    rotateKit: (code: string) => thenRefresh(() => rotateSyncRecoveryKit(code)),
    /** Confirms the waiting kit was saved with the last group of its code; false when it does not match. */
    confirmKitSaved: (lastGroup: string) => thenRefresh(() => confirmSyncRecoveryKitSaved(lastGroup)),
    useKit: (code: string) => thenRefresh(() => useSyncRecoveryKit(code)),
    resetSyncState: () => thenRefresh(resetSyncState),
    /** Yields a contest to `handover`, or withdraws this device's objection against it. */
    yieldContest: (handover: string) => thenRefresh(() => yieldSyncContest(handover)),
    objectContest: (handover: string) => thenRefresh(() => objectSyncContest(handover)),
    /** Resumes the record exchange after its storage backstop stopped it. */
    resumeRecords: () => thenRefresh(resumeSyncRecords),
  };
}
