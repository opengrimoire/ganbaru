/**
 * Preserves both ends of a long label for compact breadcrumbs and paths.
 *
 * @param value Full user-visible label.
 * @param maximumCodePoints Maximum displayed Unicode code points.
 * @returns The original label or a middle-truncated representation.
 */
export function middleTruncate(value: string, maximumCodePoints = 40): string {
  const points = Array.from(value);
  const maximum = Math.max(5, Math.floor(maximumCodePoints));
  if (points.length <= maximum) return value;
  const available = maximum - 1;
  const start = Math.ceil(available / 2);
  const end = Math.floor(available / 2);
  return `${points.slice(0, start).join("")}…${points.slice(points.length - end).join("")}`;
}
