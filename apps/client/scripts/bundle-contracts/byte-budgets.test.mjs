import { mkdtemp, mkdir, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import {
  byteBudgetFailures,
  evaluateByteBudgets,
  readByteBudgets,
  staticClosureOfModules,
} from "./byte-budgets.mjs";

const temporaryDirectories = [];

afterEach(async () => {
  await Promise.all(temporaryDirectories.splice(0).map((directory) => rm(directory, { recursive: true, force: true })));
});

/** Write emitted chunks into a fresh output directory. */
async function outputWith(files) {
  const directory = await mkdtemp(path.join(tmpdir(), "ganbaru-byte-budgets-"));
  temporaryDirectories.push(directory);
  await mkdir(path.join(directory, "assets"));
  for (const [fileName, contents] of Object.entries(files)) {
    await writeFile(path.join(directory, fileName), contents);
  }
  return directory;
}

const chunks = [
  { fileName: "assets/index.js", facadeModuleId: "src/main.ts", imports: ["assets/shared.js"], modules: ["src/main.ts"] },
  { fileName: "assets/shared.js", facadeModuleId: null, imports: [], modules: ["src/lib/shared.ts"] },
  { fileName: "assets/App.js", facadeModuleId: null, imports: ["assets/shared.js"], modules: ["src/App.svelte"] },
  { fileName: "assets/lazy.js", facadeModuleId: null, imports: [], modules: ["src/Lazy.svelte"] },
];

describe("readByteBudgets", () => {
  const valid = { name: "entry", roots: ["src/main.ts"], maxRawBytes: 10, maxGzipBytes: 5 };

  it("accepts one budget per required closure", () => {
    expect(readByteBudgets([valid], ["entry"], "test")).toEqual([valid]);
  });

  it("rejects a missing, unknown, or duplicated closure", () => {
    expect(() => readByteBudgets([], ["entry"], "test")).toThrow("missing closure: entry");
    expect(() => readByteBudgets([valid, { ...valid, name: "other" }], ["entry"], "test")).toThrow("unknown closure: other");
    expect(() => readByteBudgets([valid, valid], ["entry"], "test")).toThrow("must be unique");
  });

  it("rejects non-positive or fractional byte limits and empty roots", () => {
    expect(() => readByteBudgets([{ ...valid, maxRawBytes: 0 }], ["entry"], "test")).toThrow("maxRawBytes");
    expect(() => readByteBudgets([{ ...valid, maxGzipBytes: 1.5 }], ["entry"], "test")).toThrow("maxGzipBytes");
    expect(() => readByteBudgets([{ ...valid, roots: [] }], ["entry"], "test")).toThrow("roots");
    expect(() => readByteBudgets([{ ...valid, roots: ["a", "a"] }], ["entry"], "test")).toThrow("roots");
  });
});

describe("staticClosureOfModules", () => {
  it("follows static imports and unions several roots without dynamic chunks", () => {
    const closure = staticClosureOfModules(["src/main.ts", "src/App.svelte"], chunks);
    expect([...closure.fileNames].sort()).toEqual(["assets/App.js", "assets/index.js", "assets/shared.js"]);
    expect(closure.missingRoots).toEqual([]);
  });

  it("reports roots that no chunk holds and imports of absent chunks", () => {
    const closure = staticClosureOfModules(
      ["src/Gone.svelte", "src/main.ts"],
      [{ ...chunks[0], imports: ["assets/missing.js"] }],
    );
    expect(closure.missingRoots).toEqual(["src/Gone.svelte"]);
    expect(closure.missingChunks).toEqual(["assets/missing.js"]);
  });
});

describe("evaluateByteBudgets", () => {
  it("sums raw and per-chunk gzip bytes and passes at the budget", async () => {
    const outputDir = await outputWith({
      "assets/index.js": "a".repeat(100),
      "assets/shared.js": "b".repeat(50),
      "assets/App.js": "c".repeat(400),
      "assets/lazy.js": "d".repeat(1000),
    });
    const loose = [{ name: "entry", roots: ["src/main.ts"], maxRawBytes: 150, maxGzipBytes: 1000 }];
    const result = evaluateByteBudgets(loose, chunks, outputDir, "test");
    expect(result.measured.entry.rawBytes).toBe(150);
    expect(result.measured.entry.chunks).toBe(2);
    expect(result.measured.entry.gzipBytes).toBeGreaterThan(0);
    expect(result.failures).toEqual([]);
  });

  it("fails on one byte over the raw budget and on gzip growth", async () => {
    const outputDir = await outputWith({ "assets/index.js": "a".repeat(100), "assets/shared.js": "b".repeat(51) });
    const tight = [{ name: "entry", roots: ["src/main.ts"], maxRawBytes: 150, maxGzipBytes: 1 }];
    const { failures } = evaluateByteBudgets(tight, chunks, outputDir, "test");
    expect(failures).toEqual([
      "test entry closure is 151 bytes, budget allows 150",
      expect.stringMatching(/^test entry closure is \d+ gzip bytes, budget allows 1$/u),
    ]);
  });
});

describe("byteBudgetFailures", () => {
  it("fails a budget whose closure was never measured", () => {
    expect(byteBudgetFailures([{ name: "app", roots: ["src/App.svelte"], maxRawBytes: 1, maxGzipBytes: 1 }], {}, "test"))
      .toEqual(["test app closure was not measured"]);
  });
});
