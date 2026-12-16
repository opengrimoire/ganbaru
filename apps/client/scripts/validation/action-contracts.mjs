#!/usr/bin/env node
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { dirname, isAbsolute, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

/**
 * Runs the action contracts on a seeded vault and compares two of their reports.
 *
 * The actions live in the Tauri app's test code (`scale_guards/action_contracts.rs`), so `run`
 * drives their ignored entry test through environment variables. It writes
 * `<target>/action-contracts/<profile>-<label>.json`. `compare` prints every action of two
 * reports with the ratio of the second over the first. Two reports of one profile list each
 * action whose counts differ and fail when there is one, which checks that a run repeats. SQLite
 * steps alone may drift a little, which is listed as a note. A run of one named action writes a
 * report with that action only, which compares with another report of the same action.
 *
 * `GANBARU_VALIDATE_PROFILE=low-memory` builds with one Cargo job.
 */

const USAGE = `Usage:
  pnpm -w run action-contracts -- run <tiny | y1 | y4> [label] [action]
  pnpm -w run action-contracts -- compare [<report> <report>]
The label is letters, digits, dots, and dashes; it defaults to "latest". An action name runs that action alone. Without reports, compare reads the latest y1 and y4.`;

const PROFILES = ["tiny", "y1", "y4"];
const DEFAULT_LABEL = "latest";
const ENTRY_TEST =
  "scale_guards::action_contracts::write_action_contract_report_from_the_environment";
const CARGO_JOBS = { standard: 4, "low-memory": 1 };
const REPORT_FORMAT_VERSION = 2;

/** The cost columns of a report that do not depend on the speed of the machine. */
export const COUNT_COLUMNS = [
  "statements",
  "rowsFetched",
  "writeTransactions",
  "vmSteps",
  "databaseBytesRead",
  "responseBytes",
  "responseRows",
];
/**
 * The columns a repeated run must match. Bytes read are left out: the product writes rows under
 * random ids, so a repeat places them on other index pages and reads a few pages more or less.
 */
const REPEATED_COLUMNS = COUNT_COLUMNS.filter((column) => column !== "databaseBytesRead");
/**
 * The share of its SQLite steps an action may drift by between two runs. Every other repeated
 * column must match exactly.
 */
export const STEP_DRIFT_LIMIT = 0.0001;
/** The cost two profiles are compared by: it covers rows a statement reads and discards. */
const RATIO_COLUMN = "vmSteps";
/** The action that plans the Android notifications of the year ahead. */
const RECONCILE = "android-notification-reconcile";
/** The largest growth a window-bounded action may show between the profiles. */
export const RATIO_LIMIT = 1.25;

const repoRoot = resolve(dirname(fileURLToPath(import.meta.url)), "../../../..");

export class UsageError extends Error {}

/**
 * @typedef {object} PassCost
 * @property {number} statements
 * @property {number} rowsFetched
 * @property {number} writeTransactions
 * @property {number} vmSteps
 * @property {number} databaseBytesRead
 * @property {number} responseBytes
 * @property {number} responseRows
 */

/**
 * @typedef {object} ActionReport
 * @property {string} id
 * @property {boolean} windowBounded
 * @property {string} rowsAre
 * @property {boolean} wallClock
 * @property {PassCost} cost
 * @property {PassCost} firstCost
 * @property {number} medianMs
 * @property {{ name: string, writeTransactions: number }[]} calls
 * @property {Record<string, number>} facts
 */

/**
 * @typedef {object} Report
 * @property {number} formatVersion
 * @property {string} profile
 * @property {{ version: number, seed: string, anchor: string }} seed
 * @property {ActionReport[]} actions
 */

/**
 * The value of `second` over `first`. Two zeros did not grow, and growth from zero has no finite
 * ratio.
 * @param {number} first
 * @param {number} second
 * @returns {number}
 */
export function ratio(first, second) {
  if (first === 0) return second === 0 ? 1 : Number.POSITIVE_INFINITY;
  return second / first;
}

/**
 * Check that two reports measured the same seeded data and the same actions.
 * @param {Report} first
 * @param {Report} second
 */
export function requireComparable(first, second) {
  for (const report of [first, second]) {
    if (report.formatVersion !== REPORT_FORMAT_VERSION) {
      throw new UsageError(
        `a ${report.profile} report has format version ${report.formatVersion}, not ${REPORT_FORMAT_VERSION}`,
      );
    }
  }
  for (const field of /** @type {const} */ (["version", "seed", "anchor"])) {
    if (first.seed[field] !== second.seed[field]) {
      throw new UsageError(
        `the reports read different seeded vaults: ${field} ${first.seed[field]} and ${second.seed[field]}`,
      );
    }
  }
  const ids = (/** @type {Report} */ report) => report.actions.map((action) => action.id).join(", ");
  if (ids(first) !== ids(second)) throw new UsageError("the reports cover different actions");
}

/**
 * Every count that must repeat and moved between two reports, as one line each. A step count
 * that moved within the drift limit is a note, anything else is a difference.
 * @param {Report} first
 * @param {Report} second
 * @returns {{ differences: string[], notes: string[] }}
 */
export function countDifferences(first, second) {
  /** @type {string[]} */
  const differences = [];
  /** @type {string[]} */
  const notes = [];
  first.actions.forEach((action, index) => {
    const other = second.actions[index];
    for (const pass of /** @type {const} */ (["firstCost", "cost"])) {
      for (const column of REPEATED_COLUMNS) {
        const [a, b] = [action[pass][column], other[pass][column]];
        if (a === b) continue;
        const drifted =
          column === "vmSteps" && Math.abs(a - b) <= STEP_DRIFT_LIMIT * Math.max(a, b);
        (drifted ? notes : differences).push(`${action.id} ${pass}.${column}: ${a} and ${b}`);
      }
    }
  });
  return { differences, notes };
}

/**
 * The window-bounded actions whose cost grew past the limit, worst first.
 * @param {Report} first
 * @param {Report} second
 * @returns {{ id: string, ratio: number }[]}
 */
export function growingActions(first, second) {
  return first.actions
    .map((action, index) => ({
      id: action.id,
      windowBounded: action.windowBounded,
      ratio: ratio(action.cost[RATIO_COLUMN], second.actions[index].cost[RATIO_COLUMN]),
    }))
    .filter((action) => action.windowBounded && action.ratio > RATIO_LIMIT)
    .sort((a, b) => b.ratio - a.ratio)
    .map(({ id, ratio: growth }) => ({ id, ratio: growth }));
}

/**
 * Print a ratio with two decimals, or a word for growth from zero.
 * @param {number} value
 * @returns {string}
 */
function showRatio(value) {
  return Number.isFinite(value) ? value.toFixed(2) : "from zero";
}

/**
 * A markdown table of both reports.
 * @param {Report} first
 * @param {Report} second
 * @returns {string}
 */
export function renderTable(first, second) {
  const pair = (/** @type {string | number} */ a, /** @type {string | number} */ b) => `${a} / ${b}`;
  const lines = first.actions.map((action, index) => {
    const other = second.actions[index];
    const cells = [
      `${action.id}${action.windowBounded ? "" : " (whole)"}`,
      ...COUNT_COLUMNS.map((column) => pair(action.cost[column], other.cost[column])),
      pair(action.medianMs.toFixed(2), other.medianMs.toFixed(2)),
      showRatio(ratio(action.cost[RATIO_COLUMN], other.cost[RATIO_COLUMN])),
      showRatio(ratio(action.cost.databaseBytesRead, other.cost.databaseBytesRead)),
      showRatio(ratio(action.medianMs, other.medianMs)),
    ];
    return `| ${cells.join(" | ")} |`;
  });
  return [
    `Each cell is ${first.profile} / ${second.profile}. Ratios are ${second.profile} over ${first.profile}.`,
    "",
    "| Action | Statements | Rows fetched | Write transactions | VM steps | Database bytes read | Response bytes | Response rows | Median ms | Step ratio | Bytes read ratio | Time ratio |",
    "| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |",
    ...lines,
  ].join("\n");
}

/**
 * The scoreboard rows the two reports answer, one line each. A row whose action neither report
 * ran is left out.
 * @param {Report} first
 * @param {Report} second
 * @returns {string[]}
 */
export function scoreboard(first, second) {
  const growing = growingActions(first, second);
  const bounded = first.actions.filter((action) => action.windowBounded).length;
  /**
   * @param {string} label
   * @param {string} id
   * @param {(action: ActionReport) => string | number} read
   * @returns {string[]}
   */
  const row = (label, id, read) => {
    const index = first.actions.findIndex((action) => action.id === id);
    if (index < 0) return [];
    const [a, b] = [first.actions[index], second.actions[index]];
    return [`${label}: ${first.profile} ${read(a)}, ${second.profile} ${read(b)}`];
  };
  const completed = "task-done-toggle-16000-completed";
  const worst =
    growing.length === 0 ? "none" : `${showRatio(growing[0].ratio)} (${growing[0].id})`;
  return [
    `Row 2, window-bounded actions growing past ${RATIO_LIMIT} in VM steps: ${growing.length} of ${bounded}`,
    `Row 3, worst step ratio among them: ${worst}`,
    ...row(
      "Row 4, statements of a 50-message channel page",
      "chat-channel-page-50",
      (action) => action.cost.statements,
    ),
    ...row("Row 5, Calendar week read, median ms", "calendar-week-render", (action) =>
      action.medianMs.toFixed(2),
    ),
    ...row("Row 6, Notes search after one edit, median ms", "notes-search-after-edit", (action) =>
      action.medianMs.toFixed(2),
    ),
    ...row(
      "Row 7, mark a task done among completed tasks, rows fetched",
      completed,
      (action) => action.cost.rowsFetched,
    ),
    ...row("Row 7, the same, VM steps", completed, (action) => action.cost.vmSteps),
    ...row("Row 25, Focus write transactions of a desktop boot", "desktop-boot", focusWrites),
    ...row(
      "Row 29, occurrences an Android notification reconcile loads for the deliveries it keeps",
      RECONCILE,
      (action) => `${action.cost.responseRows} for ${action.facts.deliveriesKept ?? "unknown"}`,
    ),
    ...row("Row 29, the same, response bytes", RECONCILE, (action) => action.cost.responseBytes),
  ];
}

/**
 * Write transactions of an action's Focus calls.
 * @param {ActionReport} action
 * @returns {number}
 */
function focusWrites(action) {
  return action.calls
    .filter((call) => call.name.startsWith("focus "))
    .reduce((sum, call) => sum + call.writeTransactions, 0);
}

/**
 * Cargo build jobs for the selected validation profile.
 * @returns {number}
 */
function cargoJobs() {
  const name = process.env.GANBARU_VALIDATE_PROFILE?.trim() || "standard";
  const jobs = CARGO_JOBS[/** @type {keyof typeof CARGO_JOBS} */ (name)];
  if (jobs === undefined) {
    throw new UsageError(`GANBARU_VALIDATE_PROFILE=${name} is not a validation profile`);
  }
  return jobs;
}

/**
 * Build and run the entry test for one profile.
 * @param {string[]} args
 * @returns {number} The exit status.
 */
function runProfile(args) {
  const [profile, label = DEFAULT_LABEL, only] = args;
  if (args.length < 1 || args.length > 3) {
    throw new UsageError("run expects a profile, a label, and an action");
  }
  if (!PROFILES.includes(profile)) throw new UsageError(`unknown profile ${profile}`);
  if (!/^[A-Za-z0-9][A-Za-z0-9.-]*$/.test(label)) throw new UsageError(`unusable label ${label}`);
  const result = spawnSync(
    "cargo",
    [
      "test",
      "-p",
      "ganbaru-tauri-app",
      "--lib",
      "-j",
      String(cargoJobs()),
      ENTRY_TEST,
      "--",
      "--exact",
      "--ignored",
      "--nocapture",
      "--test-threads=1",
    ],
    {
      cwd: repoRoot,
      stdio: "inherit",
      env: {
        ...process.env,
        GANBARU_ACTION_PROFILE: profile,
        GANBARU_ACTION_LABEL: label,
        ...(only === undefined ? {} : { GANBARU_ACTION_ONLY: only }),
      },
    },
  );
  if (result.error) throw new Error(`could not start cargo: ${result.error.message}`);
  return result.status ?? 1;
}

/**
 * Read a report, resolved against the folder pnpm was started from.
 * @param {string} path
 * @returns {Report}
 */
function readReport(path) {
  const absolute = isAbsolute(path) ? path : resolve(process.env.INIT_CWD ?? process.cwd(), path);
  if (!existsSync(absolute)) throw new UsageError(`${absolute} does not exist`);
  return JSON.parse(readFileSync(absolute, "utf8"));
}

/**
 * Print the comparison of two reports.
 * @param {string[]} args
 * @returns {number} The exit status.
 */
function compare(args) {
  if (args.length !== 0 && args.length !== 2) throw new UsageError("compare expects two reports");
  const folder = join(process.env.CARGO_TARGET_DIR ?? join(repoRoot, "target"), "action-contracts");
  const [firstPath, secondPath] =
    args.length === 2
      ? args
      : ["y1", "y4"].map((profile) => join(folder, `${profile}-${DEFAULT_LABEL}.json`));
  const first = readReport(firstPath);
  const second = readReport(secondPath);
  requireComparable(first, second);
  if (first.profile === second.profile) {
    const { differences, notes } = countDifferences(first, second);
    for (const note of notes) console.log(`Note, steps drifted within the limit: ${note}`);
    console.log(
      differences.length === 0
        ? `Both ${first.profile} reports have the same counts for ${first.actions.length} actions.`
        : differences.join("\n"),
    );
    return differences.length === 0 ? 0 : 1;
  }
  console.log([renderTable(first, second), "", ...scoreboard(first, second)].join("\n"));
  return 0;
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  const [command, ...args] = process.argv.slice(2).filter((arg) => arg !== "--");
  try {
    if (command === "run") process.exitCode = runProfile(args);
    else if (command === "compare") process.exitCode = compare(args);
    else throw new UsageError("expected run or compare");
  } catch (error) {
    if (!(error instanceof UsageError)) throw error;
    console.error(`action-contracts: ${error.message}`);
    console.error(USAGE);
    process.exitCode = 1;
  }
}
