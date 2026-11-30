/** Emitted by Rust with no payload whenever collaboration records, received invitations, or contacts change. */
export const COLLABORATION_CHANGED_EVENT = "collaboration://changed";

/** How often collaboration state is read again while the app is visible. */
const REFRESH_INTERVAL_MS = 15_000;

const handlers = new Set<() => void>();
let timer: ReturnType<typeof setInterval> | null = null;

function notifyIfVisible(): void {
  if (document.visibilityState !== "visible") return;
  for (const handler of [...handlers]) handler();
}

function start(): void {
  timer = setInterval(notifyIfVisible, REFRESH_INTERVAL_MS);
  document.addEventListener("visibilitychange", notifyIfVisible);
}

function stop(): void {
  if (timer !== null) clearInterval(timer);
  timer = null;
  document.removeEventListener("visibilitychange", notifyIfVisible);
}

/**
 * Tells every subscriber in this window that a local collaboration command changed state. Subscribers run in a
 * microtask, outside the command's call stack.
 */
export function notifyCollaborationChanged(): void {
  queueMicrotask(() => {
    for (const handler of [...handlers]) handler();
  });
}

/**
 * Calls `handler` whenever collaboration state may have changed. The mobile bundle keeps the Tauri event module out,
 * so every subscriber shares one timer that fires while the app is visible, a call each time it becomes visible, and
 * a call after each local command that changed state.
 *
 * @param handler - Called with no arguments when collaboration state should be read again.
 * @returns A promise of the function that stops; the shared timer ends with the last subscriber.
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
