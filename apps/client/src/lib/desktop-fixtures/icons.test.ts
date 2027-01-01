/** The Lucide icons of the desktop app, from the same package as the icons of this client. */
import { describe, expect, it } from "vitest";
import { expectDesktopFile, readClientFile } from "./fixture-file";

/** The icons that the desktop app draws, in alphabetical order. Add a name here to use one more. */
const ICONS = [
  "calendar-days",
  "check",
  "chevron-down",
  "chevron-left",
  "chevron-right",
  "circle-alert",
  "house",
  "minus",
  "moon",
  "plus",
  "search",
  "settings",
  "square",
  "sun",
  "x",
] as const;

type IconNode = readonly [tag: string, attributes: Readonly<Record<string, string>>];

const PACKAGE = "node_modules/@lucide/svelte";

/** Reads the shapes of an icon from its component in the package. */
function readIcon(name: string): readonly IconNode[] {
  const source = readClientFile(`${PACKAGE}/dist/icons/${name}.svelte`);
  const data = /^const iconData = (\{.*\});$/m.exec(source);
  if (!data) throw new Error(`the icon ${name} has no data`);
  const parsed: unknown = JSON.parse(data[1]);
  if (!isIconData(parsed)) throw new Error(`the icon ${name} has another shape`);
  return parsed.node;
}

function isIconData(value: unknown): value is { size: 24; node: readonly IconNode[] } {
  if (typeof value !== "object" || value === null) return false;
  if (!("size" in value) || value.size !== 24 || !("node" in value)) return false;
  return (
    Array.isArray(value.node) &&
    value.node.every(
      (node: unknown) =>
        Array.isArray(node) &&
        typeof node[0] === "string" &&
        typeof node[1] === "object" &&
        node[1] !== null &&
        Object.values(node[1]).every((attribute) => typeof attribute === "string"),
    )
  );
}

function toSvg(nodes: readonly IconNode[]): string {
  return nodes
    .map(([tag, attributes]) => {
      const pairs = Object.entries(attributes).map(([name, value]) => {
        if (/[<>&'"#]/.test(value)) throw new Error(`unexpected character in ${name}`);
        return ` ${name}='${value}'`;
      });
      return `<${tag}${pairs.join("")}/>`;
    })
    .join("");
}

function variant(name: string): string {
  return name
    .split("-")
    .map((part) => part[0].toUpperCase() + part.slice(1))
    .join("");
}

function rustIcons(): string {
  return [
    "// Generated from `@lucide/svelte` by `apps/client/src/lib/desktop-fixtures/icons.test.ts`.",
    "// Do not edit. Add a name to that test and run it with `UPDATE_DESKTOP_FIXTURES=1`.",
    "",
    "/// A Lucide icon.",
    "#[derive(Clone, Copy, Debug, Eq, PartialEq)]",
    "pub enum Icon {",
    ...ICONS.map((name) => `    ${variant(name)},`),
    "}",
    "",
    "/// Every icon with its Lucide name and its shapes.",
    `pub const ICONS: [(Icon, &str, &str); ${ICONS.length}] = [`,
    ...ICONS.map((name) => `    (Icon::${variant(name)}, "${name}", "${toSvg(readIcon(name))}"),`),
    "];",
    "",
  ].join("\n");
}

describe("desktop icons", () => {
  it("lists every icon once and in order", () => {
    expect([...ICONS]).toEqual([...new Set(ICONS)].sort());
  });

  it("matches the icons of the desktop app", () => {
    expectDesktopFile("app/src/appearance/icons_generated.rs", rustIcons());
  });

  it("matches the license of the package", () => {
    expectDesktopFile("app/assets/LICENSE-Lucide.txt", readClientFile(`${PACKAGE}/LICENSE`));
  });
});
