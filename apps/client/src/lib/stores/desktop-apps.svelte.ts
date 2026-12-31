import { listDistractionsDesktopApps, type DistractionsDesktopAppCandidate } from "$lib/api/distractions";
import {
  failAsyncRequest,
  idleAsyncResource,
  resolveAsyncRequest,
  startAsyncRequest,
  type AsyncResource,
} from "$lib/utils/async-resource";

/** The apps installed on this computer that a rule or limit can name. A phone has none and reads nothing. */
export function createDesktopApps() {
  const supported = __GANBARU_BUILD_PLATFORM__ !== "android";
  let resource = $state.raw<AsyncResource<DistractionsDesktopAppCandidate[] | null>>(idleAsyncResource(null));

  async function load(): Promise<void> {
    if (!supported) return;
    const started = startAsyncRequest(resource);
    resource = started.resource;
    try {
      const apps = await listDistractionsDesktopApps();
      resource = resolveAsyncRequest(resource, started.token, apps);
    } catch (error) {
      console.warn("Failed to list desktop apps", error);
      resource = failAsyncRequest(resource, started.token, String(error));
    }
  }

  return {
    get supported(): boolean {
      return supported;
    },
    get apps(): readonly DistractionsDesktopAppCandidate[] {
      return resource.data ?? [];
    },
    /** Whether the first read is still running, so there is nothing to show yet. */
    get pending(): boolean {
      return supported && resource.data === null && resource.status !== "failed";
    },
    get failed(): boolean {
      return resource.status === "failed";
    },
    load,
    /** Reads the apps again for an error notice, and rejects when they still cannot be read. */
    async retry(): Promise<void> {
      await load();
      if (resource.status === "failed") throw new Error("Desktop apps are unavailable");
    },
  };
}
