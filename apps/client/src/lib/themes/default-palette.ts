import { BASE_APP_TOKENS } from "./definitions";

/** The light or dark label a theme carries, which picks the default palette a fixed drawing uses. */
export type ThemeLabel = "light" | "dark";

/**
 * Shell tokens that themes cannot edit but that still differ between light and dark, mirrored from `app.css`. They
 * follow the root `.dark` class, which comes from the canvas, so a drawing that picks its palette by label sets them
 * itself.
 */
const BASE_FIXED_APP_TOKENS: Readonly<Record<ThemeLabel, Readonly<Record<string, string>>>> = Object.freeze({
  light: Object.freeze({
    "--border": "rgba(0, 0, 20, 0.10)",
    "--input": "rgba(0, 0, 20, 0.08)",
    "--sidebar-border": "rgba(0, 0, 20, 0.08)",
  }),
  dark: Object.freeze({
    "--border": "rgba(255, 255, 255, 0.10)",
    "--input": "rgba(255, 255, 255, 0.08)",
    "--sidebar-border": "rgba(255, 255, 255, 0.08)",
  }),
});

/**
 * Inline custom properties that repaint a subtree with the default light or dark theme's app colors, whatever theme is
 * active. Drawings of things outside Ganbaru, such as another website or a phone's own screens, use it so a user theme's
 * colors do not leak into them, while `label` keeps them on the same side as the active theme.
 */
export function defaultPaletteStyle(label: ThemeLabel): string {
  const tokens = { ...BASE_APP_TOKENS[label], ...BASE_FIXED_APP_TOKENS[label] };
  return Object.entries(tokens)
    .map(([key, value]) => `${key}: ${value}`)
    .join("; ");
}
