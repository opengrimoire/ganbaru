import { readFile } from "node:fs/promises";
import path from "node:path";
import { describe, expect, it } from "vitest";
import {
  NPM_DEPENDENCY_CREDITS,
  RUST_DEPENDENCY_CREDITS,
} from "../../src/lib/vault/dependency-credits.generated.ts";
import {
  comparePackageNames,
  directCrateNames,
  npmPackageDirectories,
  readNpmDependencyNames,
  readVendoredCrateNames,
  repositoryDirectory,
} from "./dependency-manifests.mjs";

const REGENERATE = "Run `pnpm --dir apps/client run generate:dependency-credits`.";

function names(credits) {
  return credits.map((credit) => credit.name);
}

describe("dependency credits", () => {
  it("reads only the external crates that workspace crates name", () => {
    const lockfile = `version = 4

[[package]]
name = "app"
version = "0.1.0"
dependencies = [
 "app-core",
 "serde",
 "windows 0.62.2",
]

[[package]]
name = "app-core"
version = "0.1.0"
dependencies = [
 "serde",
]

[[package]]
name = "serde"
version = "1.0.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
dependencies = [
 "serde_core",
]
`;
    expect(directCrateNames(lockfile)).toEqual(["serde", "windows"]);
    expect(directCrateNames(lockfile, new Set(["app-core"]))).toEqual(["app-core", "serde", "windows"]);
  });

  it("credits every direct crate and no other", async () => {
    const lockfile = await readFile(path.join(repositoryDirectory, "Cargo.lock"), "utf8");
    expect(names(RUST_DEPENDENCY_CREDITS), REGENERATE).toEqual(directCrateNames(lockfile, await readVendoredCrateNames()));
  });

  it("credits every direct npm package and no other", async () => {
    const declared = await Promise.all(npmPackageDirectories.map(readNpmDependencyNames));
    const expected = [...new Set(declared.flat())].sort(comparePackageNames);
    expect(names(NPM_DEPENDENCY_CREDITS), REGENERATE).toEqual(expected);
  });
});
