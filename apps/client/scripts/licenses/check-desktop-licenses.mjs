#!/usr/bin/env node

import path from "node:path";
import { repositoryDirectory } from "../codegen/dependency-manifests.mjs";
import { chooseLicenses, licenseExpression } from "./license-policy.mjs";
import { readShippedCrates } from "./shipped-packages.mjs";

/** The platforms of the GPUI desktop app. */
const DESKTOP_TARGETS = ["x86_64-unknown-linux-gnu", "x86_64-pc-windows-msvc"];

/** The app does not ship yet, so the check only refuses licenses and writes no notices. */
const crates = await readShippedCrates(path.join(repositoryDirectory, "apps", "desktop"), DESKTOP_TARGETS);
const refused = crates.filter(({ name, license }) => !license || !chooseLicenses(name, licenseExpression(license)));
if (refused.length > 0) {
  console.error("These crates of the desktop app have no license that fits AGPL-3.0:");
  for (const { name, license } of refused) console.error(`  ${name}: ${license || "no license field"}`);
  process.exit(1);
}
console.log(`${crates.length} crates of the desktop app have a compatible license.`);
