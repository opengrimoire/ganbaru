#!/usr/bin/env node

import { spawnSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";

const SCRIPT_DIR = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(SCRIPT_DIR, "..", "..", "..", "..");

/** Workspace crates that are the Tauri shell: the package, the app library, and the Android plugins. */
const SHELL_CRATE = /^(?:ganbaru|ganbaru-tauri-app|ganbaru-mobile-.+)$/u;
/** Tauri itself and the window libraries below it, which tie a service to one interface toolkit. */
const SHELL_ONLY_PACKAGE = /^(?:tauri|tauri-plugin-.+|wry|tao|gtk|webkit2gtk|webview2-com)$/u;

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
  const names = new Map(metadata.packages.map((entry) => [entry.id, entry.name]));
  const nodes = new Map(metadata.resolve.nodes.map((node) => [node.id, node]));
  const violations = [];
  for (const member of metadata.workspace_members) {
    if (SHELL_CRATE.test(names.get(member) ?? member)) continue;
    const parents = new Map([[member, null]]);
    const queue = [member];
    for (const current of queue) {
      const name = names.get(current) ?? current;
      if (SHELL_ONLY_PACKAGE.test(name)) {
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

/** Runs the check against the workspace. */
function main() {
  const result = spawnSync("cargo", ["metadata", "--format-version", "1", "--locked", "--offline"], {
    cwd: REPO_ROOT,
    encoding: "utf8",
    maxBuffer: Number.POSITIVE_INFINITY,
  });
  if (result.status !== 0) throw new Error(`cargo metadata failed: ${result.stderr || result.error?.message}`);
  /** @type {CargoMetadata} */
  const metadata = JSON.parse(result.stdout);
  const violations = tauriBoundaryViolations(metadata);
  if (violations.length > 0) {
    console.error("Only the Tauri shell crates may depend on Tauri or a window library:");
    for (const violation of violations) console.error(`  ${violation}`);
    process.exit(1);
  }
  console.log(`${metadata.workspace_members.length} workspace crates keep Tauri inside the shell.`);
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main();
