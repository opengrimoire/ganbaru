import { execFile } from "node:child_process";
import { readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { promisify } from "node:util";
import {
  comparePackageNames,
  npmPackageDirectories,
  readNpmDependencyNames,
  repositoryDirectory,
} from "./dependency-manifests.mjs";

const outputPath = path.join(
  repositoryDirectory,
  "apps/client/src/lib/vault/dependency-credits.generated.ts",
);
const CARGO_METADATA_MAX_BYTES = 256 * 1024 * 1024;
const TAURI_AUTHORS = ["Tauri Programme within The Commons Conservancy"];
const OBJC2_AUTHORS = ["Mads Marquart"];
const TAILWIND_AUTHORS = ["Tailwind Labs, Inc."];
const WINDOWS_AUTHORS = ["Microsoft Corporation"];

/**
 * Authors of the crates whose manifest names none: the copyright holders in their license files, or, without one, the
 * authors an earlier version of the crate or its sibling crates name. They are not the crates.io publishers, who are often
 * release maintainers or bots.
 */
const crateAuthors = new Map([
  ["axum", ["axum Contributors"]],
  ["chrono", ["Kang Seonghoon and contributors"]],
  ["landlock", ["Mickaël Salaün"]],
  ["objc2-app-kit", OBJC2_AUTHORS],
  ["objc2-core-foundation", OBJC2_AUTHORS],
  ["objc2-foundation", OBJC2_AUTHORS],
  ["objc2-web-kit", OBJC2_AUTHORS],
  ["rcgen", ["est31 and contributors"]],
  ["ring", ["Brian Smith"]],
  ["rmcp", ["Model Context Protocol, a Series of LF Projects, LLC"]],
  ["rodio", ["The Rodio Project Contributors"]],
  ["rustls", ["Joseph Birr-Pixton"]],
  ["serde_json", ["Erick Tryzelaar", "David Tolnay"]],
  ["tokio-rustls", ["quininer kel"]],
  ["webkit2gtk", ["Antoni Boucher", "The Gtk-rs Project Developers", ...TAURI_AUTHORS]],
  ["webview2-com", ["Bill Avery"]],
  ["windows", WINDOWS_AUTHORS],
  ["windows-registry", WINDOWS_AUTHORS],
]);

/** Authors of the npm packages whose manifest names none or names a different one than their license file. */
const npmAuthors = new Map([
  ["@fontsource-variable/inter", ["The Inter Project Authors"]],
  ["@pierre/diffs", ["Pierre Computer Company"]],
  ["@sveltejs/vite-plugin-svelte", ["Svelte Contributors"]],
  ["@tailwindcss/language-server", TAILWIND_AUTHORS],
  ["@tailwindcss/vite", TAILWIND_AUTHORS],
  ["@tauri-apps/api", TAURI_AUTHORS],
  ["@tauri-apps/cli", TAURI_AUTHORS],
  ["@tauri-apps/plugin-opener", TAURI_AUTHORS],
  ["@types/node", ["DefinitelyTyped contributors"]],
  ["@xterm/xterm", ["The xterm.js authors"]],
  ["jsdom", ["Elijah Insua"]],
  ["svelte", ["Svelte Contributors"]],
  ["tailwindcss", TAILWIND_AUTHORS],
  ["turbo", ["Vercel, Inc."]],
]);

/** Removes the email and web addresses manifests put after an author's name. */
function authorName(author) {
  return author.replace(/\s*(?:<[^>]*>|\([^)]*\))/gu, "").trim();
}

/** Writes older and informal license fields as the SPDX expression they mean. */
function licenseExpression(license) {
  return license
    .replace(/^\((.*)\)$/u, "$1")
    .replaceAll("/", " OR ")
    .replace(/^apache-2\.0$/u, "Apache-2.0");
}

function credit(name, authors, license) {
  const names = authors.map(authorName).filter(Boolean);
  if (names.length === 0) throw new Error(`${name} names no author. Add it to the authors in this script.`);
  if (typeof license !== "string" || !license) throw new Error(`${name} names no license.`);
  return { name, authors: names, license: licenseExpression(license) };
}

async function readCrateCredits() {
  const { stdout } = await promisify(execFile)(
    "cargo",
    ["metadata", "--format-version", "1", "--locked"],
    { cwd: repositoryDirectory, maxBuffer: CARGO_METADATA_MAX_BYTES },
  );
  const metadata = JSON.parse(stdout);
  const workspaceIds = new Set(metadata.workspace_members);
  const directIds = new Set(metadata.resolve.nodes
    .filter((node) => workspaceIds.has(node.id))
    .flatMap((node) => node.deps.map((dependency) => dependency.pkg))
    .filter((id) => !workspaceIds.has(id)));
  const credits = new Map();
  for (const entry of metadata.packages) {
    if (!directIds.has(entry.id)) continue;
    credits.set(entry.name, credit(entry.name, crateAuthors.get(entry.name) ?? entry.authors, entry.license));
  }
  return [...credits.values()];
}

async function readNpmCredits() {
  const credits = new Map();
  for (const directory of npmPackageDirectories) {
    for (const name of await readNpmDependencyNames(directory)) {
      const manifest = JSON.parse(await readFile(path.join(directory, "node_modules", name, "package.json"), "utf8"));
      const author = typeof manifest.author === "string" ? manifest.author : manifest.author?.name;
      credits.set(name, credit(name, npmAuthors.get(name) ?? (author ? [author] : []), manifest.license));
    }
  }
  return [...credits.values()];
}

function renderCredits(constant, comment, credits) {
  const rows = credits
    .toSorted((left, right) => comparePackageNames(left.name, right.name))
    .map(({ name, authors, license }) => (
      `  { name: ${JSON.stringify(name)}, authors: ${JSON.stringify(authors).replaceAll('","', '", "')}, license: ${JSON.stringify(license)} },`
    ));
  return `/** ${comment} */\nexport const ${constant}: readonly DependencyCredit[] = [\n${rows.join("\n")}\n];\n`;
}

const crates = await readCrateCredits();
const packages = await readNpmCredits();
await writeFile(outputPath, [
  "// Generated by scripts/codegen/generate-dependency-credits.mjs from the Cargo and npm manifests.",
  'import type { DependencyCredit } from "./dependency-credits";',
  "",
  renderCredits("RUST_DEPENDENCY_CREDITS", "The external crates that Ganbaru's own crates depend on directly.", crates),
  renderCredits("NPM_DEPENDENCY_CREDITS", "The npm packages that Ganbaru's manifests name directly.", packages),
].join("\n"));
console.log(`Wrote credits for ${crates.length} crates and ${packages.length} npm packages.`);
