import { getContext, setContext } from "svelte";

/**
 * The colors a bottom sheet paints with in place of the theme popover colors. Without a foreground, the sheet keeps
 * the theme text, hover, and divider colors on the given background.
 */
export type SheetSurfaceColors = { background: string; foreground?: string };

const SHEET_SURFACE_KEY = Symbol("ganbaru-sheet-surface");

/**
 * Makes every bottom sheet opened below the calling component paint with the given colors, such as a Quick note's
 * color for the sheets its editor opens. The getter is read on every render, so the sheets follow a color change.
 */
export function setSheetSurface(colors: () => SheetSurfaceColors | null): void {
  setContext(SHEET_SURFACE_KEY, colors);
}

/** The colors set by the nearest `setSheetSurface`, or null when sheets use the theme colors. */
export function getSheetSurface(): (() => SheetSurfaceColors | null) | null {
  return getContext<(() => SheetSurfaceColors | null) | undefined>(SHEET_SURFACE_KEY) ?? null;
}

/**
 * Overrides the theme tokens a sheet and its rows read, so rows, hovers, dividers, and muted text derive from the
 * surface colors.
 */
export function sheetSurfaceStyle({ background, foreground }: SheetSurfaceColors): string {
  if (foreground === undefined) return `--popover: ${background}; --popover-foreground: var(--foreground)`;
  return [
    `--popover: ${background}`,
    `--popover-foreground: ${foreground}`,
    `--foreground: ${foreground}`,
    `--muted-foreground: color-mix(in srgb, ${foreground} 64%, transparent)`,
    `--accent: color-mix(in srgb, ${foreground} 10%, transparent)`,
    `--accent-foreground: ${foreground}`,
    `--border: color-mix(in srgb, ${foreground} 16%, transparent)`,
    `--app-scrollbar-thumb: color-mix(in srgb, ${foreground} 30%, transparent)`,
    `--app-scrollbar-thumb-hover: color-mix(in srgb, ${foreground} 55%, transparent)`,
  ].join("; ");
}
