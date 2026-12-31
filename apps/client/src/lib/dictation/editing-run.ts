/** When the dictated run that is being written started, set only while its edit happens. */
let writing: number | null = null;

/**
 * Runs `edit`, which inserts dictated text, so the editors that record it keep one undo step per dictated run instead
 * of one per word.
 *
 * @param startedAt When the run inserted its first word, in epoch milliseconds.
 */
export function editAsDictation<T>(startedAt: number, edit: () => T): T {
  writing = startedAt;
  try {
    return edit();
  } finally {
    writing = null;
  }
}

/** Whether an edit made now belongs to the same dictated run as the history entry updated at `updatedAt`. */
export function continuesDictation(updatedAt: number): boolean {
  return writing !== null && updatedAt >= writing;
}
