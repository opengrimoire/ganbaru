import { readFileSync } from "node:fs";
import path from "node:path";
import { gzipSync } from "node:zlib";

/**
 * @typedef {object} ByteBudget
 * @property {string} name Closure name used in reports and failures.
 * @property {string[]} roots Source module IDs whose emitted chunks start the static closure; the closure is the union.
 * @property {number} maxRawBytes Largest allowed sum of emitted JavaScript bytes in the closure.
 * @property {number} maxGzipBytes Largest allowed sum of per-chunk gzip sizes in the closure.
 */

/**
 * @typedef {object} ClosureBytes
 * @property {number} chunks Number of emitted chunks in the closure.
 * @property {number} rawBytes Sum of emitted chunk bytes.
 * @property {number} gzipBytes Sum of per-chunk gzip sizes at the zlib default level.
 */

/**
 * Validate the `byteBudgets` field of a bundle baseline.
 *
 * A budget is the measured closure plus 0.5 percent, rounded up. Budgets only move down: a step that shrinks a
 * closure lowers its budget to the new measurement plus the same tolerance, and nothing raises one to admit growth.
 *
 * @param {unknown} value Raw `byteBudgets` value from a baseline file.
 * @param {readonly string[]} requiredNames Closure names the contract script measures.
 * @param {string} label Baseline name for error messages.
 * @returns {ByteBudget[]} Validated budgets, one per required name.
 */
export function readByteBudgets(value, requiredNames, label) {
  if (!Array.isArray(value)) throw new Error(`${label} byteBudgets must be an array`);
  const budgets = value.map((item, index) => {
    if (typeof item !== "object" || item === null || Array.isArray(item)) {
      throw new Error(`${label} byteBudgets ${index} must be an object`);
    }
    const { name, roots, maxRawBytes, maxGzipBytes } = item;
    if (typeof name !== "string" || name.length === 0) {
      throw new Error(`${label} byteBudgets ${index} name must be a non-empty string`);
    }
    if (
      !Array.isArray(roots)
      || roots.length === 0
      || roots.some((root) => typeof root !== "string" || root.length === 0)
      || new Set(roots).size !== roots.length
    ) {
      throw new Error(`${label} byteBudgets ${name} roots must be a non-empty array of unique module IDs`);
    }
    for (const [field, bytes] of [["maxRawBytes", maxRawBytes], ["maxGzipBytes", maxGzipBytes]]) {
      if (!Number.isSafeInteger(bytes) || bytes < 1) {
        throw new Error(`${label} byteBudgets ${name} ${field} must be a positive integer`);
      }
    }
    return { name, roots: [...roots], maxRawBytes, maxGzipBytes };
  });
  const names = budgets.map((budget) => budget.name);
  if (new Set(names).size !== names.length) throw new Error(`${label} byteBudgets names must be unique`);
  for (const name of requiredNames) {
    if (!names.includes(name)) throw new Error(`${label} byteBudgets is missing closure: ${name}`);
  }
  for (const name of names) {
    if (!requiredNames.includes(name)) throw new Error(`${label} byteBudgets names an unknown closure: ${name}`);
  }
  return budgets;
}

/**
 * Collect the emitted chunks a set of root modules loads through static imports.
 *
 * @param {readonly string[]} rootModules Source module IDs; each chunk that exposes or contains one is a root chunk.
 * @param {readonly { fileName: string, facadeModuleId?: string | null, imports: readonly string[], modules: readonly string[] }[]} chunks Emitted chunk graph.
 * @returns {{ fileNames: Set<string>, missingRoots: string[], missingChunks: string[] }} The closure, roots no chunk
 * holds, and imported chunk names absent from the graph.
 */
export function staticClosureOfModules(rootModules, chunks) {
  const chunksByFile = new Map(chunks.map((chunk) => [chunk.fileName, chunk]));
  const missingRoots = [];
  const pending = [];
  for (const rootModule of rootModules) {
    const owners = chunks.filter(
      (chunk) => chunk.facadeModuleId === rootModule || chunk.modules.includes(rootModule),
    );
    if (owners.length === 0) missingRoots.push(rootModule);
    pending.push(...owners.map((chunk) => chunk.fileName));
  }
  const fileNames = new Set();
  const missingChunks = [];
  while (pending.length > 0) {
    const fileName = pending.pop();
    if (fileNames.has(fileName)) continue;
    const chunk = chunksByFile.get(fileName);
    if (!chunk) {
      missingChunks.push(fileName);
      continue;
    }
    fileNames.add(fileName);
    pending.push(...chunk.imports);
  }
  return { fileNames, missingRoots, missingChunks };
}

/**
 * Measure every budgeted closure and compare it with its budget.
 *
 * @param {readonly ByteBudget[]} budgets Validated budgets.
 * @param {readonly { fileName: string, facadeModuleId?: string | null, imports: readonly string[], modules: readonly string[] }[]} chunks Emitted chunk graph.
 * @param {string} outputDir Absolute build output directory holding the emitted chunks.
 * @param {string} platform Platform label for failure messages.
 * @returns {{ measured: Record<string, ClosureBytes & { maxRawBytes: number, maxGzipBytes: number }>, failures: string[] }}
 * Measurements for the report and every failure.
 */
export function evaluateByteBudgets(budgets, chunks, outputDir, platform) {
  const sizeOf = chunkSizeReader(outputDir);
  const failures = [];
  const measured = {};
  for (const budget of budgets) {
    const closure = staticClosureOfModules(budget.roots, chunks);
    for (const root of closure.missingRoots) {
      failures.push(`${platform} ${budget.name} byte budget root is absent from all chunks: ${root}`);
    }
    for (const fileName of closure.missingChunks) {
      failures.push(`${platform} ${budget.name} closure references missing chunk: ${fileName}`);
    }
    measured[budget.name] = {
      ...closureBytes(closure.fileNames, sizeOf),
      maxRawBytes: budget.maxRawBytes,
      maxGzipBytes: budget.maxGzipBytes,
    };
  }
  failures.push(...byteBudgetFailures(budgets, measured, platform));
  return { measured, failures };
}

/**
 * Create a cached reader of emitted chunk sizes under one build output directory.
 *
 * @param {string} outputDir Absolute build output directory; chunk file names are relative to it.
 * @returns {(fileName: string) => { rawBytes: number, gzipBytes: number }} Size of one emitted chunk.
 */
export function chunkSizeReader(outputDir) {
  const cache = new Map();
  return (fileName) => {
    const cached = cache.get(fileName);
    if (cached) return cached;
    const bytes = readFileSync(path.join(outputDir, fileName));
    const size = { rawBytes: bytes.byteLength, gzipBytes: gzipSync(bytes).byteLength };
    cache.set(fileName, size);
    return size;
  };
}

/**
 * Sum the emitted bytes of a set of chunks.
 *
 * Gzip is measured per chunk because each chunk is a separate file and request; the sum is what a cold load
 * transfers or reads.
 *
 * @param {Iterable<string>} chunkFileNames Chunk file names of the closure, without duplicates.
 * @param {(fileName: string) => { rawBytes: number, gzipBytes: number }} sizeOf Chunk size reader.
 * @returns {ClosureBytes} Totals for the closure.
 */
export function closureBytes(chunkFileNames, sizeOf) {
  let chunks = 0;
  let rawBytes = 0;
  let gzipBytes = 0;
  for (const fileName of new Set(chunkFileNames)) {
    const size = sizeOf(fileName);
    chunks += 1;
    rawBytes += size.rawBytes;
    gzipBytes += size.gzipBytes;
  }
  return { chunks, rawBytes, gzipBytes };
}

/**
 * Compare measured closures with their budgets.
 *
 * @param {readonly ByteBudget[]} budgets Validated budgets.
 * @param {Readonly<Record<string, ClosureBytes>>} measured Measured closures by name.
 * @param {string} platform Platform label for failure messages.
 * @returns {string[]} One failure per exceeded budget or missing measurement.
 */
export function byteBudgetFailures(budgets, measured, platform) {
  const failures = [];
  for (const budget of budgets) {
    const closure = measured[budget.name];
    if (!closure) {
      failures.push(`${platform} ${budget.name} closure was not measured`);
      continue;
    }
    if (closure.rawBytes > budget.maxRawBytes) {
      failures.push(
        `${platform} ${budget.name} closure is ${closure.rawBytes} bytes, budget allows ${budget.maxRawBytes}`,
      );
    }
    if (closure.gzipBytes > budget.maxGzipBytes) {
      failures.push(
        `${platform} ${budget.name} closure is ${closure.gzipBytes} gzip bytes, budget allows ${budget.maxGzipBytes}`,
      );
    }
  }
  return failures;
}
