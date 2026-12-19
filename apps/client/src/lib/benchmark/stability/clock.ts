/**
 * Fixed starting time for the stability probe, so Calendar, due dates, and relative times draw the
 * same content of the seeded vault on every day the probe runs.
 */

/**
 * Makes this page's `Date` run from `startAt` on at normal speed. Temporal reads `Date.now()`, so
 * it follows. Native code keeps the real clock.
 *
 * @param startAt Local date and time without an offset, such as `2026-11-25T10:00:00`.
 * @throws Error when `startAt` is not a date.
 */
export function startClockAt(startAt: string): void {
  const start = new Date(startAt).getTime();
  if (Number.isNaN(start)) throw new Error(`the probe clock cannot start at ${startAt}`);
  const RealDate = Date;
  const offset = start - RealDate.now();
  const now = (): number => RealDate.now() + offset;
  globalThis.Date = new Proxy(RealDate, {
    construct: (target, args: unknown[], newTarget) =>
      Reflect.construct(target, args.length === 0 ? [now()] : args, newTarget) as Date,
    apply: () => new RealDate(now()).toString(),
    get: (target, key, receiver) => key === "now" ? now : Reflect.get(target, key, receiver) as unknown,
  });
}
