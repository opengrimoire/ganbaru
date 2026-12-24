
/** Control points of a CSS `cubic-bezier()` timing function. */
export type CubicBezierPoints = readonly [number, number, number, number];

/** Progress of a CSS `cubic-bezier()` timing function at a fraction of its duration. */
export function cubicBezierProgress([x1, y1, x2, y2]: CubicBezierPoints, time: number): number {
  if (time <= 0) return 0;
  if (time >= 1) return 1;
  const curve = (a: number, b: number, s: number): number =>
    3 * a * s * (1 - s) ** 2 + 3 * b * s * s * (1 - s) + s ** 3;
  // The x curve rises monotonically for control points within [0, 1], so bisection finds its parameter.
  let low = 0;
  let high = 1;
  for (let step = 0; step < 32; step += 1) {
    const middle = (low + high) / 2;
    if (curve(x1, x2, middle) < time) low = middle;
    else high = middle;
  }
  return curve(y1, y2, (low + high) / 2);
}
