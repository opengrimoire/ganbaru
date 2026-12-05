import {
  getSyncStatus,
  listenSyncStatus,
  OFF_SYNC_STATUS,
  setSyncPaused,
  syncNow,
  type SyncState,
  type SyncStatusView,
} from "$lib/api/sync";
import { createPassWaiters } from "$lib/sync/pass-waiter";
import { createSettledSyncStatus } from "$lib/sync/settled-status";
import { onActiveVaultIdentityChange } from "$lib/vault/active-vault";

let status = $state<SyncStatusView>(OFF_SYNC_STATUS);
/** The latest native status, before the presentation delay. */
let latest: SyncStatusView = OFF_SYNC_STATUS;
const passWaiters = createPassWaiters();
let loaded = $state(false);
const settled = createSettledSyncStatus((next) => {
  status = next;
  loaded = true;
});

/** Shows a native status, holding back the start of a pass until it outlasts a short delay. */
function receive(next: SyncStatusView): void {
  latest = next;
  passWaiters.observe(next.state);
  settled.receive(next, loaded ? status : null);
}

let generation = 0;
/** Advances on every vault change and status event, so a read that started earlier never replaces either. */
let observed = 0;
let subscribers = 0;
let unlisten: (() => void) | null = null;

onActiveVaultIdentityChange(() => {
  generation += 1;
  observed += 1;
  settled.cancel();
  latest = OFF_SYNC_STATUS;
  passWaiters.settleAll("off");
  status = OFF_SYNC_STATUS;
  loaded = false;
  if (subscribers > 0) void refresh();
});

async function refresh(): Promise<void> {
  const expected = observed;
  try {
    const next = await getSyncStatus();
    if (expected !== observed) return;
    receive(next);
  } catch (cause: unknown) {
    console.warn("sync status could not be loaded", cause);
  }
}

async function startListening(): Promise<void> {
  const stop = await listenSyncStatus((next) => {
    observed += 1;
    receive(next);
  });
  if (subscribers === 0 || unlisten) {
    stop();
    return;
  }
  unlisten = stop;
}

/**
 * Keeps the sync status current while at least one caller is subscribed.
 *
 * @returns A function that ends this subscription.
 */
function subscribe(): () => void {
  subscribers += 1;
  if (subscribers === 1) {
    void startListening().catch((cause: unknown) => {
      console.warn("sync status events could not be observed", cause);
    });
    void refresh();
  }
  let active = true;
  return () => {
    if (!active) return;
    active = false;
    subscribers -= 1;
    if (subscribers > 0) return;
    unlisten?.();
    unlisten = null;
    settled.cancel();
  };
}

/** Sync service status for the active vault and the commands that change it. */
export function getSync() {
  return {
    get status(): SyncStatusView { return status; },
    get loaded(): boolean { return loaded; },
    subscribe,
    refresh,
    /**
     * Asks for a pass now.
     *
     * @returns The state the requested pass ended in.
     */
    async requestSync(): Promise<SyncState> {
      const ended = passWaiters.wait(() => latest.state);
      try {
        await syncNow();
      } catch (cause: unknown) {
        passWaiters.settleAll(latest.state);
        throw cause;
      }
      return ended;
    },
    async setPaused(paused: boolean): Promise<void> {
      const expected = generation;
      await setSyncPaused(paused);
      if (expected === generation) await refresh();
    },
  };
}
