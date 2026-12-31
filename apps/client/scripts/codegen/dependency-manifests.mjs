import { readdir, readFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

/** The repository root, which holds the Cargo workspace and the root npm manifest. */
export const repositoryDirectory = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../../..");

/** The folders whose `package.json` names npm dependencies, with their `node_modules` beside it. */
export const npmPackageDirectories = [
  path.join(repositoryDirectory, "apps", "client"),
  repositoryDirectory,
];

/** The folder of third-party source that the repository keeps exact copies of, one folder per crate. */
export const vendoredDirectory = path.join(repositoryDirectory, "third-party");

/** Orders package names the same way on every machine. */
export function comparePackageNames(left, right) {
  if (left === right) return 0;
  return left < right ? -1 : 1;
}

/**
 * Lists the direct dependencies one npm manifest declares, for the app and for its development.
 *
 * @param {string} packageDirectory
 * @returns {Promise<string[]>}
 */
export async function readNpmDependencyNames(packageDirectory) {
  const manifest = JSON.parse(await readFile(path.join(packageDirectory, "package.json"), "utf8"));
  return Object.keys({ ...manifest.dependencies, ...manifest.devDependencies });
}

/**
 * Lists the crates whose source the repository keeps a copy of.
 *
 * @returns {Promise<Set<string>>}
 */
export async function readVendoredCrateNames() {
  const entries = await readdir(vendoredDirectory, { withFileTypes: true });
  return new Set(entries.filter((entry) => entry.isDirectory()).map((entry) => entry.name));
}

/**
 * Lists the external crates that the workspace crates depend on directly, on every platform.
 *
 * @param {string} lockfile Text of `Cargo.lock`, where only workspace and vendored crates have no `source`.
 * @param {ReadonlySet<string>} vendored Names of the crates whose source the repository keeps a copy of.
 * @returns {string[]}
 */
export function directCrateNames(lockfile, vendored = new Set()) {
  const packages = lockfile.split("[[package]]").slice(1).map((block) => ({
    name: /^name = "([^"]+)"/mu.exec(block)?.[1],
    source: /^source = /mu.test(block),
    // An entry is `name`, or `name version` when the lockfile holds several versions.
    dependencies: [...(/^dependencies = \[([^\]]*)\]/mu.exec(block)?.[1] ?? "").matchAll(/"([^" ]+)[^"]*"/gu)]
      .map((match) => match[1]),
  }));
  const workspaceCrates = packages.filter((entry) => !entry.source && !vendored.has(entry.name));
  const workspaceNames = new Set(workspaceCrates.map((entry) => entry.name));
  const names = new Set(workspaceCrates.flatMap((entry) => entry.dependencies));
  return [...names].filter((name) => !workspaceNames.has(name)).sort(comparePackageNames);
}

/**
 * Reads the names in the authors of a manifest, without the email and web addresses that can follow each name.
 * One author field can hold several names between semicolons.
 *
 * @param {readonly string[]} authors
 * @returns {string[]}
 */
export function authorNames(authors) {
  return authors
    .flatMap((author) => author.split(";"))
    .map((author) => author.replace(/\s*(?:<[^>]*>|\([^)]*\)|\S+@\S+)/gu, "").trim())
    .filter(Boolean);
}

/**
 * Reads the author of an npm manifest, which can be text or an object.
 *
 * @param {{ author?: string | { name?: string } }} manifest
 * @returns {string[]}
 */
export function npmManifestAuthors({ author }) {
  const name = typeof author === "string" ? author : author?.name;
  return name ? [name] : [];
}
