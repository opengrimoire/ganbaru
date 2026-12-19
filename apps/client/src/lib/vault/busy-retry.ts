/** A native read that failed because the vault database stayed busy for the whole wait; the vault itself is fine. */
export interface DatabaseBusyError {
  kind: "databaseBusy";
  message: string;
}

/** Whether a native command failed with the typed busy database error, never by matching error text. */
export function isDatabaseBusyError(error: unknown): error is DatabaseBusyError {
  if (typeof error !== "object" || error === null) return false;
  const candidate = error as Record<string, unknown>;
  return candidate.kind === "databaseBusy" && typeof candidate.message === "string";
}

/**
 * Runs a read that does not write, retrying it while the database is busy: `automaticRetries` times at once, then
 * each time `waitForRetry` resolves. Any other error is thrown at once, so a vault that cannot be opened still fails.
 *
 * @param load The read to run.
 * @param waitForRetry Shows the busy error with a retry and resolves when the user asks for it.
 * @param automaticRetries Retries before the busy error is shown.
 * @returns What `load` returned once it succeeded.
 */
export async function loadRetryingBusy<T>(
  load: () => Promise<T>,
  waitForRetry: (error: DatabaseBusyError) => Promise<void>,
  automaticRetries = 1,
): Promise<T> {
  let retriesLeft = automaticRetries;
  for (;;) {
    try {
      return await load();
    } catch (error: unknown) {
      if (!isDatabaseBusyError(error)) throw error;
      if (retriesLeft > 0) {
        retriesLeft -= 1;
        continue;
      }
      await waitForRetry(error);
    }
  }
}
