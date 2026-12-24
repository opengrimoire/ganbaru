const listeners = new Set<() => void>();

/**
 * Run `listener` after this window's Calendar data changed, through an edit here, another window, or sync. Stores
 * whose rows Calendar edits also write, such as a task's linked events, register here instead of importing the
 * Calendar store.
 *
 * @returns A function that removes the listener.
 */
export function onCalendarDataChanged(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

/** Tell listeners that Calendar data changed. */
export function notifyCalendarDataChanged(): void {
  for (const listener of listeners) listener();
}
