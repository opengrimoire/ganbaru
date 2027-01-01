#!/usr/bin/env node
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { cpSync, createReadStream, existsSync, mkdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { dirname, extname, join, resolve, sep } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { text } from "node:stream/consumers";
import { fileURLToPath, pathToFileURL } from "node:url";
import {
  DEFAULTS as APP_RUN_DEFAULTS,
  PROFILES,
  REPORT_FILE,
  UsageError,
  VAULT_DATABASE,
  checkSocketPaths,
  checkTrace,
  killLiveGroups,
  logTail,
  openVaultOnce,
  prepareVault,
  primeAppState,
  primeRoot,
  readReport,
  runRoot,
  sleep,
  startAppRun,
  stopRun,
  tauriIdentity,
} from "./app-run.mjs";
import { SCREEN, viewportProblem } from "./app-run-display.mjs";

/**
 * The stability probe: what stands in for a person watching for content that pops in.
 *
 * `build` compiles the development binary and the app's frontend with the probe around it into the
 * working folder. `run` starts that binary in the throwaway folders,
 * private bus, and Broadway display of an app run, serves the built frontend to it from loopback,
 * and lets the probe open every surface once. For each one it counts, over the 60 animation frames
 * after the first frame that shows the surface, the elements that appear late, move or resize, or
 * vanish, and the frame the last change was drawn in.
 *
 *   flock ~/.cache/ganbaru-build.lock node apps/client/scripts/validation/stability-probe.mjs build --work <folder>
 *   flock ~/.cache/ganbaru-build.lock node apps/client/scripts/validation/stability-probe.mjs run --work <folder> --surface view:notes:first,settings:profile
 *   flock ~/.cache/ganbaru-build.lock node apps/client/scripts/validation/stability-probe.mjs scenarios --work <folder> --runs 3
 *
 * Every command holds the build lock, because a compiler beside a launch delays what it draws.
 * `run` compares with the stored reference and exits 2 when a surface draws more late changes than
 * it. `scenarios` times the largest surfaces of the seeded vault instead and compares nothing.
 * docs/performance/harness.md owns the method.
 */

const clientRoot = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const repoRoot = resolve(clientRoot, "../..");

/** Counts of the baseline commit, which a change may lower and never raise. */
export const REFERENCE_PATH = join(dirname(fileURLToPath(import.meta.url)), "stability-reference.json");

/** The port a development binary loads its frontend from, as tauri.conf.json's devUrl names it. */
const DEV_PORT = 1420;
const DEV_READY_PATH = "/__ganbaru_dev_ready";
const CONFIG_PATH = "/__stability_probe.json";
const FAILURE_PATH = "/__stability_probe_failure";

/**
 * The shells probed, each with its own frontend build.
 * @type {readonly { name: string, platform: string | null, frame?: { width: number, height: number } }[]}
 */
export const SHELLS = Object.freeze([
  { name: "desktop", platform: null },
  // The frame that mobile-entry.ts shows the Android shell in.
  { name: "android", platform: "android", frame: { width: 360, height: 760 } },
]);

/** A time inside the seeded span, so Calendar, due dates, and recent lists have content on every day. */
export const START_AT = "2026-11-25T10:00:00";

/**
 * Launches a surface gets at most: before it fails above the reference, because a busy machine can
 * delay one, and for a reference, when its counts look unstable.
 */
const ATTEMPTS = 3;

/** A surface that still changed in a later frame than this depends on when answers arrive. */
const LATE_CHANGE_FRAME = 30;

/** Frames a result may settle later than the reference, since answers land between two frames. */
export const FRAME_TOLERANCE = 2;

/**
 * Surfaces whose content streams in by design, with the reason, which the reference therefore
 * leaves out. A seeded vault streams nothing, so it names none.
 * @type {Readonly<Record<string, string>>}
 */
export const STREAMING_ALLOWLIST = Object.freeze({});

const MANIFEST = "probe-build.json";
const POLL_MS = 250;
const FAILURE_LOG_LINES = 20;
const RUN_TIMEOUT_MINUTES = 30;

/** @type {Readonly<Record<string, string>>} */
const CONTENT_TYPES = Object.freeze({
  ".css": "text/css",
  ".html": "text/html",
  ".js": "text/javascript",
  ".json": "application/json",
  ".png": "image/png",
  ".svg": "image/svg+xml",
  ".wasm": "application/wasm",
  ".woff2": "font/woff2",
});

/**
 * Counts that may not rise, with how far each may exceed the reference. Frame counts follow when a
 * native answer landed, so they carry a tolerance; element counts carry none.
 */
export const LIMITED_COUNTS = /** @type {const} */ ({
  appeared: 0,
  movedOrResized: 0,
  disappeared: 0,
  settledFrame: FRAME_TOLERANCE,
  framesToShow: FRAME_TOLERANCE,
});

const USAGE = `Usage:
  node apps/client/scripts/validation/stability-probe.mjs build --work <folder>
  node apps/client/scripts/validation/stability-probe.mjs run --work <folder> [options]
  node apps/client/scripts/validation/stability-probe.mjs scenarios --work <folder> [options]

Options of run and scenarios:
  --profile <name>        Seeded vault to open: ${PROFILES.filter((profile) => profile !== "empty").join(", ")} (default y1)
  --runs <n>              Launches to take the maximum, or the median, of (default 1)
  --out <file>            Write the results as JSON
  --binary <path>         Use this binary instead of the one build made
  --strace                Trace the launch and fail when it left loopback and its folder
  --keep                  Keep the throwaway folder of each launch

Options of run only:
  --surface <id>[,<id>]   Surfaces to probe (default all)
  --write-reference       Store the counts as the reference instead of comparing with it, after
                          probing the surfaces that look unstable up to ${ATTEMPTS} times
  --no-compare            Print the counts only`;

/**
 * @typedef {{ descriptor: string, count: number }} DescriptorCount
 * @typedef {{
 *   elementsInFirstFrame: number, elementsInLastFrame: number, appeared: number, movedOrResized: number,
 *   disappeared: number, settledFrame: number, framesToShow: number, probedMs: number, settled: boolean,
 *   appearedElements: DescriptorCount[], movedElements: DescriptorCount[], disappearedElements: DescriptorCount[],
 * }} Measurement
 * @typedef {{ id: string, stillBefore: boolean, measurement?: Measurement, error?: string }} ProbedSurface
 * @typedef {{ width: number, height: number, devicePixelRatio: number, probedFrames: number, buildRef: string }} Environment
 * @typedef {{ environment: Environment, knownSurfaces: string[], surfaces: ProbedSurface[], rejectedCommands?: Record<string, string> }} ShellReport
 * @typedef {{ environments: Record<string, Environment>, knownSurfaces: string[], surfaces: ProbedSurface[], rejectedCommands: Record<string, string> }} ProbeReport
 * @typedef {{ steps: number, medianMs: number, slowestMs: number, longestFrameMs: number }} ScenarioTimes
 * @typedef {{ id: string, times?: ScenarioTimes, error?: string }} ScenarioResult
 * @typedef {{ environment: Environment, scenarios: ScenarioResult[] }} ScenarioReport
 * @typedef {Record<string, { measurement: Measurement | null, problems: string[] }>} MergedSurfaces
 * @typedef {{ commit: string, dirty: boolean, sha256: string, binary: string }} ProbeBuild
 * @typedef {{
 *   commit: string, runs: number, profile: string, vault: string, startAt: string, probedFrames: number, windows: Record<string, string>,
 *   surfaces: Record<string, Record<string, number>>, unstable: Record<string, string>,
 * }} Reference
 * @typedef {{
 *   command: "build" | "run" | "scenarios", work: string, surfaces: string[] | null, profile: string, runs: number,
 *   out: string | null, writeReference: boolean, compare: boolean, binary: string | null, strace: boolean, keep: boolean,
 * }} ProbeOptions
 */

/**
 * @param {readonly string[]} argv
 * @param {string} cwd Folder relative paths resolve against.
 * @returns {ProbeOptions}
 * @throws {UsageError} On a missing, unknown, or invalid argument.
 */
export function parseProbeArgs(argv, cwd) {
  const [command, ...args] = argv.filter((arg) => arg !== "--");
  if (command !== "build" && command !== "run" && command !== "scenarios") throw new UsageError("name build, run, or scenarios");
  /** @type {ProbeOptions} */
  const options = {
    command, work: "", surfaces: null, profile: "y1", runs: 1, out: null,
    writeReference: false, compare: true, binary: null, strace: false, keep: false,
  };
  for (let index = 0; index < args.length; index++) {
    const flag = args[index];
    if (command === "run") {
      if (flag === "--write-reference") { options.writeReference = true; continue; }
      if (flag === "--no-compare") { options.compare = false; continue; }
    }
    if (command !== "build") {
      if (flag === "--strace") { options.strace = true; continue; }
      if (flag === "--keep") { options.keep = true; continue; }
    }
    const known = ["--work"];
    if (command !== "build") known.push("--profile", "--runs", "--out", "--binary");
    if (command === "run") known.push("--surface");
    if (!known.includes(flag)) throw new UsageError(`unknown option ${flag}`);
    const value = args[++index];
    if (value === undefined || value.startsWith("--")) throw new UsageError(`${flag} needs a value`);
    if (flag === "--work") options.work = resolve(cwd, value);
    else if (flag === "--surface") options.surfaces = [...new Set(value.split(","))];
    else if (flag === "--out") options.out = resolve(cwd, value);
    else if (flag === "--binary") options.binary = resolve(cwd, value);
    else if (flag === "--profile") {
      // An empty vault has no page, task, or channel to open.
      if (value === "empty" || !PROFILES.includes(value)) throw new UsageError(`cannot probe profile ${value}`);
      options.profile = value;
    } else {
      if (!/^[1-9]\d?$/.test(value)) throw new UsageError("--runs must be between 1 and 99");
      options.runs = Number(value);
    }
  }
  if (options.work === "") throw new UsageError("--work is required");
  if (options.writeReference && options.surfaces !== null) throw new UsageError("a reference covers every surface");
  return options;
}

/**
 * The largest count of every surface over several launches, with what went wrong in any of them.
 * @param {readonly ProbeReport[]} reports
 * @returns {MergedSurfaces}
 */
export function mergeReports(reports) {
  /** @type {MergedSurfaces} */
  const merged = {};
  for (const { surfaces } of reports) {
    for (const { id, stillBefore, measurement, error } of surfaces) {
      const entry = merged[id] ??= { measurement: null, problems: [] };
      const problem = error ?? (measurement?.settled ? null : "still changing in the last probed frame");
      if (problem !== null && !entry.problems.includes(problem)) entry.problems.push(problem);
      if (!stillBefore && !entry.problems.includes("the window never held still before it")) {
        entry.problems.push("the window never held still before it");
      }
      if (measurement === undefined) continue;
      if (entry.measurement === null) {
        entry.measurement = { ...measurement };
        continue;
      }
      const kept = entry.measurement;
      if (measurement.appeared > kept.appeared) kept.appearedElements = measurement.appearedElements;
      if (measurement.movedOrResized > kept.movedOrResized) kept.movedElements = measurement.movedElements;
      if (measurement.disappeared > kept.disappeared) kept.disappearedElements = measurement.disappearedElements;
      for (const key of /** @type {(keyof typeof LIMITED_COUNTS)[]} */ (Object.keys(LIMITED_COUNTS))) {
        kept[key] = Math.max(kept[key], measurement[key]);
      }
      // Less content is the worse case here, so the smallest count is the one to hold a change to.
      kept.elementsInLastFrame = Math.min(kept.elementsInLastFrame, measurement.elementsInLastFrame);
      kept.settled &&= measurement.settled;
    }
  }
  return merged;
}

/**
 * Surfaces whose counts may differ in the next launch, so a reference takes them more than once.
 * @param {MergedSurfaces} merged
 */
export function unstableLooking(merged) {
  return Object.entries(merged)
    .filter(([, { measurement, problems }]) => problems.length > 0 || measurement === null || measurement.settledFrame > LATE_CHANGE_FRAME)
    .map(([id]) => id);
}

/**
 * What keeps one launch's surface from passing against the reference.
 * @param {string} id
 * @param {ProbedSurface | undefined} surface
 * @param {Reference} reference
 * @returns {string[]} Empty when it passes.
 */
export function surfaceProblems(id, surface, reference) {
  if (id in reference.unstable) return [];
  const limits = reference.surfaces[id];
  if (limits === undefined) return ["is not in the reference"];
  if (surface === undefined) return ["was not probed"];
  if (surface.measurement === undefined) return [surface.error ?? "has no measurement"];
  const { measurement } = surface;
  const problems = [];
  for (const [key, tolerance] of /** @type {[keyof typeof LIMITED_COUNTS, number][]} */ (Object.entries(LIMITED_COUNTS))) {
    if (measurement[key] > limits[key] + tolerance) problems.push(`${key} ${measurement[key]}, reference ${limits[key]}`);
  }
  if (measurement.elementsInLastFrame < limits.elementsInLastFrame) {
    problems.push(`shows ${measurement.elementsInLastFrame} elements in the end, reference ${limits.elementsInLastFrame}`);
  }
  if (!measurement.settled) problems.push("still changing in the last probed frame");
  return problems;
}

/**
 * The shells a selection of surfaces needs.
 * @param {readonly string[] | null} surfaces Null for every surface.
 */
export function shellsOf(surfaces) {
  return SHELLS.filter(({ name }) => surfaces === null || surfaces.some((id) => shellOf(id) === name));
}

/** @param {string} id */
function shellOf(id) {
  return id.startsWith("mobile:") ? "android" : "desktop";
}

/**
 * Joins what each shell's launch reported into one report.
 * @param {Record<string, ShellReport>} reports By shell name.
 * @returns {ProbeReport}
 */
export function joinShellReports(reports) {
  const entries = Object.entries(reports);
  return {
    environments: Object.fromEntries(entries.map(([name, { environment }]) => [name, environment])),
    knownSurfaces: entries.flatMap(([, { knownSurfaces }]) => knownSurfaces),
    surfaces: entries.flatMap(([, { surfaces }]) => surfaces),
    rejectedCommands: Object.assign({}, ...entries.map(([, { rejectedCommands }]) => rejectedCommands)),
  };
}

/**
 * Settings under which counts are not comparable when they differ.
 * @param {Record<string, Environment>} environments By shell name.
 * @param {string} profile
 * @param {string} vault What `vaultShape` returned for the opened vault.
 */
export function comparableSettings(environments, profile, vault) {
  const windows = Object.fromEntries(Object.entries(environments)
    .map(([name, { width, height, devicePixelRatio }]) => [name, `${width}x${height}@${devicePixelRatio}`]));
  return { profile, vault, startAt: START_AT, probedFrames: Object.values(environments)[0].probedFrames, windows };
}

/**
 * Why counts taken under these settings cannot be held against the reference.
 * @param {ReturnType<typeof comparableSettings>} settings
 * @param {Reference} reference
 * @returns {string | null}
 */
export function settingsMismatch(settings, reference) {
  for (const key of /** @type {const} */ (["profile", "vault", "startAt", "probedFrames"])) {
    if (settings[key] !== reference[key]) return `${key} is ${settings[key]} and the reference has ${reference[key]}`;
  }
  for (const [name, size] of Object.entries(settings.windows)) {
    if (reference.windows[name] !== size) return `the ${name} window is ${size} and the reference has ${reference.windows[name]}`;
  }
  return null;
}

/**
 * The reference document of merged launches.
 * @param {MergedSurfaces} merged
 * @param {ReturnType<typeof comparableSettings>} settings
 * @param {string} commit
 * @param {number} runs
 * @param {Readonly<Record<string, string>>} streaming Surfaces left out because they stream, by reason.
 * @returns {Reference}
 */
export function buildReference(merged, settings, commit, runs, streaming = STREAMING_ALLOWLIST) {
  /** @type {Reference} */
  const reference = { commit, runs, ...settings, surfaces: {}, unstable: {} };
  for (const id of Object.keys(merged).sort()) {
    const { measurement, problems } = merged[id];
    if (id in streaming) {
      reference.unstable[id] = streaming[id];
      continue;
    }
    if (measurement === null || problems.length > 0) {
      reference.unstable[id] = problems.join("; ");
      continue;
    }
    const { elementsInFirstFrame, elementsInLastFrame, appeared, movedOrResized, disappeared, settledFrame, framesToShow } = measurement;
    reference.surfaces[id] = { elementsInFirstFrame, elementsInLastFrame, appeared, movedOrResized, disappeared, settledFrame, framesToShow };
  }
  return reference;
}

/** @param {MergedSurfaces} merged */
export function renderSurfaces(merged) {
  const rows = Object.entries(merged).map(([id, { measurement: m, problems }]) => m === null
    ? `| ${id} | | | | | | | ${problems.join("; ")} |`
    : `| ${id} | ${m.elementsInFirstFrame} | ${m.appeared} | ${m.movedOrResized} | ${m.disappeared} | ${m.settledFrame} | ${m.framesToShow} | ${problems.join("; ")} |`);
  return [
    "| Surface | Elements in first frame | Appear later | Move or resize | Vanish | Frames until settled | Frames to show | Problem |",
    "| --- | ---: | ---: | ---: | ---: | ---: | ---: | --- |",
    ...rows,
  ].join("\n");
}

/**
 * The median of every scenario over several launches, and the slowest step and longest frame of any.
 * @param {readonly ScenarioReport[]} reports
 * @returns {Record<string, { times: ScenarioTimes | null, problems: string[] }>}
 */
export function mergeScenarios(reports) {
  /** @type {Record<string, { times: ScenarioTimes[], problems: string[] }>} */
  const byId = {};
  for (const { id, times, error } of reports.flatMap(({ scenarios }) => scenarios)) {
    const entry = byId[id] ??= { times: [], problems: [] };
    if (times !== undefined) entry.times.push(times);
    if (error !== undefined && !entry.problems.includes(error)) entry.problems.push(error);
  }
  return Object.fromEntries(Object.entries(byId).map(([id, { times, problems }]) => {
    if (times.length === 0) return [id, { times: null, problems }];
    const medians = times.map(({ medianMs }) => medianMs).sort((left, right) => left - right);
    return [id, {
      times: {
        steps: times[0].steps,
        medianMs: medians[Math.floor((medians.length - 1) / 2)],
        slowestMs: Math.max(...times.map(({ slowestMs }) => slowestMs)),
        longestFrameMs: Math.max(...times.map(({ longestFrameMs }) => longestFrameMs)),
      },
      problems,
    }];
  }));
}

/** @param {ReturnType<typeof mergeScenarios>} merged */
export function renderScenarios(merged) {
  return [
    "| Scenario | Steps | Median step, ms | Slowest step, ms | Longest frame, ms | Problem |",
    "| --- | ---: | ---: | ---: | ---: | --- |",
    ...Object.entries(merged).map(([id, { times, problems }]) => times === null
      ? `| ${id} | | | | | ${problems.join("; ")} |`
      : `| ${id} | ${times.steps} | ${times.medianMs} | ${times.slowestMs} | ${times.longestFrameMs} | ${problems.join("; ")} |`),
  ].join("\n");
}

/**
 * Whether the window ran the frontend the manifest names.
 * @param {Environment} environment
 * @param {ProbeBuild} manifest
 */
export function isBuiltFrontend({ buildRef }, manifest) {
  const commit = buildRef.split("+")[1]?.replace(/-dirty$/, "") ?? "";
  return commit !== "" && manifest.commit.startsWith(commit);
}

/**
 * A short name for how many rows every table of a vault holds. Counts taken on another seed are not
 * comparable, and a vault folder does not say which seeder made it. The migration ledger is left out, so a
 * branch that adds a migration still compares against a reference taken before it.
 * @param {string} databasePath
 */
export function vaultShape(databasePath) {
  const database = new DatabaseSync(databasePath, { readOnly: true });
  try {
    const tables = database.prepare("SELECT name FROM sqlite_schema WHERE type = 'table' AND sql NOT LIKE 'CREATE VIRTUAL%' AND name <> '_sqlx_migrations' ORDER BY name").all();
    const hash = createHash("sha256");
    for (const { name } of tables) {
      const row = database.prepare(`SELECT count(*) AS rows FROM "${String(name).replaceAll('"', '""')}"`).get();
      hash.update(`${String(name)} ${String(row?.rows)}\n`);
    }
    return hash.digest("hex").slice(0, 16);
  } finally {
    database.close();
  }
}

/** @param {string} path */
function fileSha256(path) {
  return createHash("sha256").update(readFileSync(path)).digest("hex");
}

/** @param {string[]} args */
function git(args) {
  const result = spawnSync("git", args, { cwd: repoRoot, encoding: "utf8" });
  if (result.status !== 0) throw new Error(`git ${args.join(" ")} failed`);
  return result.stdout.trim();
}

/**
 * Builds the development binary and the probed frontend, and copies both into the working folder,
 * so another build in the repository does not change what a later run probes.
 * @param {string} work
 */
function build(work) {
  const run = (/** @type {string} */ command, /** @type {string[]} */ args, /** @type {string} */ cwd, env = process.env) => {
    const result = spawnSync(command, args, { cwd, env, stdio: ["ignore", 2, 2] });
    if (result.status !== 0) throw new Error(`${command} ${args.join(" ")} failed`);
  };
  mkdirSync(work, { recursive: true, mode: 0o700 });
  rmSync(join(work, MANIFEST), { force: true });
  run("cargo", ["build", "-p", "ganbaru", "--bin", "ganbaru", "-j", "4"], repoRoot);
  for (const { name, platform } of SHELLS) {
    const { TAURI_ENV_PLATFORM: _inherited, ...env } = process.env;
    run("pnpm", ["exec", "vite", "build", "--config", "vite.probe.config.ts", "--outDir", join(work, "dist", name), "--emptyOutDir"],
      clientRoot, platform === null ? env : { ...env, TAURI_ENV_PLATFORM: platform });
  }
  const { binaryName } = tauriIdentity(repoRoot);
  const target = process.env.CARGO_TARGET_DIR ?? join(repoRoot, "target");
  const binary = join(work, "bin", binaryName);
  rmSync(dirname(binary), { recursive: true, force: true });
  mkdirSync(dirname(binary));
  cpSync(join(target, "debug", binaryName), binary);
  /** @type {ProbeBuild} */
  const manifest = { commit: git(["rev-parse", "HEAD"]), dirty: git(["status", "--porcelain"]) !== "", sha256: fileSha256(binary), binary };
  writeFileSync(join(work, MANIFEST), `${JSON.stringify(manifest, null, 2)}\n`);
}

/**
 * Serves the built frontend where a development binary loads it from.
 * @param {() => string} distFolder The build of the shell being launched.
 * @param {() => object} config What the probe's entry and driver are asked to do.
 * @param {(message: string) => void} onFailure Told why the probe's entry could not start.
 * @returns {Promise<() => void>} Stops serving.
 * @throws {Error} When the port is taken, so a development server is never probed by mistake.
 */
async function serve(distFolder, config, onFailure) {
  const servers = [];
  const close = () => {
    for (const server of servers) {
      server.close();
      server.closeAllConnections();
    }
  };
  // Both loopback addresses, because localhost may resolve to either.
  for (const host of ["127.0.0.1", "::1"]) {
    const server = createServer((request, response) => {
      const { pathname } = new URL(request.url ?? "/", "http://localhost");
      response.setHeader("Cache-Control", "no-store");
      if (pathname === DEV_READY_PATH) {
        response.writeHead(302, { Location: "/" }).end();
        return;
      }
      if (pathname === CONFIG_PATH) {
        response.writeHead(200, { "Content-Type": CONTENT_TYPES[".json"] }).end(JSON.stringify(config()));
        return;
      }
      if (pathname === FAILURE_PATH && request.method === "POST") {
        text(request).then(onFailure, (error) => onFailure(String(error)));
        response.writeHead(204).end();
        return;
      }
      const dist = distFolder();
      const path = resolve(dist, `.${pathname === "/" ? "/index.html" : decodeURIComponent(pathname)}`);
      if (!path.startsWith(dist + sep) || !existsSync(path) || !statSync(path).isFile()) {
        response.writeHead(404).end();
        return;
      }
      response.writeHead(200, { "Content-Type": CONTENT_TYPES[extname(path)] ?? "application/octet-stream" });
      createReadStream(path).pipe(response);
    });
    servers.push(server);
    try {
      await new Promise((resolveListen, reject) => {
        server.once("error", reject);
        server.listen(DEV_PORT, host, () => resolveListen(undefined));
      });
    } catch (error) {
      close();
      throw new Error(`cannot serve the probe on ${host}:${DEV_PORT}, a development server may be running: ${String(error)}`);
    }
  }
  return close;
}

/**
 * @param {ProbeOptions} options
 * @returns {Promise<boolean>} Whether every surface passed, or true when nothing is compared.
 */
async function probe(options) {
  const manifest = /** @type {ProbeBuild} */ (JSON.parse(readFileSync(join(options.work, MANIFEST), "utf8")));
  const binary = options.binary ?? manifest.binary;
  if (options.binary === null && fileSha256(binary) !== manifest.sha256) throw new Error(`${binary} is not the binary that was built`);
  if (options.writeReference && (manifest.dirty || options.binary !== null)) {
    throw new Error("a reference needs a binary and a frontend built from a clean checkout");
  }
  const reference = options.command === "run" && options.compare && !options.writeReference
    ? /** @type {Reference} */ (JSON.parse(readFileSync(REFERENCE_PATH, "utf8")))
    : null;
  if (reference !== null && reference.profile !== options.profile) {
    throw new Error(`the reference was taken on ${reference.profile}; pass --profile ${reference.profile} or --no-compare`);
  }
  const runNames = Array.from({ length: Math.max(options.runs, ATTEMPTS) }, (_, index) => SHELLS.map(({ name }) => `${index + 1}${name[0]}`)).flat();
  checkSocketPaths([primeRoot(options.work, "probe"), ...runNames.map((name) => runRoot(options.work, options.profile, "probe", name))]);
  const vault = join(options.work, "vaults", options.profile);
  prepareVault(options.profile, vault);

  const appRunOptions = {
    ...APP_RUN_DEFAULTS, app: /** @type {const} */ ("tauri"), allowFailedViews: [], tourTimeoutMinutes: RUN_TIMEOUT_MINUTES, binary, commit: null, baseline: null, profiles: [options.profile],
    work: options.work, buildTarget: "", binaries: "", strace: options.strace, keep: options.keep,
  };
  const shape = vaultShape(join(vault, VAULT_DATABASE));
  /** @type {string[] | null} */
  let surfaces = [];
  let task = "surfaces";
  let shell = SHELLS[0];
  /** @type {string | null} */
  let entryFailure = null;
  const closeServer = await serve(
    () => join(options.work, "dist", shell.name),
    () => ({ task, startAt: START_AT, surfaces }),
    (message) => { entryFailure ??= message; },
  );
  const onSignal = () => {
    killLiveGroups();
    process.exit(130);
  };
  process.once("SIGINT", onSignal);
  process.once("SIGTERM", onSignal);
  try {
    const build = { key: "probe", label: "stability probe", binary, identifier: tauriIdentity(repoRoot).identifier };
    const primed = {
      ...build,
      appState: await primeAppState(options.work, build, APP_RUN_DEFAULTS.launchTimeoutSeconds * 1000, options.strace, appRunOptions.display),
    };
    const opened = await openVaultOnce(appRunOptions, primed, options.profile, "probed");

    const launchShell = async (/** @type {string} */ run) => {
      const runName = `${run}${shell.name[0]}`;
      const root = runRoot(options.work, options.profile, build.key, runName);
      const { folders, configDir, token, started: launched } = await startAppRun(appRunOptions, primed, root, opened, options.strace);
      const { app } = launched;
      /** @type {Record<string, unknown> | null} */
      let report = null;
      try {
        const started = Date.now();
        const deadline = started + RUN_TIMEOUT_MINUTES * 60_000;
        /** @type {unknown} */
        let current = null;
        while (report === null) {
          if (entryFailure !== null) throw new Error(`the probe's entry could not start: ${entryFailure}`);
          const [phase] = readReport(join(configDir, REPORT_FILE), token)?.phases ?? [];
          if (phase?.phase === "probed") {
            report = phase.detail ?? {};
            break;
          }
          if (phase?.phase === "probing" && phase.detail?.surface !== current) {
            current = phase.detail?.surface;
            console.error(`stability probe: ${String(current)} after ${Math.round((Date.now() - started) / 1000)} s`);
          }
          if (phase?.phase === "failed") throw new Error(`the probe failed: ${String(phase.detail?.message)}`);
          if (app.exitCode !== null || app.signalCode !== null || Date.now() > deadline) {
            throw new Error(`the probe did not finish; app log tail:\n${logTail(join(folders.root, "app.log"), FAILURE_LOG_LINES)}`);
          }
          await sleep(POLL_MS);
        }
      } finally {
        await stopRun(launched);
      }
      if (options.strace) await checkTrace(folders, `stability probe run ${runName}`, [], true, launched.display.sockets);
      if (!options.keep) rmSync(folders.root, { recursive: true, force: true });
      const { environment } = /** @type {{ environment: Environment }} */ (report);
      const problem = viewportProblem(environment, shell.frame ?? SCREEN);
      if (problem !== null) throw new Error(problem);
      if (!isBuiltFrontend(environment, manifest)) {
        throw new Error(`the window ran frontend ${environment.buildRef}, not the one built from ${manifest.commit}; build again`);
      }
      return report;
    };
    if (options.command === "scenarios") {
      task = "scenarios";
      /** @type {ScenarioReport[]} */
      const reports = [];
      for (let run = 1; run <= options.runs; run++) reports.push(/** @type {ScenarioReport} */ (await launchShell(String(run))));
      const merged = mergeScenarios(reports);
      const settings = comparableSettings({ [shell.name]: reports[0].environment }, options.profile, shape);
      if (options.out !== null) {
        writeFileSync(options.out, `${JSON.stringify({ build: manifest, settings, merged, runs: reports }, null, 2)}\n`);
      }
      console.log(renderScenarios(merged));
      return Object.values(merged).every(({ problems }) => problems.length === 0);
    }
    const launchOnce = async (/** @type {string} */ run, /** @type {string[] | null} */ wantedIds) => {
      /** @type {Record<string, ShellReport>} */
      const shellReports = {};
      for (const next of shellsOf(wantedIds)) {
        shell = next;
        surfaces = wantedIds === null ? null : wantedIds.filter((id) => shellOf(id) === next.name);
        shellReports[next.name] = /** @type {ShellReport} */ (/** @type {unknown} */ (await launchShell(run)));
      }
      return joinShellReports(shellReports);
    };

    /** @type {ProbeReport[]} */
    const reports = [];
    for (let run = 1; run <= options.runs; run++) {
      const startedAt = Date.now();
      reports.push(await launchOnce(String(run), options.surfaces));
      console.error(`stability probe: run ${run} of ${options.runs} took ${Math.round((Date.now() - startedAt) / 1000)} s`);
    }
    if (options.writeReference) {
      const repeated = unstableLooking(mergeReports(reports));
      while (repeated.length > 0 && reports.length < ATTEMPTS) {
        console.error(`stability probe: again for ${repeated.join(", ")}`);
        reports.push(await launchOnce(String(reports.length + 1), repeated));
      }
    }
    const merged = mergeReports(reports);
    const settings = comparableSettings(reports[0].environments, options.profile, shape);
    if (options.out !== null) {
      writeFileSync(options.out, `${JSON.stringify({ build: manifest, settings, merged, runs: reports }, null, 2)}\n`);
    }
    console.log(renderSurfaces(merged));
    for (const [command, reason] of Object.entries(reports[0].rejectedCommands)) console.log(`refused in the Android shell, ${command}: ${reason}`);
    if (options.writeReference) {
      writeFileSync(REFERENCE_PATH, `${JSON.stringify(buildReference(merged, settings, manifest.commit, reports.length), null, 2)}\n`);
      return true;
    }
    if (reference === null) return true;

    const mismatch = settingsMismatch(settings, reference);
    if (mismatch !== null) throw new Error(`cannot compare: ${mismatch}`);
    const wanted = options.surfaces ?? [...new Set([...reports[0].knownSurfaces, ...Object.keys(reference.surfaces)])];
    /** @type {Map<string, string[]>} */
    let failing = new Map();
    const compare = (/** @type {readonly string[]} */ ids, /** @type {ProbeReport} */ report) =>
      new Map(ids.flatMap((id) => {
        const problems = surfaceProblems(id, report.surfaces.find((surface) => surface.id === id), reference);
        return problems.length === 0 ? [] : [[id, problems]];
      }));
    failing = compare(wanted, reports[0]);
    for (let next = 1; failing.size > 0 && next < ATTEMPTS; next++) {
      const ids = [...failing.keys()];
      let report = reports[next];
      if (report === undefined) {
        console.error(`stability probe: again for ${ids.join(", ")}`);
        const known = ids.filter((id) => reports[0].knownSurfaces.includes(id));
        if (known.length === 0) break;
        report = await launchOnce(String(next + 1), known);
      }
      failing = compare(ids, report);
    }
    for (const [id, problems] of failing) console.log(`FAIL ${id}: ${problems.join("; ")}`);
    const excluded = wanted.filter((id) => id in reference.unstable);
    for (const id of excluded) console.log(`not compared, ${id}: ${reference.unstable[id]}`);
    console.log(failing.size === 0 ? `PASS ${wanted.length - excluded.length} surfaces against ${reference.commit.slice(0, 9)}` : `${failing.size} of ${wanted.length} surfaces failed`);
    return failing.size === 0;
  } finally {
    killLiveGroups();
    closeServer();
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  const argv = process.argv.slice(2);
  if (argv.includes("--help")) {
    console.log(USAGE);
    process.exit(0);
  }
  try {
    const options = parseProbeArgs(argv, process.env.INIT_CWD ?? process.cwd());
    if (options.command === "build") build(options.work);
    else if (!(await probe(options))) process.exitCode = 2;
  } catch (error) {
    console.error(`stability-probe: ${error instanceof Error ? error.message : String(error)}`);
    if (error instanceof UsageError) console.error(USAGE);
    process.exit(1);
  }
}
