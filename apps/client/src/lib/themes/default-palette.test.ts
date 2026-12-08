import { describe, expect, it } from "vitest";
import { BASE_APP_TOKENS } from "./definitions";
import { defaultPaletteStyle } from "./default-palette";

function parse(style: string): Map<string, string> {
  return new Map(
    style.split("; ").map((declaration) => {
      const separator = declaration.indexOf(": ");
      return [declaration.slice(0, separator), declaration.slice(separator + 2)];
    }),
  );
}

describe("defaultPaletteStyle", () => {
  it("sets every editable app token to the default theme of the label", () => {
    for (const label of ["light", "dark"] as const) {
      const declarations = parse(defaultPaletteStyle(label));
      for (const [key, value] of Object.entries(BASE_APP_TOKENS[label])) {
        expect(declarations.get(key)).toBe(value);
      }
    }
  });

  it("sets the border tokens themes cannot edit, which differ between light and dark", () => {
    const light = parse(defaultPaletteStyle("light"));
    const dark = parse(defaultPaletteStyle("dark"));
    for (const key of ["--border", "--input", "--sidebar-border"]) {
      expect(light.get(key)).toBeDefined();
      expect(dark.get(key)).toBeDefined();
      expect(light.get(key)).not.toBe(dark.get(key));
    }
  });

  it("paints the light and dark labels with their own canvas and text", () => {
    const light = parse(defaultPaletteStyle("light"));
    const dark = parse(defaultPaletteStyle("dark"));
    expect(light.get("--background")).toBe("#F4F4F7");
    expect(dark.get("--background")).toBe("#27282A");
    expect(light.get("--foreground")).not.toBe(dark.get("--foreground"));
  });
});
