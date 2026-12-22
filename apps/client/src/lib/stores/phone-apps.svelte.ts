import { listenSyncApplied } from "$lib/api/sync";
import {
  listMobileDistractionsApps,
  type MobileDistractionsAppCandidate,
} from "$lib/scheduling/mobile-distractions";
import {
  failAsyncRequest,
  idleAsyncResource,
  resolveAsyncRequest,
  startAsyncRequest,
  type AsyncResource,
} from "$lib/utils/async-resource";

/** The synced table that holds the app list of each phone. */
const PHONE_APPS_TABLE = "distractions_device_apps";

/**
 * The phone apps a rule or limit can name. The phone reads its own apps from Android, and every other device reads
 * the lists phones share, which change as sync applies them.
 */
export function createPhoneApps() {
  const shared = __GANBARU_BUILD_PLATFORM__ !== "android";
  /** The apps, or `null` until the first read; sync and the refresh button overlap, so only the newest settles. */
  let resource = $state.raw<AsyncResource<MobileDistractionsAppCandidate[] | null>>(idleAsyncResource(null));

  async function load(): Promise<void> {
    const started = startAsyncRequest(resource);
    resource = started.resource;
    try {
      const apps = await listMobileDistractionsApps();
      resource = resolveAsyncRequest(resource, started.token, apps);
    } catch (error) {
      console.warn("Failed to list phone apps", error);
      resource = failAsyncRequest(resource, started.token, String(error));
    }
  }

  return {
    get apps(): readonly MobileDistractionsAppCandidate[] {
      return resource.data ?? [];
    },
    /** Whether the first read is still running, so there is nothing to show yet. */
    get pending(): boolean {
      return resource.data === null && resource.status !== "failed";
    },
    get loading(): boolean {
      return resource.status === "loading";
    },
    get failed(): boolean {
      return resource.status === "failed";
    },
    /** Whether no phone has shared its apps, which only a finished read can tell. */
    get unavailable(): boolean {
      return shared && resource.data?.length === 0;
    },
    load,
    /** Reads the apps again for an error notice, and rejects when they still cannot be read. */
    async retry(): Promise<void> {
      await load();
      if (resource.status === "failed") throw new Error("Phone apps are unavailable");
    },
    /**
     * Follows the lists phones share until the returned function runs. The phone's own list is not followed, because
     * Android reads it only when a picker asks.
     */
    follow(): () => void {
      if (!shared) return () => {};
      let stopped = false;
      let stopListening = (): void => {};
      void listenSyncApplied((tables) => {
        if (!stopped && tables.includes(PHONE_APPS_TABLE)) void load();
      }).then((stop) => {
        if (stopped) stop();
        else stopListening = stop;
      }).catch((error: unknown) => console.warn("Phone apps could not listen for sync", error));
      void load();
      return () => {
        stopped = true;
        stopListening();
      };
    },
  };
}
