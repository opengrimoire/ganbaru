/** What a read gave within its hold: its value, or nothing when it was late or failed. */
export type HeldRead<T> = { arrived: true; value: T } | { arrived: false };

/**
 * Waits for `read` for at most `limitMs`, for a surface that keeps what it shows until what replaces it is read. A
 * late or failed read stays with its caller, who awaits it again where its loading state and failure show, so the
 * surface being left never hides either.
 *
 * @param read - The read to wait for.
 * @param limitMs - The longest to wait.
 * @returns The value when the read answered in time.
 */
export function holdForRead<T>(read: Promise<T>, limitMs: number): Promise<HeldRead<T>> {
  return new Promise((resolve) => {
    const timer = setTimeout(() => resolve({ arrived: false }), limitMs);
    read.then(
      (value) => {
        clearTimeout(timer);
        resolve({ arrived: true, value });
      },
      () => {
        clearTimeout(timer);
        resolve({ arrived: false });
      },
    );
  });
}
