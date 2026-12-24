import type { EventColor } from "$lib/calendar/types";
import { getPastEventColor, type ColorEntry } from "$lib/calendar/utils";
import { blendHex, contrastRatio, hexToOklab, oklabToHex } from "$lib/color/math";
import type { Theme } from "$lib/themes";
import { QUICK_NOTE_BACKGROUND_MAX_DEPTH } from "./background-art";

/**
 * OKLab lightness steps between a note color and the ink its background art is drawn in, from the
 * preferred one to the smallest that still shows.
 */
const BACKGROUND_INK_LIGHTNESS_STEPS = [0.45, 0.4, 0.35, 0.3, 0.25] as const;
/** Chroma gain of the deeper ink, so shapes read as a richer shade of the note color instead of a gray veil. */
const BACKGROUND_INK_CHROMA_GAIN = 2;
/** OKLab lightness under which a deeper shade no longer shows against the note color. */
const BACKGROUND_INK_MIN_DEEPEN_LIGHTNESS = 0.32;
/** WCAG contrast note text keeps over the deepest part of a background. */
const BACKGROUND_TEXT_MIN_CONTRAST = 4.5;

/** Select the black or white foreground with the highest WCAG contrast. */
export function mostContrastingQuickNoteText(background: string): "#000000" | "#ffffff" {
  return contrastRatio(background, "#000000") >= contrastRatio(background, "#ffffff")
    ? "#000000"
    : "#ffffff";
}

/**
 * Picks the one color a note's background art is drawn in: a deeper, richer shade of the note
 * color, or a lighter one when the note color is too dark for a deeper shade to show. The shade
 * moves closer to the note color, and then to the other direction, until the text keeps a readable
 * contrast where the art is densest; the most readable shade is used when none reaches it.
 */
export function quickNoteBackgroundInk(colors: ColorEntry): string {
  const lab = hexToOklab(colors.bg);
  if (!lab) return colors.bg;
  const deeper = BACKGROUND_INK_LIGHTNESS_STEPS.map((step) => oklabToHex(
    Math.max(0, lab.L - step),
    lab.a * BACKGROUND_INK_CHROMA_GAIN,
    lab.b * BACKGROUND_INK_CHROMA_GAIN,
  ));
  const lighter = BACKGROUND_INK_LIGHTNESS_STEPS.map((step) => oklabToHex(Math.min(1, lab.L + step), lab.a, lab.b));
  const candidates = lab.L >= BACKGROUND_INK_MIN_DEEPEN_LIGHTNESS ? [...deeper, ...lighter] : [...lighter, ...deeper];
  let best = candidates[0];
  let bestContrast = 0;
  for (const ink of candidates) {
    const contrast = quickNoteBackgroundTextContrast(colors, ink);
    if (contrast >= BACKGROUND_TEXT_MIN_CONTRAST) return ink;
    if (contrast > bestContrast) {
      best = ink;
      bestContrast = contrast;
    }
  }
  return best;
}

/** WCAG contrast of a note's text where its background art is densest, drawn in `ink`. */
export function quickNoteBackgroundTextContrast(colors: ColorEntry, ink: string): number {
  return contrastRatio(colors.text, blendHex(ink, colors.bg, QUICK_NOTE_BACKGROUND_MAX_DEPTH));
}

/** Resolve a muted quick note color with a maximum-contrast foreground. */
export function getQuickNoteColor(color: EventColor, theme: Theme): ColorEntry {
  const muted = getPastEventColor(color, theme);
  return {
    bg: muted.bg,
    text: mostContrastingQuickNoteText(muted.bg),
  };
}
