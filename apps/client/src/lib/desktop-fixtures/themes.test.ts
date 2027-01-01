/** The colors of the built-in themes, as the desktop app compiles and tests them. */
import { describe, expect, it } from "vitest";
import { FALLBACK_COLOR_INDEX, PALETTE_SIZE } from "$lib/calendar/types";
import {
  getEventColor,
  getOutsideMonthEventColor,
  getPastEventColor,
} from "$lib/calendar/utils";
import {
  blendHex,
  contrastRatio,
  pickReadableForeground,
} from "$lib/color/math";
import { projectStatusBadgeStyle } from "$lib/projects/display";
import type { ProjectStatus } from "$lib/projects/types";
import {
  BUILTIN_THEME_REGISTRY,
  isThemeCalendarDark,
  isThemeDark,
  type BuiltinTheme,
} from "$lib/themes";
import { readDeclarations, resolveColor } from "./css-colors";
import { expectDesktopFile, expectDesktopFixture, readClientFile } from "./fixture-file";

const STYLES = [readClientFile("src/ui-foundations.css"), readClientFile("src/app.css")].join("\n");
const THEMES = Object.values(BUILTIN_THEME_REGISTRY);

/** Slots outside the palette resolve to the fallback slot. */
const SLOTS = Array.from({ length: PALETTE_SIZE }, (_, slot) => slot);

const CONTRAST_BACKGROUNDS = ["#FFFFFF", "#F4F4F7", "#27282A", "#808080", "#7A7A00", "#1E88E5", "#F6BF26", "#000000"];
const CONTRAST_INKS = ["#17171F", "#ECECF2", "#D93B3B", "#777777"];

/** Resolves every color token that the styles give to one built-in theme. */
function paintedTokens(theme: BuiltinTheme): Record<string, string> {
  const declarations = readDeclarations(STYLES, ":root");
  if (theme.base === "dark") {
    for (const [name, value] of readDeclarations(STYLES, ".dark")) declarations.set(name, value);
  }
  const out: Record<string, string> = {};
  for (const name of [...declarations.keys()].sort()) {
    const color = resolveColor(`var(${name})`, declarations);
    if (color !== null) out[name.slice(2)] = color;
  }
  return out;
}

function statusBadge(slot: number, theme: BuiltinTheme): { background: string; foreground: string } {
  const style = projectStatusBadgeStyle({ color: slot } as ProjectStatus, theme);
  const colors = /^background-color: (#\w+); color: (#\w+);$/.exec(style);
  if (!colors) throw new Error(`unexpected badge style: ${style}`);
  return { background: colors[1], foreground: colors[2] };
}

function rustColor(hex: string): string {
  return `Color(0x${hex.slice(1).padEnd(8, "F").toUpperCase()})`;
}

function rustTable(): string {
  const names = Object.keys(paintedTokens(THEMES[0]));
  const field = (name: string) => name.replaceAll("-", "_");
  const lines = [
    "// Generated from the TypeScript themes and styles by `apps/client/src/lib/desktop-fixtures/themes.test.ts`.",
    "// Do not edit. Run that test with `UPDATE_DESKTOP_FIXTURES=1`.",
    "",
    "use crate::{Color, Theme};",
    "",
    "/// The color tokens of a theme, with the names of the CSS custom properties.",
    "#[derive(Clone, Copy, Debug, Eq, PartialEq)]",
    "pub struct Tokens {",
    ...names.map((name) => `    pub ${field(name)}: Color,`),
    "}",
    "",
    "impl Tokens {",
    "    /// Every token with its CSS name.",
    `    pub fn entries(&self) -> [(&'static str, Color); ${names.length}] {`,
    "        [",
    ...names.map((name) => `            ("${name}", self.${field(name)}),`),
    "        ]",
    "    }",
    "}",
    "",
    "/// The slot that an event without a valid color uses.",
    `pub const FALLBACK_SLOT: usize = ${FALLBACK_COLOR_INDEX};`,
    "",
    "/// The themes that ship with the app.",
    `pub static BUILT_IN_THEMES: [Theme; ${THEMES.length}] = [`,
  ];
  for (const theme of THEMES) {
    const tokens = paintedTokens(theme);
    lines.push(
      "    Theme {",
      `        id: "${theme.id}",`,
      `        is_dark: ${isThemeDark(theme)},`,
      `        is_calendar_dark: ${isThemeCalendarDark(theme)},`,
      "        tokens: Tokens {",
      ...names.map((name) => `            ${field(name)}: ${rustColor(tokens[name])},`),
      "        },",
      "        event_palette: [",
      ...theme.eventPalette.map((hex) => `            ${rustColor(hex)},`),
      "        ],",
      `        blend_canvas: ${rustColor(theme.blendCanvas)},`,
      "    },",
    );
  }
  lines.push("];", "");
  return lines.join("\n");
}

describe("desktop themes", () => {
  it("paints the same tokens in every built-in theme", () => {
    const names = THEMES.map((theme) => Object.keys(paintedTokens(theme)));
    for (const other of names) expect(other).toEqual(names[0]);
    expect(names[0]).toContain("background");
    expect(names[0]).toContain("cal-bg");
    expect(names[0]).toContain("content-edge");
  });

  it("matches the compiled table of the desktop app", () => {
    expectDesktopFile("crates/ganbaru-theme-tokens/src/generated.rs", rustTable());
  });

  it("matches the fixture of the resolved colors", () => {
    expectDesktopFixture("themes", THEMES.map((theme) => ({
      id: theme.id,
      tokens: paintedTokens(theme),
      events: SLOTS.map((slot) => ({
        slot,
        full: getEventColor(slot, theme),
        past: getPastEventColor(slot, theme),
        outsideMonth: getOutsideMonthEventColor(slot, theme),
        statusBadge: statusBadge(slot, theme),
      })),
      withoutColor: getEventColor(undefined, theme),
    })));
  });

  it("matches the fixture of the color math", () => {
    const pairs = CONTRAST_BACKGROUNDS.flatMap((background) => CONTRAST_INKS.map((ink) => ({ background, ink })));
    expectDesktopFixture("color-math", pairs.map(({ background, ink }) => ({
      background,
      ink,
      blend: blendHex(ink, background, 0.35),
      contrast: contrastRatio(background, ink),
      foreground: pickReadableForeground(background, { ink, canvas: "#888888" }),
    })));
  });
});
