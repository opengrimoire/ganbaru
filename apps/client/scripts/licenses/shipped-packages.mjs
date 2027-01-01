import { execFile } from "node:child_process";
import { existsSync } from "node:fs";
import { readFile, realpath } from "node:fs/promises";
import path from "node:path";
import { promisify } from "node:util";
import { authorNames, npmManifestAuthors, npmPackageDirectories, repositoryDirectory, vendoredDirectory } from "../codegen/dependency-manifests.mjs";

/**
 * A package whose code reaches users, with the authors its manifest names, if any.
 *
 * @typedef {{ name: string, authors: readonly string[], license: string, directory: string }} ShippedPackage
 */

/** The Rust targets of the desktop app, the Android app, and the server binaries. */
const RELEASE_TARGETS = [
  "x86_64-unknown-linux-gnu",
  "x86_64-pc-windows-msvc",
  "aarch64-linux-android",
  "x86_64-unknown-linux-musl",
  "aarch64-unknown-linux-musl",
];
const CARGO_METADATA_LIMIT_BYTES = 256 * 1024 * 1024;

/** Development dependencies of the client that only build or test it. Any other one counts as shipped. */
const NPM_TOOLS = new Set([
  "@sveltejs/vite-plugin-svelte",
  "@tailwindcss/language-server",
  "@tailwindcss/vite",
  "@tauri-apps/cli",
  "@types/node",
  "@vitest/coverage-v8",
  "jsdom",
  "svelte-check",
  "typescript",
  "vite",
  "vitest",
]);

/** Whether a package is third-party source that the repository keeps a copy of. */
function isVendored(entry) {
  return !path.relative(vendoredDirectory, entry.manifest_path).startsWith("..");
}

/** Reads the crates that one target of a workspace compiles into a binary. The dependencies of a procedural macro only run in the compiler. */
async function readTargetCrates(workspaceDirectory, target) {
  const { stdout } = await promisify(execFile)(
    "cargo",
    ["metadata", "--format-version", "1", "--locked", "--filter-platform", target],
    { cwd: workspaceDirectory, maxBuffer: CARGO_METADATA_LIMIT_BYTES },
  );
  const metadata = JSON.parse(stdout);
  const nodes = new Map(metadata.resolve.nodes.map((node) => [node.id, node]));
  const packages = new Map(metadata.packages.map((entry) => [entry.id, entry]));
  const reached = new Set();
  const pending = [...metadata.workspace_members];
  while (pending.length > 0) {
    const id = pending.pop();
    if (reached.has(id)) continue;
    reached.add(id);
    if (packages.get(id).targets.some((entry) => entry.kind.includes("proc-macro"))) continue;
    for (const dependency of nodes.get(id).deps) {
      if (dependency.dep_kinds.some((entry) => entry.kind === null)) pending.push(dependency.pkg);
    }
  }
  return [...reached].map((id) => packages.get(id)).filter((entry) => entry.source || isVendored(entry));
}

/**
 * Reads the crates that a workspace ships, by default the root workspace with all its release targets.
 *
 * @param {string} [workspaceDirectory]
 * @param {readonly string[]} [targets]
 * @returns {Promise<ShippedPackage[]>}
 */
export async function readShippedCrates(workspaceDirectory = repositoryDirectory, targets = RELEASE_TARGETS) {
  const crates = (await Promise.all(targets.map((target) => readTargetCrates(workspaceDirectory, target)))).flat();
  return [...new Map(crates.map((entry) => [entry.id, entry])).values()].map((entry) => ({
    name: entry.name,
    authors: authorNames(entry.authors),
    license: entry.license ?? "",
    directory: path.dirname(entry.manifest_path),
  }));
}

/** Finds an installed package the way Node does, from the folder that asks for it upwards. */
async function findNpmPackage(name, fromDirectory) {
  for (let directory = fromDirectory; ; directory = path.dirname(directory)) {
    const candidate = path.join(directory, "node_modules", name);
    if (existsSync(path.join(candidate, "package.json"))) return realpath(candidate);
    if (directory === path.dirname(directory)) throw new Error(`${name} is not installed, needed by ${fromDirectory}`);
  }
}

/** @returns {Promise<ShippedPackage[]>} */
export async function readShippedNpmPackages() {
  const [clientDirectory] = npmPackageDirectories;
  const readManifest = async (directory) => JSON.parse(await readFile(path.join(directory, "package.json"), "utf8"));
  const client = await readManifest(clientDirectory);
  const roots = [...Object.keys(client.dependencies), ...Object.keys(client.devDependencies).filter((name) => !NPM_TOOLS.has(name))];
  const shipped = new Map();
  const pending = roots.map((name) => ({ name, from: clientDirectory }));
  while (pending.length > 0) {
    const { name, from } = pending.pop();
    const directory = await findNpmPackage(name, from);
    if (shipped.has(directory)) continue;
    const manifest = await readManifest(directory);
    shipped.set(directory, {
      name: manifest.name,
      authors: authorNames(npmManifestAuthors(manifest)),
      license: manifest.license ?? "",
      directory,
    });
    for (const dependency of Object.keys(manifest.dependencies ?? {})) pending.push({ name: dependency, from: directory });
  }
  return [...shipped.values()];
}
