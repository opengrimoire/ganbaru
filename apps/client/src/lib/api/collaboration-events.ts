import { listen } from "@tauri-apps/api/event";

/** Emitted by Rust with no payload whenever collaboration records, received invitations, or contacts change. */
export const COLLABORATION_CHANGED_EVENT = "collaboration://changed";

/**
 * Calls `handler` whenever Rust reports that collaboration state changed.
 *
 * @param handler - Called with no arguments after each change.
 * @returns A promise of the function that stops listening.
 */
export function onCollaborationChanged(handler: () => void): Promise<() => void> {
  return listen(COLLABORATION_CHANGED_EVENT, () => handler());
}

/** Does nothing on desktop, where every collaboration command that changes state emits the Rust change event. */
export function notifyCollaborationChanged(): void {}
