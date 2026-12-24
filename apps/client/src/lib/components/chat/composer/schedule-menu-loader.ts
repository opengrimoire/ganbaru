import type ChatMessageScheduleMenu from "./ChatMessageScheduleMenu.svelte";

/** The schedule menu component, loaded on first use. */
export type ChatScheduleMenuComponent = typeof ChatMessageScheduleMenu;

let pending: Promise<ChatScheduleMenuComponent> | null = null;

/**
 * Loads the schedule menu once for every composer. A failed load is forgotten, so the next use tries again.
 *
 * @returns The menu component.
 */
export function loadChatScheduleMenu(): Promise<ChatScheduleMenuComponent> {
  pending ??= import("./ChatMessageScheduleMenu.svelte").then(
    (module) => module.default,
    (cause: unknown) => {
      pending = null;
      throw cause;
    },
  );
  return pending;
}
