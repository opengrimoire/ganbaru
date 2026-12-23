#!/usr/bin/env node

import { readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { repositoryDirectory } from "../codegen/dependency-manifests.mjs";
import { readShippedCrates, readShippedNpmPackages } from "./shipped-packages.mjs";
import { renderNotices } from "./third-party-notices.mjs";

/** The generated files. `other.txt` beside them is written by hand, for what neither registry provides. */
const REGISTRIES = {
  rust: {
    readPackages: readShippedCrates,
    introduction: "Rust crates in Ganbaru and their licenses. The source code of each crate is at https://crates.io/crates/ followed by its name.",
  },
  npm: {
    readPackages: readShippedNpmPackages,
    introduction: "npm packages in Ganbaru and their licenses. The source code of each package is at https://www.npmjs.com/package/ followed by its name.",
  },
};

const args = process.argv.slice(2);
const isCheck = args.includes("--check");
const requested = args.filter((argument) => argument !== "--check");
const unknown = requested.filter((name) => !(name in REGISTRIES));
if (unknown.length > 0) throw new Error(`Usage: generate-third-party-notices.mjs [--check] [${Object.keys(REGISTRIES).join("|")}]`);

for (const name of requested.length > 0 ? requested : Object.keys(REGISTRIES)) {
  const { introduction, readPackages } = REGISTRIES[name];
  const file = path.join(repositoryDirectory, "third-party-notices", `${name}.txt`);
  const packages = await readPackages();
  const notices = await renderNotices({ introduction, packages });
  if (!isCheck) {
    await writeFile(file, notices, "utf8");
  } else if ((await readFile(file, "utf8")).replaceAll("\r\n", "\n") !== notices) {
    throw new Error(`third-party-notices/${name}.txt is out of date. Run pnpm --dir apps/client run generate:third-party-notices`);
  }
  console.log(`${isCheck ? "Checked" : "Wrote"} the licenses of ${packages.length} ${name} packages`);
}
