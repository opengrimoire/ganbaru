import { listenSyncCollaboration } from "$lib/api/sync";

/** Emitted by Rust with no payload whenever collaboration records, received invitations, or contacts change. */
export const COLLABORATION_CHANGED_EVENT = "collaboration://changed";

const handlers = new Set<() => void>();
let notices: Promise<(() => void) | null> | null = null;

function notifyAll(): void {
  for (const handler of [...handlers]) handler();
}

function notifyIfVisible(): void {
  if (document.visibilityState !== "visible") return;
  notifyAll();
}

function start(): void {
  document.addEventListener("visibilitychange", notifyIfVisible);
  notices = listenSyncCollaboration(notifyAll).catch((error: unknown) => {
    console.warn("collaboration change notices could not be subscribed", error);
    return null;
  });
}

function stop(): void {
  document.removeEventListener("visibilitychange", notifyIfVisible);
  const current = notices;
  notices = null;
  void current?.then((unlisten) => unlisten?.());
}

/**
 * Tells every subscriber in this window that a local collaboration command changed state. Subscribers run in a
 * microtask, outside the command's call stack.
 */
export function notifyCollaborationChanged(): void {
  queueMicrotask(notifyAll);
}

/**
 * Calls `handler` whenever collaboration state may have changed. The mobile bundle keeps the Tauri event module out,
 * so every subscriber shares one sync notice subscription, which carries the collaboration notices and replicated
 * collaboration and contact rows, plus a call each time the app becomes visible and after each local command that
 * changed state. Nothing runs while nothing changes.
 *
 * @param handler - Called with no arguments when collaboration state should be read again.
 * @returns A promise of the function that stops; the shared subscription ends with the last subscriber.
 */
export function onCollaborationChanged(handler: () => void): Promise<() => void> {
  const subscription = (): void => handler();
  if (handlers.size === 0) start();
  handlers.add(subscription);
  let active = true;
  return Promise.resolve(() => {
    if (!active) return;
    active = false;
    handlers.delete(subscription);
    if (handlers.size === 0) stop();
  });
}
