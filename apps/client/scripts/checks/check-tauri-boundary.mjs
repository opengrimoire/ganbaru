#!/usr/bin/env node

import { spawnSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const SCRIPT_DIR = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(SCRIPT_DIR, "..", "..", "..", "..");

/** Workspace crates that are the Tauri shell: the package, the app library, and the Android plugins. */
const SHELL_CRATE = /^(?:ganbaru|ganbaru-tauri-app|ganbaru-mobile-.+)$/u;
/** Tauri itself and the window libraries below it, which tie a service to one interface toolkit. */
const SHELL_ONLY_PACKAGE = /^(?:tauri|tauri-plugin-.+|wry|tao|gtk|webkit2gtk|webview2-com)$/u;

/** GPUI and the packages that build on it. */
const GPUI_PACKAGE = /^gpui(?:[-_].+)?$/u;
/** The separate workspace of the GPUI desktop app. */
const DESKTOP_ROOT = "apps/desktop";

/**
 * The part of `cargo metadata` output that the check reads.
 *
 * @typedef {{
 *   packages: { id: string, name: string }[],
 *   workspace_members: string[],
 *   resolve: { nodes: { id: string, deps: { pkg: string, dep_kinds: { kind: string | null }[] }[] }[] },
 * }} CargoMetadata
 */

/**
 * Reports crates outside the shell that depend on Tauri or a window library, directly or through
 * another package, on any target. Development dependencies count only for the crate that names them.
 *
 * @param {CargoMetadata} metadata Resolved dependency graph for all targets.
 * @returns {string[]} One shortest dependency path for each violating crate and forbidden package.
 */
export function tauriBoundaryViolations(metadata) {
  return reachedPackageViolations(metadata, (name) => !SHELL_CRATE.test(name), SHELL_ONLY_PACKAGE);
}

/**
 * Reports crates of the desktop workspace that reach a Tauri package, and logic crates that reach GPUI.
 *
 * @param {CargoMetadata} metadata Resolved dependency graph of the desktop workspace.
 * @param {string[]} drawingCrates Names of the crates that may draw with GPUI.
 * @returns {string[]} One shortest dependency path for each violation.
 */
export function desktopGraphViolations(metadata, drawingCrates) {
  return [
    ...reachedPackageViolations(metadata, () => true, SHELL_ONLY_PACKAGE),
    ...reachedPackageViolations(metadata, () => true, SHELL_CRATE),
    ...reachedPackageViolations(metadata, (name) => !drawingCrates.includes(name), GPUI_PACKAGE),
  ];
}

/**
 * Reports manifests of the desktop workspace that name a Tauri shell package, and logic crates that
 * name GPUI. It reads text, so that the root checks need neither the toolchain nor the packages of that workspace.
 *
 * @param {{ path: string, text: string }[]} manifests Repository-relative `Cargo.toml` files.
 * @returns {string[]} Violations.
 */
export function desktopManifestViolations(manifests) {
  const violations = [];
  for (const { path: manifest, text } of manifests) {
    const isLogicCrate = manifest.startsWith(`${DESKTOP_ROOT}/crates/`);
    for (const name of new Set(dependencyNames(text))) {
      if (SHELL_CRATE.test(name) || SHELL_ONLY_PACKAGE.test(name)) violations.push(`${manifest} names the Tauri shell package ${name}`);
      if (isLogicCrate && GPUI_PACKAGE.test(name)) violations.push(`${manifest} names ${name}, but only the app package may draw`);
    }
  }
  return violations;
}

/**
 * Lists the packages that a manifest names in its dependency tables, by key and by `package` rename.
 *
 * @param {string} manifest Text of `Cargo.toml`.
 * @returns {string[]} Package names.
 */
function dependencyNames(manifest) {
  const names = [];
  let inTable = false;
  for (const line of manifest.split("\n")) {
    const header = line.match(/^\s*\[+([^\]]+)\]+/u)?.[1];
    if (header !== undefined) {
      inTable = /(?:^|\.)(?:dev-|build-)?dependencies$/u.test(header);
      const named = header.match(/(?:^|\.)(?:dev-|build-)?dependencies\.["']?([\w-]+)/u)?.[1];
      if (named !== undefined) names.push(named);
      continue;
    }
    const renamed = line.match(/\bpackage\s*=\s*["']([\w-]+)["']/u)?.[1];
    if (renamed !== undefined) names.push(renamed);
    const key = inTable ? line.match(/^\s*["']?([\w-]+)["']?\s*[.=]/u)?.[1] : undefined;
    if (key !== undefined) names.push(key);
  }
  return names;
}

/**
 * Finds the shortest path from each checked workspace crate to each forbidden package.
 *
 * @param {CargoMetadata} metadata Resolved dependency graph for all targets.
 * @param {(name: string) => boolean} isChecked Whether the rule applies to a workspace crate.
 * @param {RegExp} forbidden Names of the packages that a checked crate must not reach.
 * @returns {string[]} Dependency paths.
 */
function reachedPackageViolations(metadata, isChecked, forbidden) {
  const names = new Map(metadata.packages.map((entry) => [entry.id, entry.name]));
  const nodes = new Map(metadata.resolve.nodes.map((node) => [node.id, node]));
  const violations = [];
  for (const member of metadata.workspace_members) {
    if (!isChecked(names.get(member) ?? member)) continue;
    const parents = new Map([[member, null]]);
    const queue = [member];
    for (const current of queue) {
      const name = names.get(current) ?? current;
      if (forbidden.test(name)) {
        violations.push(dependencyPath(current, parents, names));
        continue;
      }
      for (const dependency of nodes.get(current)?.deps ?? []) {
        const followed = current === member || dependency.dep_kinds.some(({ kind }) => kind !== "dev");
        if (!followed || parents.has(dependency.pkg)) continue;
        parents.set(dependency.pkg, current);
        queue.push(dependency.pkg);
      }
    }
  }
  return violations;
}

/**
 * Names the packages from a workspace crate to a forbidden package.
 *
 * @param {string} target Forbidden package identifier.
 * @param {Map<string, string | null>} parents Search tree from the workspace crate.
 * @param {Map<string, string>} names Package names by identifier.
 * @returns {string} The path, such as `ganbaru-example -> helper -> tauri`.
 */
function dependencyPath(target, parents, names) {
  const steps = [];
  for (let current = target; current !== null; current = parents.get(current) ?? null) {
    steps.unshift(names.get(current) ?? current);
  }
  return steps.join(" -> ");
}

/**
 * Reads the resolved dependency graph of a workspace for all targets.
 *
 * @param {string} directory Workspace folder, which also selects the toolchain.
 * @returns {CargoMetadata}
 */
function readMetadata(directory) {
  const result = spawnSync("cargo", ["metadata", "--format-version", "1", "--locked", "--offline"], {
    cwd: directory,
    encoding: "utf8",
    maxBuffer: Number.POSITIVE_INFINITY,
  });
  if (result.status !== 0) throw new Error(`cargo metadata failed: ${result.stderr || result.error?.message}`);
  return JSON.parse(result.stdout);
}

/** Reads the manifests of the desktop workspace as text. */
function readDesktopManifests() {
  const members = readdirSync(path.join(REPO_ROOT, DESKTOP_ROOT), { recursive: true, withFileTypes: true })
    .filter((entry) => entry.isFile() && entry.name === "Cargo.toml")
    .map((entry) => path.relative(REPO_ROOT, path.join(entry.parentPath, entry.name)).replaceAll(path.sep, "/"))
    .filter((manifest) => !manifest.startsWith(`${DESKTOP_ROOT}/target/`));
  return members.map((manifest) => ({ path: manifest, text: readFileSync(path.join(REPO_ROOT, manifest), "utf8") }));
}

/**
 * Stops with the violations, if there are any.
 *
 * @param {string} rule What the violations break.
 * @param {string[]} violations
 */
function refuse(rule, violations) {
  if (violations.length === 0) return;
  console.error(`${rule}:`);
  for (const violation of violations) console.error(`  ${violation}`);
  process.exit(1);
}

/** Checks the root workspace, and the manifests of the desktop workspace as text. */
function checkRoot() {
  const metadata = readMetadata(REPO_ROOT);
  refuse("Only the Tauri shell crates may depend on Tauri or a window library", tauriBoundaryViolations(metadata));
  if (existsSync(path.join(REPO_ROOT, DESKTOP_ROOT))) {
    refuse("The desktop workspace keeps Tauri out, and GPUI in its app package", desktopManifestViolations(readDesktopManifests()));
  }
  console.log(`${metadata.workspace_members.length} workspace crates keep Tauri inside the shell.`);
}

/** Checks the resolved graph of the desktop workspace, which needs its own toolchain. */
function checkDesktop() {
  const metadata = readMetadata(path.join(REPO_ROOT, DESKTOP_ROOT));
  refuse("The desktop workspace keeps Tauri out, and GPUI in its app package", desktopGraphViolations(metadata, ["ganbaru-desktop"]));
  console.log(`${metadata.workspace_members.length} desktop crates keep Tauri out and GPUI in the app package.`);
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  if (process.argv[2] === "--desktop") checkDesktop();
  else checkRoot();
}
