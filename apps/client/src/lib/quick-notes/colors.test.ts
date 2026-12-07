import { describe, expect, it } from "vitest";
import { PALETTE_SIZE } from "$lib/calendar/types";
import { contrastRatio, hexToOklab, relativeLuminance } from "$lib/color/math";
import { BUILTIN_THEME_REGISTRY } from "$lib/themes/definitions";
import {
  getQuickNoteColor,
  mostContrastingQuickNoteText,
  quickNoteBackgroundInk,
  quickNoteBackgroundTextContrast,
} from "./colors";

function chroma(hex: string): number {
  const lab = hexToOklab(hex);
  if (!lab) throw new Error(`Invalid color ${hex}`);
  return Math.hypot(lab.a, lab.b);
}

describe("mostContrastingQuickNoteText", () => {
  it("uses black on light and middle-luminance backgrounds", () => {
    expect(mostContrastingQuickNoteText("#ffffff")).toBe("#000000");
    expect(mostContrastingQuickNoteText("#808080")).toBe("#000000");
  });

  it("uses white on dark backgrounds", () => {
    expect(mostContrastingQuickNoteText("#000000")).toBe("#ffffff");
    expect(mostContrastingQuickNoteText("#303030")).toBe("#ffffff");
  });

  it("always returns the higher-contrast endpoint", () => {
    for (const background of ["#f2d5cf", "#8c6f63", "#3b5360", "#18231e"]) {
      const foreground = mostContrastingQuickNoteText(background);
      const alternative = foreground === "#000000" ? "#ffffff" : "#000000";
      expect(contrastRatio(background, foreground)).toBeGreaterThanOrEqual(
        contrastRatio(background, alternative),
      );
    }
  });
});

describe("quickNoteBackgroundInk", () => {
  it("keeps text readable over the densest art for every note color of the built-in themes", () => {
    for (const theme of Object.values(BUILTIN_THEME_REGISTRY)) {
      for (let color = 0; color < PALETTE_SIZE; color++) {
        const colors = getQuickNoteColor(color, theme);
        const ink = quickNoteBackgroundInk(colors);
        const label = `${theme.id} slot ${color}`;
        expect(quickNoteBackgroundTextContrast(colors, ink), label).toBeGreaterThanOrEqual(4.5);
        expect(contrastRatio(colors.bg, ink), label).toBeGreaterThanOrEqual(2);
      }
    }
  });

  it("deepens every note color of the built-in themes, so one palette never mixes both directions", () => {
    for (const theme of Object.values(BUILTIN_THEME_REGISTRY)) {
      for (let color = 0; color < PALETTE_SIZE; color++) {
        const colors = getQuickNoteColor(color, theme);
        const ink = quickNoteBackgroundInk(colors);
        expect(relativeLuminance(ink), `${theme.id} slot ${color}`).toBeLessThan(relativeLuminance(colors.bg));
      }
    }
  });

  it("draws on a pastel in a deeper and richer shade of it", () => {
    const colors = { bg: "#bcdcf7", text: "#000000" };
    const ink = quickNoteBackgroundInk(colors);
    expect(relativeLuminance(ink)).toBeLessThan(relativeLuminance(colors.bg));
    expect(chroma(ink)).toBeGreaterThan(chroma(colors.bg));
  });

  it("draws on a dark note color in a deeper shade, away from its white text", () => {
    const colors = { bg: "#3b6650", text: "#ffffff" };
    const ink = quickNoteBackgroundInk(colors);
    expect(relativeLuminance(ink)).toBeLessThan(relativeLuminance(colors.bg));
    expect(quickNoteBackgroundTextContrast(colors, ink)).toBeGreaterThan(contrastRatio(colors.text, colors.bg));
  });

  it("draws on a near-black note color in a lighter shade, since a deeper one would not show", () => {
    const colors = { bg: "#14161a", text: "#ffffff" };
    const ink = quickNoteBackgroundInk(colors);
    expect(relativeLuminance(ink)).toBeGreaterThan(relativeLuminance(colors.bg));
    expect(quickNoteBackgroundTextContrast(colors, ink)).toBeGreaterThanOrEqual(4.5);
  });

  it("turns lighter when a deeper shade would bury dark text on a middle tone", () => {
    const colors = { bg: "#808080", text: "#000000" };
    const ink = quickNoteBackgroundInk(colors);
    expect(relativeLuminance(ink)).toBeGreaterThan(relativeLuminance(colors.bg));
    expect(quickNoteBackgroundTextContrast(colors, ink)).toBeGreaterThanOrEqual(4.5);
  });

  it("falls back to the note color, which draws nothing, when the color is not valid", () => {
    expect(quickNoteBackgroundInk({ bg: "not-a-color", text: "#000000" })).toBe("not-a-color");
  });
});
