import { describe, expect, it } from "vitest";
import { middleTruncate } from "./middle-truncate";

describe("middleTruncate", () => {
  it("middle-truncates long Unicode labels without losing either end", () => {
    expect(middleTruncate("proyecto-非常に長い-workspace-folder", 15)).toBe("proyect…-folder");
    expect(middleTruncate("short", 15)).toBe("short");
  });

  it("bounds long Spanish labels and workspace paths without splitting Unicode", () => {
    const spanish = "Configuración del espacio de trabajo de investigación internacional";
    const path = "proyectos/🚀-lanzamiento/investigación/documentación/decisiones-arquitectónicas.md";
    expect(Array.from(middleTruncate(spanish, 24))).toHaveLength(24);
    expect(middleTruncate(spanish, 24)).toMatch(/^Configuració.*ternacional$/);
    expect(Array.from(middleTruncate(path, 30))).toHaveLength(30);
    expect(middleTruncate(path, 30)).toMatch(/^proyectos\/.*tectónicas\.md$/);
  });

  it("keeps at least five code points when asked for fewer", () => {
    expect(middleTruncate("abcdefghij", 2)).toBe("ab…ij");
  });
});
