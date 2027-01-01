import { describe, expect, it } from "vitest";
import { readDeclarations, resolveColor } from "./css-colors";

const CSS = `
@import "other.css";
:root {
  --a: #123456; /* --hidden: red; */
  --b: var(--a);
  --c: rgba(0, 0, 20, 0.10);
  --d: color-mix(in srgb, var(--a) 50%, rgb(0 0 0));
  --size: 4px;
}
@media (max-width: 400px) {
  :root { --a: #FFFFFF; }
}
:root { --b: #ABC; }
.dark { --a: #000000; }
`;

describe("readDeclarations", () => {
  it("merges every top-level rule of the selector and skips comments and media queries", () => {
    const tokens = readDeclarations(CSS, ":root");
    expect([...tokens.keys()]).toEqual(["--a", "--b", "--c", "--d", "--size"]);
    expect(tokens.get("--a")).toBe("#123456");
    expect(tokens.get("--b")).toBe("#ABC");
    expect([...readDeclarations(CSS, ".dark")]).toEqual([["--a", "#000000"]]);
  });
});

describe("resolveColor", () => {
  const tokens = readDeclarations(CSS, ":root");

  it("follows references and mixes", () => {
    expect(resolveColor("var(--a)", tokens)).toBe("#123456FF");
    expect(resolveColor("var(--d)", tokens)).toBe("#091A2BFF");
  });

  it("keeps the opacity in both function notations", () => {
    expect(resolveColor("var(--c)", tokens)).toBe("#0000141A");
    expect(resolveColor("rgb(0 0 0 / 0.45)", tokens)).toBe("#00000073");
  });

  it("returns null for sizes, unknown names, and cycles", () => {
    expect(resolveColor("var(--size)", tokens)).toBeNull();
    expect(resolveColor("var(--missing)", tokens)).toBeNull();
    expect(resolveColor("var(--x)", new Map([["--x", "var(--x)"]]))).toBeNull();
  });
});
