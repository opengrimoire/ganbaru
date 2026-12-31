import { readdir, readFile } from "node:fs/promises";
import path from "node:path";

/** The annotation that Tauri's consumer rules keep through release minification. */
export const INVOKE_ARG_ANNOTATION = "@InvokeArg";

const CLASS_DECLARATION = /^((?:@[\w.]+(?:\([^)]*\))?\s+)*)((?:internal|private|public|data|open)\s+)*class\s+(\w+)/u;
const PROPERTY_DECLARATION = /^\s+(?:lateinit\s+)?va[lr]\s+\w+\s*:\s*([^=]+)/u;
const TYPE_NAME = /\b[A-Z]\w*/gu;

/**
 * Read the top-level classes of a Kotlin source with the types that their properties name.
 *
 * @param {string} source Kotlin source text.
 * @returns {Array<{ name: string, annotated: boolean, propertyTypes: string[] }>} One entry per class.
 */
export function kotlinClasses(source) {
  const classes = [];
  let pendingAnnotation = false;
  let current = null;
  for (const line of source.split("\n")) {
    if (line.startsWith(INVOKE_ARG_ANNOTATION)) {
      pendingAnnotation = true;
      if (line.trim() === INVOKE_ARG_ANNOTATION) continue;
    }
    const declaration = CLASS_DECLARATION.exec(line);
    if (declaration) {
      current = { name: declaration[3], annotated: pendingAnnotation, propertyTypes: [] };
      classes.push(current);
      pendingAnnotation = false;
      continue;
    }
    if (line.startsWith("}")) {
      current = null;
      continue;
    }
    if (line.trim() !== "" && !line.startsWith("@")) pendingAnnotation = false;
    const property = current ? PROPERTY_DECLARATION.exec(line) : null;
    if (property) current.propertyTypes.push(...(property[1].match(TYPE_NAME) ?? []));
  }
  return classes;
}

/**
 * Report plugin argument classes that release minification would rename.
 *
 * Tauri reads command arguments into a class by property name. Its consumer rules keep only the
 * classes that carry the annotation, so a class that an argument class holds needs it too.
 *
 * @param {string} source Kotlin source text.
 * @param {string} label Name of the source in failure messages.
 * @returns {string[]} Contract failures, empty when every reachable class carries the annotation.
 */
export function invokeArgFailures(source, label) {
  const classes = new Map(kotlinClasses(source).map((entry) => [entry.name, entry]));
  const failures = [];
  const visited = new Set();
  const pending = [...classes.values()].filter((entry) => entry.annotated).map((entry) => entry.name);
  while (pending.length > 0) {
    const name = pending.pop();
    if (visited.has(name)) continue;
    visited.add(name);
    for (const typeName of classes.get(name).propertyTypes) {
      const nested = classes.get(typeName);
      if (!nested || visited.has(typeName)) continue;
      if (!nested.annotated) {
        failures.push(`${label}: ${typeName}, which ${name} holds, must carry ${INVOKE_ARG_ANNOTATION}`);
      }
      pending.push(typeName);
    }
  }
  return failures;
}

/** List the Kotlin files below a directory. */
async function kotlinFiles(directory) {
  const entries = await readdir(directory, { withFileTypes: true });
  const nested = await Promise.all(
    entries.map(async (entry) => {
      const entryPath = path.join(directory, entry.name);
      if (entry.isDirectory()) return kotlinFiles(entryPath);
      return entry.isFile() && entry.name.endsWith(".kt") ? [entryPath] : [];
    }),
  );
  return nested.flat();
}

/**
 * Check the argument classes of every Android plugin crate.
 *
 * @param {string} cratesDirectory The workspace `crates` directory.
 * @returns {Promise<string[]>} Contract failures across all plugin sources.
 */
export async function pluginInvokeArgFailures(cratesDirectory) {
  const crates = (await readdir(cratesDirectory, { withFileTypes: true }))
    .filter((entry) => entry.isDirectory() && entry.name.startsWith("ganbaru-mobile-"))
    .map((entry) => entry.name)
    .sort();
  const failures = [];
  for (const crate of crates) {
    const sourceDirectory = path.join(cratesDirectory, crate, "android", "src", "main");
    let files;
    try {
      files = await kotlinFiles(sourceDirectory);
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      throw new Error(`read Android plugin sources of ${crate}: ${message}`);
    }
    for (const file of files.sort()) {
      const source = await readFile(file, "utf8");
      if (!source.includes(INVOKE_ARG_ANNOTATION)) continue;
      failures.push(...invokeArgFailures(source, path.relative(cratesDirectory, file)));
    }
  }
  return failures;
}
