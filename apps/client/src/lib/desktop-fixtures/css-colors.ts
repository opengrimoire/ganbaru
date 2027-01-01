/** Reads the color tokens that the global styles give to the built-in themes. */
import { blendHex, hexToRgba, rgbaToHex } from "$lib/color/math";

/** Custom properties by name, with their raw CSS values. */
type Declarations = ReadonlyMap<string, string>;

const MAX_DEPTH = 8;

/**
 * Collects the custom properties of every top-level rule with exactly this selector. Rules inside
 * media queries are for small windows and touch, so they are left out.
 */
export function readDeclarations(css: string, selector: string): Map<string, string> {
  const source = css.replace(/\/\*[\s\S]*?\*\//g, "");
  const out = new Map<string, string>();
  let depth = 0;
  let start = 0;
  let prelude = "";
  for (let index = 0; index < source.length; index++) {
    const character = source[index];
    if (character === "{") {
      if (depth === 0) {
        prelude = source.slice(start, index).trim();
        start = index + 1;
      }
      depth += 1;
    } else if (character === "}") {
      depth -= 1;
      if (depth > 0) continue;
      if (prelude === selector) collect(source.slice(start, index), out);
      start = index + 1;
    } else if (character === ";" && depth === 0) {
      start = index + 1;
    }
  }
  return out;
}

function collect(body: string, out: Map<string, string>): void {
  for (const [, name, value] of body.matchAll(/(--[\w-]+)\s*:\s*([^;]+);/g)) {
    out.set(name, value.trim());
  }
}

/** Resolves a CSS value to `#RRGGBBAA`, or returns null when it is not a color. */
export function resolveColor(value: string, tokens: Declarations, depth = 0): string | null {
  if (depth > MAX_DEPTH) return null;
  const reference = /^var\((--[\w-]+)\)$/.exec(value);
  if (reference) {
    const target = tokens.get(reference[1]);
    return target === undefined ? null : resolveColor(target, tokens, depth + 1);
  }
  const mix = /^color-mix\(in srgb, (.+?) (\d+)%, (.+)\)$/.exec(value);
  if (mix) {
    const first = resolveColor(mix[1], tokens, depth + 1);
    const second = resolveColor(mix[3], tokens, depth + 1);
    if (first === null || second === null) return null;
    return withAlpha(blendHex(first.slice(0, 7), second.slice(0, 7), Number(mix[2]) / 100));
  }
  if (value === "white") return "#FFFFFFFF";
  const channels = /^rgba?\((\d+)[, ]+(\d+)[, ]+(\d+)(?:\s*[,/]\s*([\d.]+))?\)$/.exec(value);
  if (channels) {
    const [, r, g, b, a] = channels;
    return rgbaToHex(Number(r), Number(g), Number(b), (a === undefined ? 1 : Number(a)) * 255).toUpperCase().padEnd(9, "F");
  }
  return value.startsWith("#") ? withAlpha(value) : null;
}

function withAlpha(hex: string): string | null {
  const color = hexToRgba(hex);
  return color && rgbaToHex(color.r, color.g, color.b, color.a).toUpperCase().padEnd(9, "F");
}
