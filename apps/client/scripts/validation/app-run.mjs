#!/usr/bin/env node
import { spawn, spawnSync } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import {
  appendFileSync,
  closeSync,
  cpSync,
  existsSync,
  fstatSync,
  mkdirSync,
  openSync,
  readFileSync,
  readSync,
  readdirSync,
  readlinkSync,
  realpathSync,
  renameSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { createServer } from "node:net";
import { homedir, loadavg } from "node:os";
import { basename, dirname, join, normalize, resolve } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { fileURLToPath, pathToFileURL } from "node:url";
import { DISPLAYS, displayTools, expectedScreen, openDisplay, viewportProblem } from "./app-run-display.mjs";

/**
 * Measured app runs of a built release binary, of the Tauri app or the GPUI app.
 *
 * Each repeat gets a throwaway home under the working folder: home, configuration, data, cache,
 * state, runtime, and documents folders all inside it, a private D-Bus session bus whose socket
 * lives there too, a throwaway keyring served only on that bus, no system bus, and a PATH
 * without user-installed provider CLIs. The script listens on the LAN sync port on 127.0.0.1 for its
 * whole life, so the app cannot open its own listener there and never announces itself. The app
 * draws on the display `--display` names, by default a `broadwayd` bound to 127.0.0.1, and opens a
 * copy of a measurement vault (`empty`, or `tiny`, `y1`, or `y4` from `pnpm -w run seed:vault`) that the same
 * build already opened once, so no launch counts creating the database or migrating it. A one-shot
 * request and the launch token let the app's no-click driver tour every main view, title bar
 * panel, and Settings section and hold Calendar's next-week key; the script samples process memory
 * at each phase the driver reports, then idles the app and measures CPU, context switches, and WAL
 * frames written.
 *
 * Usage, under the build lock when the numbers are recorded, because a build beside it skews them:
 *
 *   flock ~/.cache/ganbaru-build.lock node apps/client/scripts/validation/app-run.mjs \
 *     --commit HEAD --profile empty,y4 --work <folder> [--repeats 3]
 *
 * `--commit` builds that commit in a separate worktree and target directory, so uncommitted
 * edits never reach a recorded number; `--binary` takes a build that already exists instead.
 * Add `--baseline <commit>` to build a second commit the same way and run both back to back.
 * The worktree and the target directory are deleted when the run ends. The binary stays in the
 * `--binaries` folder with a manifest naming its commit and SHA-256, and a later run of the same
 * commit reuses it after checking both. Add `--strace` to add one run per build, kept out of the
 * table, that records every connect, bind, listen, send, and accept; the script stops before any measured
 * repeat when one leaves loopback or the throwaway folder. Keep the `--work` path short: the
 * run's Unix sockets live under it. Run `--help` for every option.
 */

const repoRoot = resolve(dirname(fileURLToPath(import.meta.url)), "../../../..");

export const PROFILES = ["empty", "tiny", "y1", "y4"];

/** The app drawn with GPUI, in `apps/desktop`. */
const GPUI = "gpui";

/** Identifier of the GPUI app, which names its config folder; a test keeps it equal to the Rust one. */
export const GPUI_IDENTIFIER = "org.opengrimoire.ganbaru.gpui";

/**
 * How each app starts on a vault.
 *
 * - `identifier`: names its config folder.
 * - `remembersVault`: whether it opens the vault its app state names. The other app gets the vault
 *   as an argument, and needs no launch that writes an app state first.
 * - `args`: arguments of a launch on the vault in `folders`.
 */
export const APPS = Object.freeze({
  tauri: {
    identifier: () => tauriIdentity(repoRoot).identifier,
    remembersVault: true,
    args: () => /** @type {string[]} */ ([]),
  },
  [GPUI]: {
    identifier: () => GPUI_IDENTIFIER,
    remembersVault: false,
    args: (/** @type {RunFolders} */ folders) => ["--vault", folders.vault],
  },
});

/** @typedef {"tauri" | "gpui"} AppName */

/**
 * What each round visits: every surface, or the four main views with one opened row each, which
 * every app of a comparison has.
 */
export const TOURS = /** @type {const} */ (["full", "reduced"]);

/** Defaults of every tunable option; the idle windows match the scoreboard rows. */
export const DEFAULTS = Object.freeze({
  tour: /** @type {(typeof TOURS)[number]} */ ("full"),
  display: /** @type {import("./app-run-display.mjs").DisplayKind} */ ("broadway"),
  repeats: 3,
  idleMinutes: 30,
  cpuMinutes: 10,
  sampleHoldMs: 3000,
  tourStepMs: 1500,
  calendarWeekSteps: 60,
  calendarSettleMs: 5000,
  visitedItems: 20,
  rounds: 1,
  roundSettleMs: 30_000,
  launchTimeoutSeconds: 720,
  tourTimeoutMinutes: 30,
});

/** Repository files a built commit needs for the no-click start; older commits are refused before building. */
export const APP_RUN_SOURCES = Object.freeze([
  "crates/ganbaru-host/src/app_run.rs",
  "apps/client/src/lib/benchmark/app-run/driver.ts",
]);

/** System calls a `--strace` run records: every way a socket reaches, or is reached from, an address. */
export const TRACED_NETWORK_CALLS = Object.freeze(["connect", "bind", "listen", "sendto", "sendmsg", "sendmmsg", "accept", "accept4"]);

/** Declares the port the installed app serves LAN sync on; development builds use another one. */
const COORDINATOR_PORT_SOURCE = "crates/ganbaru-sync-network/src/protocol.rs";

/**
 * Sockets outside the run folder a traced run may look up. The private bus daemon resolves its
 * own user through these two local name services; neither forwards anything to a network.
 */
export const ALLOWED_SYSTEM_SOCKETS = Object.freeze([
  "/var/run/nscd/socket",
  "/run/systemd/userdb/io.systemd.DynamicUser",
]);

/** Names shared with `crates/ganbaru-host/src/app_run.rs`; a test keeps them equal. */
export const APP_RUN_ENV = "GANBARU_BENCHMARK_APP_RUN";
export const APP_RUN_HARNESS_VERSION = 5;
export const MEASUREMENT_VAULT_ID = "vault-seeded-measurement";
export const REQUEST_FILE = "benchmark-app-run-request.json";
export const REPORT_FILE = "benchmark-app-run-report.json";

/** Vault marker fields of `ganbaru-sync-replica`; a test keeps them equal. */
export const VAULT_APP_MARKER = "ganbaru";
export const VAULT_SCHEMA_VERSION = 1;

/** A refused bind in `strace` output. */
const PORT_IN_USE = /= -1 EADDRINUSE\b/;

/** Tour steps whose view needs the person identity, so each must report that it loaded. */
export const IDENTITY_VIEW_STEPS = Object.freeze(["view notes", "view chat"]);

/**
 * Main views the tour records errors of: the two above, Calendar when held navigation stops
 * early, and Projects when a project does not open.
 */
export const VIEWS_WITH_ERRORS = Object.freeze(["calendar", "projects", "notes", "chat"]);

/**
 * Runs the command after `$1` beside a Secret Service daemon of its own, whose control folder is
 * `$1`. The password is random and never leaves the pipe, the keyring file lives in the run's data
 * folder, and the daemon answers only on the session bus this script runs under. The shell stays
 * the parent, so the daemon is never part of the app's process tree.
 */
export const KEYRING_LAUNCHER = `control="$1"; shift
head -c 16 /dev/urandom | od -An -tx1 | tr -d ' \\n' |
  gnome-keyring-daemon --foreground --unlock --components=secrets --control-directory="$control" &
keyring=$!
gdbus wait --session --timeout 10 org.freedesktop.secrets || exit 1
"$@"
status=$?
kill "$keyring"
exit "$status"
`;

export const VAULT_DATABASE = "ganbaru.sqlite";
const VAULT_MARKER_FILE = "vault.json";
const APP_STATE_FILE = "app-state.json";
const DEVICE_PREFERENCES_FOLDER = "vault-preferences";

/**
 * Device preferences each run starts with, through the settings a person would change. Automatic
 * update checks are off so the app makes no network request: they would reach the update host at
 * startup and on a timer, and gate the provider CLI update checks too.
 */
export const RUN_DEVICE_PREFERENCES = Object.freeze({ "updates.autoNotifications": false });

/**
 * Kinds of the app's processes memory is printed for, in table order. A process of no known kind
 * counts in the total, and in a row of its own only where one ran.
 */
const PROCESS_KINDS = /** @type {const} */ (["main", "web", "network", "other", "total"]);

/**
 * First round whose end counts for the memory added per round. The rounds before it still fill
 * caches for the first time.
 */
export const FIRST_STEADY_ROUND = 3;

const POLL_MS = 250;
const WAL_SAMPLE_MS = 1000;
const STOP_GRACE_MS = 5000;
const FAILURE_LOG_LINES = 20;
const BUILD_WORKTREE = "worktree";
const BUILD_MANIFEST = "build.json";
const OPENED_VAULTS = "opened";
const OPENED_VAULT_SETTLE_MS = 10_000;
/** Launches one open or repeat may take before it is given up; every failed one is reported. */
const LAUNCH_ATTEMPTS = 3;

/** Bytes a Unix socket path may hold on Linux, without its terminating zero. */
const MAX_SOCKET_PATH_BYTES = 107;

/** Room for `/` and the longest socket name a run creates, Broadway's `broadway100.socket`. */
const SOCKET_NAME_BYTES = 20;

export class UsageError extends Error {}

/** A launch that ended or timed out before usable paint. */
export class LaunchFailure extends Error {}

const USAGE = `Usage: node apps/client/scripts/validation/app-run.mjs (--commit <commit> | --binary <path>) --profile <name>[,<name>] --work <folder> [options]

Options:
  --profile <name>[,<name>]   Vaults to open, one table each: ${PROFILES.join(", ")}
  --tour <name>               What each round visits: ${TOURS.join(", ")} (default ${DEFAULTS.tour})
  --app <name>                App of every column: ${Object.keys(APPS).join(", ")} (default tauri); ${GPUI} needs --binary and another display than broadway
  --display <name>            Where the app draws: ${DISPLAYS.join(", ")} (default ${DEFAULTS.display}); session opens a visible window
  --repeats <n>               Repeats per build (default ${DEFAULTS.repeats})
  --idle-minutes <n>          Idle time after the tour before the last memory sample (default ${DEFAULTS.idleMinutes})
  --cpu-minutes <n>           Final part of the idle time that CPU, switches, and WAL bytes cover (default ${DEFAULTS.cpuMinutes})
  --sample-hold-ms <n>        Driver pause after each sampled phase (default ${DEFAULTS.sampleHoldMs})
  --tour-step-ms <n>          Driver wait after each tour step (default ${DEFAULTS.tourStepMs})
  --calendar-week-steps <n>   Held Calendar week steps (default ${DEFAULTS.calendarWeekSteps})
  --calendar-settle-ms <n>    Wait after the held steps before the kept memory sample (default ${DEFAULTS.calendarSettleMs})
  --visited-items <n>         Projects, Notes pages, and Chat channels each round opens (default ${DEFAULTS.visitedItems})
  --rounds <n>                Times the whole round of use runs; from ${FIRST_STEADY_ROUND + 1} on, memory added per round is printed (default ${DEFAULTS.rounds})
  --round-settle-ms <n>       Wait after each round before its memory sample, when there are several (default ${DEFAULTS.roundSettleMs})
  --launch-timeout-s <n>      Longest wait for usable paint (default ${DEFAULTS.launchTimeoutSeconds})
  --tour-timeout-min <n>      Longest wait for one round of the tour (default ${DEFAULTS.tourTimeoutMinutes})
  --allow-failed-views <view>[,<view>]
                              Main views that may show an error instead of their data; the table then lists the errors
  --commit <commit>           Build this commit for the current column; use it for every number that is recorded
  --binary <path>             Take an existing build for the current column
  --baseline <commit>         Also build this commit and run it back to back with the current column
  --build-target <folder>     Cargo target folder of those builds, deleted afterwards (default ~/.cache/ganbaru-targets/app-run)
  --binaries <folder>         Where built binaries are kept by commit and reused (default ~/.cache/ganbaru-targets/app-run-binaries)
  --strace                    Add one traced run per build, outside the table, and fail when it left loopback and its folder; allows --repeats 0
  --keep                      Keep each repeat's throwaway folder; a failed one is always kept
  --log-gc                    Log every JavaScript garbage collection of the web process to app.log, with a line per sampled phase; implies --keep`;

/**
 * @typedef {object} AppRunOptions
 * @property {string | null} binary Existing build of the current column, or null when `commit` is built.
 * @property {string | null} commit
 * @property {string[]} profiles
 * @property {string} work
 * @property {(typeof TOURS)[number]} tour What each round visits.
 * @property {AppName} app App of every column.
 * @property {import("./app-run-display.mjs").DisplayKind} display What the app draws on.
 * @property {number} repeats
 * @property {number} idleMinutes
 * @property {number} cpuMinutes
 * @property {number} sampleHoldMs
 * @property {number} tourStepMs
 * @property {number} calendarWeekSteps
 * @property {number} calendarSettleMs
 * @property {number} visitedItems
 * @property {number} rounds
 * @property {number} roundSettleMs
 * @property {number} launchTimeoutSeconds
 * @property {number} tourTimeoutMinutes
 * @property {string[]} allowFailedViews Main views whose load error does not fail a run.
 * @property {string | null} baseline
 * @property {string} buildTarget
 * @property {string} binaries Folder of built binaries by commit.
 * @property {boolean} strace
 * @property {boolean} keep
 * @property {boolean} [logGc] Log JavaScriptCore collections and the sampled phases to `app.log`.
 */

const NUMBER_OPTIONS = /** @type {const} */ ({
  "--repeats": ["repeats", 0],
  "--idle-minutes": ["idleMinutes", 0],
  "--cpu-minutes": ["cpuMinutes", 0],
  "--sample-hold-ms": ["sampleHoldMs", 0],
  "--tour-step-ms": ["tourStepMs", 0],
  "--calendar-week-steps": ["calendarWeekSteps", 0],
  "--calendar-settle-ms": ["calendarSettleMs", 0],
  "--visited-items": ["visitedItems", 0],
  "--rounds": ["rounds", 1],
  "--round-settle-ms": ["roundSettleMs", 0],
  "--launch-timeout-s": ["launchTimeoutSeconds", 1],
  "--tour-timeout-min": ["tourTimeoutMinutes", 1],
});

/** Options that take a value other than a number. */
const VALUE_OPTIONS = ["--binary", "--commit", "--profile", "--work", "--tour", "--app", "--display", "--allow-failed-views", "--baseline", "--build-target", "--binaries"];

/**
 * Parse command line arguments, resolving paths against `cwd`.
 * @param {readonly string[]} argv Arguments after the script path; a lone `--` is ignored.
 * @param {string} cwd Folder relative paths resolve against.
 * @param {string} home Home folder the default build target lives under.
 * @returns {AppRunOptions}
 * @throws {UsageError} On a missing, unknown, or invalid argument.
 */
export function parseArgs(argv, cwd, home) {
  /** @type {Record<string, unknown>} */
  const parsed = { ...DEFAULTS, app: "tauri", allowFailedViews: [], binary: null, commit: null, baseline: null, buildTarget: null, binaries: null, strace: false, keep: false, logGc: false };
  const args = argv.filter((arg) => arg !== "--");
  for (let index = 0; index < args.length; index++) {
    const flag = args[index];
    if (flag === "--strace" || flag === "--keep") {
      parsed[flag.slice(2)] = true;
      continue;
    }
    if (flag === "--log-gc") {
      parsed.logGc = true;
      parsed.keep = true;
      continue;
    }
    if (!(flag in NUMBER_OPTIONS) && !VALUE_OPTIONS.includes(flag)) {
      throw new UsageError(`unknown option ${flag}`);
    }
    const value = args[index + 1];
    if (value === undefined || value.startsWith("--")) throw new UsageError(`${flag} needs a value`);
    index++;
    if (flag in NUMBER_OPTIONS) {
      const [key, minimum] = NUMBER_OPTIONS[/** @type {keyof typeof NUMBER_OPTIONS} */ (flag)];
      const number = Number(value);
      if (!/^\d+$/.test(value) || !Number.isSafeInteger(number) || number < minimum) {
        throw new UsageError(`${flag} must be an integer of at least ${minimum}`);
      }
      parsed[key] = number;
    } else if (flag === "--binary" || flag === "--work" || flag === "--build-target" || flag === "--binaries") {
      parsed[flag === "--build-target" ? "buildTarget" : flag.slice(2)] = resolve(cwd, value);
    } else if (flag === "--profile") {
      const profiles = [...new Set(value.split(","))];
      const unknown = profiles.find((profile) => !PROFILES.includes(profile));
      if (unknown !== undefined) throw new UsageError(`unknown profile ${unknown}`);
      parsed.profiles = profiles;
    } else if (flag === "--tour") {
      const tour = TOURS.find((name) => name === value);
      if (tour === undefined) throw new UsageError(`unknown tour ${value}`);
      parsed.tour = tour;
    } else if (flag === "--app") {
      if (!(value in APPS)) throw new UsageError(`unknown app ${value}`);
      parsed.app = value;
    } else if (flag === "--display") {
      const display = DISPLAYS.find((name) => name === value);
      if (display === undefined) throw new UsageError(`unknown display ${value}`);
      parsed.display = display;
    } else if (flag === "--allow-failed-views") {
      const views = [...new Set(value.split(","))];
      const unknown = views.find((view) => !VIEWS_WITH_ERRORS.includes(view));
      if (unknown !== undefined) throw new UsageError(`${unknown} is not a view whose errors the tour records`);
      parsed.allowFailedViews = views;
    } else if (flag === "--commit" || flag === "--baseline") {
      if (!/^[0-9A-Za-z][0-9A-Za-z._/~^-]*$/.test(value)) throw new UsageError(`${value} is not a commit name`);
      parsed[flag.slice(2)] = value;
    } else {
      throw new UsageError(`unknown option ${flag}`);
    }
  }
  if ((parsed.binary === null) === (parsed.commit === null)) throw new UsageError("give either --commit or --binary");
  if (parsed.app === GPUI) {
    if (parsed.binary === null || parsed.baseline !== null) throw new UsageError(`--app ${GPUI} runs only an existing --binary`);
    if (parsed.display === "broadway") throw new UsageError(`--app ${GPUI} cannot draw on Broadway; give --display`);
  }
  if (parsed.profiles === undefined) throw new UsageError("--profile is required");
  if (parsed.work === undefined) throw new UsageError("--work is required");
  if (/** @type {number} */ (parsed.cpuMinutes) > /** @type {number} */ (parsed.idleMinutes)) {
    throw new UsageError("--cpu-minutes cannot exceed --idle-minutes");
  }
  if (parsed.repeats === 0 && !parsed.strace) throw new UsageError("--repeats 0 needs --strace");
  parsed.buildTarget ??= join(home, ".cache", "ganbaru-targets", "app-run");
  parsed.binaries ??= join(home, ".cache", "ganbaru-targets", "app-run-binaries");
  return /** @type {AppRunOptions} */ (/** @type {unknown} */ (parsed));
}

/**
 * Proportional memory of one or more processes in kB. `used` is `Pss` plus `SwapPss`, so memory
 * the kernel swapped out never looks freed; the other fields split it.
 * @typedef {{ used: number, anonymous: number, file: number, shared: number, swapped: number }} MemorySplit
 */

/** The `smaps_rollup` line each part of {@link MemorySplit} comes from. */
const ROLLUP_PARTS = /** @type {const} */ ({ anonymous: "Pss_Anon", file: "Pss_File", shared: "Pss_Shmem", swapped: "SwapPss" });

/**
 * Memory of one process from its `/proc/<pid>/smaps_rollup` text.
 * @param {string} text
 * @returns {MemorySplit | null} Null when a line is missing, as for a process that just ended.
 */
export function parseSmapsRollup(text) {
  const kb = (/** @type {string} */ name) => {
    const match = new RegExp(`^${name}:\\s+(\\d+)\\s+kB$`, "m").exec(text);
    return match ? Number(match[1]) : Number.NaN;
  };
  const split = {
    used: kb("Pss") + kb("SwapPss"),
    anonymous: kb(ROLLUP_PARTS.anonymous),
    file: kb(ROLLUP_PARTS.file),
    shared: kb(ROLLUP_PARTS.shared),
    swapped: kb(ROLLUP_PARTS.swapped),
  };
  return Object.values(split).some(Number.isNaN) ? null : split;
}

/** Factors to kB of the units in DRM `fdinfo` files; a number without a unit counts bytes. */
const DRM_UNITS = /** @type {Readonly<Record<string, number>>} */ ({ "": 1 / 1024, KiB: 1, MiB: 1024, GiB: 1024 * 1024 });

/**
 * Graphics memory of one DRM client.
 * @typedef {{ client: string, kb: number }} DrmClient `client` names the device and the client on it.
 */

/**
 * The DRM client of one descriptor from its `/proc/<pid>/fdinfo/<fd>` text.
 * @param {string} text
 * @returns {DrmClient | null} Null for a descriptor that is no DRM client.
 */
export function parseDrmClient(text) {
  const id = /^drm-client-id:\s*(\d+)$/m.exec(text)?.[1];
  if (id === undefined) return null;
  const device = /^drm-pdev:\s*(\S+)$/m.exec(text)?.[1] ?? "";
  let kb = 0;
  for (const [, amount, unit] of text.matchAll(/^drm-memory-(?:gtt|vram):\s*(\d+) ?(KiB|MiB|GiB|)$/gm)) kb += Number(amount) * DRM_UNITS[unit];
  return { client: `${device} ${id}`, kb };
}

/**
 * Graphics memory of every client, counted once although several descriptors can name one client.
 * @param {readonly DrmClient[]} clients
 * @returns {number} In kB.
 */
export function sumGraphicsMemory(clients) {
  return [...new Map(clients.map(({ client, kb }) => [client, kb])).values()].reduce((sum, kb) => sum + kb, 0);
}

/**
 * CPU ticks the whole machine spent busy since boot, from `/proc/stat`. Guest time is already
 * part of user time, and waiting for a disk counts as idle.
 * @param {string} text
 * @returns {number}
 */
export function parseBusyTicks(text) {
  const [user, nice, system, , , irq, softirq, steal] = (text.match(/^cpu +(.*)$/m)?.[1] ?? "").split(" ").map(Number);
  return user + nice + system + irq + softirq + steal;
}

/**
 * Fields of `/proc/<pid>/stat`. The command name may hold spaces and parentheses, so the fields
 * are read after its last closing parenthesis.
 * @param {string} text
 * @returns {{ comm: string, ppid: number, utimeTicks: number, stimeTicks: number, startTicks: number } | null}
 */
export function parseProcStat(text) {
  const open = text.indexOf("(");
  const close = text.lastIndexOf(")");
  if (open < 0 || close < open) return null;
  const rest = text.slice(close + 2).trim().split(/\s+/);
  if (rest.length < 20) return null;
  return {
    comm: text.slice(open + 1, close),
    ppid: Number(rest[1]),
    utimeTicks: Number(rest[11]),
    stimeTicks: Number(rest[12]),
    startTicks: Number(rest[19]),
  };
}

/**
 * Voluntary context switches from one thread's `/proc/<pid>/task/<tid>/status` text.
 * @param {string} text
 * @returns {number}
 */
export function parseVoluntarySwitches(text) {
  const match = /^voluntary_ctxt_switches:\s+(\d+)$/m.exec(text);
  return match ? Number(match[1]) : 0;
}

/**
 * Which column a process of the app's tree counts in.
 * @param {string} comm Command name from `/proc/<pid>/stat`.
 * @param {string | null} exe Resolved executable path, or null when unreadable.
 * @param {string} binary Resolved path of the binary under test.
 * @returns {"main" | "web" | "network" | "other"}
 */
export function classifyProcess(comm, exe, binary) {
  if (exe === binary) return "main";
  const name = exe ? basename(exe) : comm;
  if (name.startsWith("WebKitWebProces")) return "web";
  if (name.startsWith("WebKitNetworkPr")) return "network";
  return "other";
}

/**
 * @typedef {Record<(typeof PROCESS_KINDS)[number], MemorySplit>} MemoryByKind
 */

/**
 * Sum memory per process kind.
 * @param {readonly { kind: "main" | "web" | "network" | "other", memory: MemorySplit }[]} processes
 * @returns {MemoryByKind}
 */
export function sumMemory(processes) {
  const none = () => ({ used: 0, anonymous: 0, file: 0, shared: 0, swapped: 0 });
  const sums = { main: none(), web: none(), network: none(), other: none(), total: none() };
  for (const { kind, memory } of processes) {
    for (const part of /** @type {(keyof MemorySplit)[]} */ (Object.keys(memory))) {
      sums[kind][part] += memory[part];
      sums.total[part] += memory[part];
    }
  }
  return sums;
}

/**
 * The least-squares slope of evenly spaced values, which one noisy sample moves less than the
 * difference between the first and the last.
 * @param {readonly number[]} values
 * @returns {number | null} Null below two values.
 */
export function slope(values) {
  if (values.length < 2) return null;
  const middle = (values.length - 1) / 2;
  let products = 0;
  let squares = 0;
  for (const [index, value] of values.entries()) {
    products += (index - middle) * value;
    squares += (index - middle) ** 2;
  }
  return products / squares;
}

/**
 * Header of a SQLite write-ahead log, or null when `bytes` is not one.
 * @param {Uint8Array} bytes At least the first 32 bytes of the file.
 * @returns {{ pageSize: number, checkpointSeq: number, salt1: number, salt2: number } | null}
 */
export function parseWalHeader(bytes) {
  if (bytes.length < 32) return null;
  const view = new DataView(bytes.buffer, bytes.byteOffset, 32);
  const magic = view.getUint32(0);
  if (magic !== 0x377f0682 && magic !== 0x377f0683) return null;
  const rawPageSize = view.getUint32(8);
  const pageSize = rawPageSize === 1 ? 65536 : rawPageSize;
  if (pageSize < 512 || pageSize > 65536 || (pageSize & (pageSize - 1)) !== 0) return null;
  return {
    pageSize,
    checkpointSeq: view.getUint32(12),
    salt1: view.getUint32(16),
    salt2: view.getUint32(20),
  };
}

/**
 * Whether a 24-byte WAL frame header belongs to the generation `header` starts.
 * @param {Uint8Array} frame
 * @param {{ salt1: number, salt2: number }} header
 */
export function walFrameMatches(frame, header) {
  if (frame.length < 24) return false;
  const view = new DataView(frame.buffer, frame.byteOffset, 24);
  return view.getUint32(8) === header.salt1 && view.getUint32(12) === header.salt2;
}

/**
 * @typedef {{ generation: string, frames: number, frameBytes: number }} WalObservation
 */

/**
 * Bytes of WAL frames appended between two observations of one log. A new generation (a
 * checkpoint restarted the log) counts all of its frames, since each was written after the
 * restart; frames a previous generation gained after its last observation are not seen.
 * @param {WalObservation | null} previous
 * @param {WalObservation} current
 * @returns {number}
 */
export function walBytesWritten(previous, current) {
  if (previous === null) return 0;
  if (previous.generation !== current.generation) return current.frames * current.frameBytes;
  return Math.max(0, current.frames - previous.frames) * current.frameBytes;
}

/**
 * The port the installed app serves LAN sync on, read from its Rust constant.
 * @param {string} source Text of {@link COORDINATOR_PORT_SOURCE}.
 * @returns {number}
 * @throws {Error} When the constant is missing.
 */
export function coordinatorPort(source) {
  const literal = /^pub const COORDINATOR_PORT: u16 = ([\d_]+);$/m.exec(source)?.[1];
  if (literal === undefined) throw new Error(`${COORDINATOR_PORT_SOURCE} declares no COORDINATOR_PORT`);
  return Number(literal.replaceAll("_", ""));
}

/**
 * Connections and bindings in `strace` output that leave loopback, `allowedRoot`, and
 * {@link ALLOWED_SYSTEM_SOCKETS}.
 * An accepted connection names its peer, so a listener that served anyone outside shows up too.
 * A `listen` names no address: it is reported unless the same thread bound that descriptor
 * before, because the kernel gives an unbound socket a port on every address.
 * @param {string} text `strace -f` output of the {@link TRACED_NETWORK_CALLS}.
 * @param {string} allowedRoot Folder whose unix sockets are allowed.
 * @param {number} heldPort Port this script holds on 127.0.0.1. An attempt to bind it on every
 *   IPv4 address is counted as refused when the kernel answered that it is in use, and reported
 *   with any other answer or none.
 * @param {readonly string[]} [displaySockets] Unix sockets the app reaches its display through.
 * @returns {{ checked: number, outside: string[], refused: number }}
 */
export function summarizeNetworkCalls(text, allowedRoot, heldPort, displaySockets = []) {
  let checked = 0;
  let refused = 0;
  /** @type {string[]} */
  const outside = [];
  /**
   * Attempts on the held port whose result is on a later line, by thread.
   * @type {Map<string, { line: string, descriptor: string }>}
   */
  const pending = new Map();
  /**
   * Descriptors a thread bound and did not listen on yet.
   * @type {Set<string>}
   */
  const bound = new Set();
  for (const line of text.split("\n")) {
    const thread = /^(\d+)\s/.exec(line)?.[1] ?? "";
    const waiting = pending.get(thread);
    if (waiting !== undefined && line.includes("<... bind resumed>")) {
      pending.delete(thread);
      if (PORT_IN_USE.test(line)) {
        refused++;
        bound.delete(waiting.descriptor);
      } else {
        outside.push(`${waiting.line} ${line.trim()}`);
      }
      continue;
    }
    const listening = /\blisten\((\d+),/.exec(line);
    if (listening) {
      checked++;
      if (!bound.delete(`${thread}:${listening[1]}`)) outside.push(line.trim());
      continue;
    }
    const binding = /\bbind\((\d+),/.exec(line);
    if (binding && !/= -1 E/.test(line)) bound.add(`${thread}:${binding[1]}`);
    // A call another thread interrupted prints its result on a separate `<... name resumed>` line,
    // which is where an accept names its peer.
    const call = /(?:\b(connect|bind|sendto|sendmsg|sendmmsg|accept4?)\(\d+,|<\.\.\. (accept4?) resumed>).*?sa_family=(AF_\w+)(.*)$/.exec(line);
    if (!call) continue;
    checked++;
    const syscall = call[1] ?? call[2];
    const [, , , family, rest] = call;
    if (family === "AF_UNIX") {
      // A unix socket peer is always on this machine; what it reached shows in its own connect.
      if (syscall.startsWith("accept")) continue;
      const path = /sun_path=(@?)"([^"]*)"/.exec(rest);
      if (!path) continue;
      // Binding an abstract name (sd-bus autobind) reaches nothing; Broadway's socket is an
      // abstract name spelled as a path inside the run root.
      if (syscall === "bind" && path[1] === "@") continue;
      if (normalize(path[2]).startsWith(`${allowedRoot}/`)) continue;
      if (displaySockets.includes(path[2])) continue;
      if (path[1] === "" && ALLOWED_SYSTEM_SOCKETS.includes(path[2])) continue;
    } else if (family === "AF_INET") {
      const address = /inet_addr\("([^"]+)"\)/.exec(rest);
      if (address && address[1].startsWith("127.")) continue;
      if (syscall === "bind" && address?.[1] === "0.0.0.0" && rest.includes(`sin_port=htons(${heldPort})`)) {
        if (PORT_IN_USE.test(line)) {
          refused++;
          continue;
        }
        if (line.includes("<unfinished ...>")) {
          pending.set(thread, { line: line.trim(), descriptor: `${thread}:${binding?.[1]}` });
          continue;
        }
      }
    } else if (family === "AF_INET6") {
      const address = /inet_pton\(AF_INET6, "([^"]+)"/.exec(rest);
      if (address && (address[1] === "::1" || address[1] === "::ffff:127.0.0.1")) continue;
    } else if (family === "AF_NETLINK" || family === "AF_UNSPEC") {
      continue;
    }
    outside.push(line.trim());
  }
  return { checked, outside: [...outside, ...[...pending.values()].map((call) => call.line)], refused };
}

/**
 * Identical calls grouped with their count, ignoring the process id, time, and descriptor so
 * repeated probes print once.
 * @param {readonly string[]} lines Lines from {@link summarizeNetworkCalls}.
 * @returns {{ call: string, count: number, firstEpochMs: number | null }[]} Groups in order of
 *   first appearance, with the time of the first call when `strace -ttt` recorded one.
 */
export function groupNetworkCalls(lines) {
  /** @type {Map<string, { count: number, firstEpochMs: number | null }>} */
  const groups = new Map();
  for (const line of lines) {
    const [, time, rest] = /** @type {RegExpExecArray} */ (/^(?:\d+\s+)?(?:(\d+\.\d+)\s+)?(.*)$/s.exec(line));
    const call = rest.replace(/^(\w+)\(\d+,/, "$1(fd,");
    const group = groups.get(call);
    if (group) group.count++;
    else groups.set(call, { count: 1, firstEpochMs: time === undefined ? null : Number(time) * 1000 });
  }
  return [...groups].map(([call, group]) => ({ call, ...group }));
}

/**
 * The tour step running at `epochMs`, so an unexpected connection names the surface to look at.
 * @param {readonly TourStepEvidence[]} steps
 * @param {number | null} epochMs
 * @returns {string}
 */
export function tourStepAt(steps, epochMs) {
  if (epochMs === null || steps.length === 0) return "at an unknown step";
  const started = steps.filter((step) => step.startedAtEpochMs <= epochMs);
  if (started.length === 0) return "before the tour";
  const last = started[started.length - 1];
  return started.length === steps.length ? `in or after the last step, ${last.step}` : `in ${last.step}`;
}

/**
 * The median of `values` and their range.
 * @param {readonly number[]} values
 * @returns {{ median: number, min: number, max: number, count: number } | null}
 */
export function spread(values) {
  const valid = values.filter(Number.isFinite).sort((a, b) => a - b);
  if (valid.length === 0) return null;
  const middle = Math.floor(valid.length / 2);
  const median = valid.length % 2 === 1 ? valid[middle] : (valid[middle - 1] + valid[middle]) / 2;
  return { median, min: valid[0], max: valid[valid.length - 1], count: valid.length };
}

/**
 * One table cell: the median, then the range when repeats differ.
 * @param {readonly number[]} values
 * @param {number} digits Decimal places.
 */
export function formatSpread(values, digits) {
  const summary = spread(values);
  if (!summary) return "n/a";
  const median = summary.median.toFixed(digits);
  if (summary.count === 1 || summary.min === summary.max) return median;
  return `${median} (${summary.min.toFixed(digits)} to ${summary.max.toFixed(digits)})`;
}

/**
 * @typedef {object} RunResult
 * @property {number | null} launchMs
 * @property {number | null} weekDrawnMs Process start to the first frame after the events of the current week were drawn.
 * @property {string[]} excludedViews Main views the app does not have.
 * @property {Partial<Record<string, MemoryByKind>>} memory Memory per sampled phase and `idle`, in the order sampled.
 * @property {Partial<Record<string, number>>} visited How many rows a visiting phase opened.
 * @property {number | null} cpuSeconds
 * @property {number | null} voluntarySwitches
 * @property {number | null} walBytes
 * @property {number | null} tourSteps
 * @property {string[]} unchangedSteps Tour steps whose open state had as many elements as before.
 * @property {ViewError[]} viewErrors Errors of allowed views, in the order shown.
 * @property {number | null} weekSteps
 * @property {number} loadBefore One minute load average before the launch.
 * @property {number | null} otherCpuLaunch CPU cores other processes kept busy until usable paint.
 * @property {number | null} otherCpuRun The same over the whole run.
 * @property {string | null} failure
 */

/**
 * @typedef {{ step: string, startedAtEpochMs: number, elementsBefore?: number, elementsOpen?: number, loadedItems?: number }} TourStepEvidence
 */

/** @typedef {{ view: string, error: string }} ViewError An error a main view showed instead of its data. */

/**
 * Why a run must stop over a view's error, or null when every one is of an allowed view.
 * @param {readonly ViewError[]} errors
 * @param {readonly string[]} allowed
 * @returns {string | null}
 */
export function viewErrorProblem(errors, allowed) {
  const refused = errors.find(({ view }) => !allowed.includes(view));
  return refused === undefined ? null : `view ${refused.view} shows an error: ${refused.error}`;
}

/**
 * Why the tour does not prove that Notes and Chat showed their data, or null when it does. The
 * driver reports `loadedItems` only after the view's store finished loading without an error.
 * @param {readonly TourStepEvidence[]} steps
 * @param {string} profile A seeded profile must show rows; `empty` has none.
 * @param {readonly string[]} allowed Views that may have failed.
 * @returns {string | null}
 */
export function identityViewProblem(steps, profile, allowed) {
  for (const name of IDENTITY_VIEW_STEPS) {
    if (allowed.some((view) => name === `view ${view}`)) continue;
    const step = steps.find((candidate) => candidate.step === name);
    if (typeof step?.loadedItems !== "number") return `${name} did not report a loaded state`;
    if (profile !== "empty" && step.loadedItems === 0) return `${name} loaded nothing from the seeded vault`;
  }
  return null;
}

/** @typedef {{ surface: string, reason: string }} Exclusion A surface that the tour left out. */

/**
 * Main views that an app reports as left out, because it does not have them.
 * @param {readonly Exclusion[] | undefined} exclusions
 * @returns {string[]}
 */
export function excludedViews(exclusions) {
  return (exclusions ?? []).flatMap(({ surface }) => /^view (\w+)$/.exec(surface)?.[1] ?? []);
}

/**
 * Tour steps that left the element count unchanged while open, which usually means the step
 * did nothing (a shortcut that was swallowed, a view that did not mount). An app that cannot count
 * elements reports no counts, and its steps say nothing here.
 * @param {readonly TourStepEvidence[]} steps
 * @returns {string[]}
 */
export function unchangedTourSteps(steps) {
  return steps
    .filter((step) => step.elementsOpen !== undefined && step.elementsOpen === step.elementsBefore)
    .map((step) => step.step);
}

/**
 * Table rows: a label and how to read one run's value.
 * @param {AppRunOptions} options
 * @returns {{ label: string, digits: number, value: (run: RunResult) => number | null }[]}
 */
export function metricRows(options) {
  /** @type {{ label: string, digits: number, value: (run: RunResult) => number | null }[]} */
  const rows = [
    { label: "Launch to usable paint (ms)", digits: 0, value: (run) => run.launchMs },
    { label: "Process start to the drawn week (ms)", digits: 0, value: (run) => run.weekDrawnMs },
  ];
  const phases = [["launched", "after launch"], ["toured", "after tour"], ["idle", `after ${options.idleMinutes} idle min`]];
  for (const [phase, phaseLabel] of phases) {
    for (const kind of /** @type {const} */ (["main", "web", "network", "total"])) {
      const label = kind === "total" ? "all processes" : `${kind} process`;
      rows.push({ label: `Memory ${phaseLabel}, ${label} (MB)`, digits: 1, value: (run) => toMb(run.memory[phase]?.[kind].used) });
    }
  }
  rows.push({
    label: `Memory growth from launch to after ${options.idleMinutes} idle min, all processes (MB)`,
    digits: 1,
    value: (run) => {
      const launched = run.memory.launched?.total.used;
      const idle = run.memory.idle?.total.used;
      return launched === undefined || idle === undefined ? null : (idle - launched) / 1024;
    },
  });
  rows.push({
    label: `Calendar memory kept after ${options.calendarWeekSteps} held week steps, all processes (MB)`,
    digits: 1,
    value: (run) => {
      const before = run.memory["calendar-before"]?.total.used;
      const after = run.memory["calendar-after"]?.total.used;
      return before === undefined || after === undefined ? null : (after - before) / 1024;
    },
  });
  rows.push({ label: `CPU over ${options.cpuMinutes} idle min (s)`, digits: 2, value: (run) => run.cpuSeconds });
  rows.push({ label: `Voluntary context switches over ${options.cpuMinutes} idle min`, digits: 0, value: (run) => run.voluntarySwitches });
  rows.push({ label: `WAL bytes written over ${options.cpuMinutes} idle min (KB)`, digits: 1, value: (run) => (run.walBytes === null ? null : run.walBytes / 1024) });
  rows.push({ label: "Tour steps completed", digits: 0, value: (run) => run.tourSteps });
  rows.push({ label: "Held week steps landed", digits: 0, value: (run) => run.weekSteps });
  rows.push({ label: "Machine load over 1 min before launch", digits: 2, value: (run) => run.loadBefore });
  rows.push({ label: "CPU cores other processes used during launch", digits: 2, value: (run) => run.otherCpuLaunch });
  rows.push({ label: "CPU cores other processes used during the run", digits: 2, value: (run) => run.otherCpuRun });
  return rows;
}

/**
 * @typedef {object} LaunchTally Launches of one build on one profile, the first open included.
 * @property {number} started
 * @property {string[]} failures One entry per launch that never reached usable paint.
 */

/** @typedef {{ label: string, runs: readonly RunResult[], launches: LaunchTally }} Column */

/**
 * Why the numbers of these runs are not those of a full tour, or null when they are. It goes
 * into the column headings, so no number can be copied without it.
 * @param {readonly RunResult[]} runs
 * @returns {string | null}
 */
export function partialReason(runs) {
  const views = [...new Set(runs.flatMap((run) => run.viewErrors.map(({ view }) => view)))];
  const missing = [...new Set(runs.flatMap((run) => run.excludedViews))];
  const stopped = runs.filter((run) => run.failure !== null).length;
  const reasons = [
    ...(views.length > 0 ? [`${views.join(", ")} failed`] : []),
    ...(missing.length > 0 ? [`no ${missing.join(", ")}`] : []),
    ...(stopped > 0 ? [`${stopped} of ${runs.length} runs stopped early`] : []),
  ];
  return reasons.length === 0 ? null : `PARTIAL: ${reasons.join("; ")}`;
}

/**
 * How many launches failed, to stand beside a launch time, or nothing when none did.
 * @param {LaunchTally} launches
 */
function failedLaunches({ started, failures }) {
  return failures.length === 0 ? "" : `, ${failures.length} of ${started} launches FAILED`;
}

/**
 * The Markdown table of every build's runs on one profile, one column per build.
 * @param {AppRunOptions} options
 * @param {string} profile
 * @param {readonly Column[]} builds
 * @returns {string}
 */
export function renderTable(options, profile, builds) {
  const header = ["Metric", ...builds.map(({ label, runs }) => {
    const partial = partialReason(runs);
    return `${label} (${runs.length} runs${partial === null ? "" : `, ${partial}`})`;
  })];
  const lines = [
    `App runs on profile \`${profile}\`: median (range) over repeats.`,
    "",
    `| ${header.join(" | ")} |`,
    `| ${header.map(() => "---").join(" | ")} |`,
  ];
  metricRows(options).forEach((row, index) => {
    const cells = builds.map((build) => formatSpread(
      build.runs.map(row.value).filter((value) => value !== null).map(Number),
      row.digits,
    ) + (index === 0 ? failedLaunches(build.launches) : ""));
    lines.push(`| ${row.label} | ${cells.join(" | ")} |`);
  });
  const launches = builds.flatMap((build) => build.launches.failures.map((failure) => `- ${build.label}, ${failure}`));
  if (launches.length > 0) lines.push("", "Launches that never reached usable paint:", ...launches);
  const failures = builds.flatMap((build) => build.runs
    .map((run, index) => (run.failure ? `- ${build.label} repeat ${index + 1}: ${run.failure}` : null))
    .filter((line) => line !== null));
  if (failures.length > 0) lines.push("", "Failures:", ...failures);
  const unchanged = builds.flatMap((build) => build.runs
    .map((run, index) => (run.unchangedSteps.length > 0
      ? `- ${build.label} repeat ${index + 1}: ${run.unchangedSteps.join(", ")}`
      : null))
    .filter((line) => line !== null));
  if (unchanged.length > 0) lines.push("", "Tour steps that changed no element count:", ...unchanged);
  const viewErrors = builds.flatMap((build) => build.runs.flatMap((run, index) => run.viewErrors
    .map(({ view, error }) => `- ${build.label} repeat ${index + 1}, ${view}: ${error}`)));
  if (viewErrors.length > 0) lines.push("", "Views that showed an error instead of their data:", ...viewErrors);
  return lines.join("\n");
}

/** @param {number | undefined} kb */
function toMb(kb) {
  return kb === undefined ? null : kb / 1024;
}

/** @param {string} kind */
function processLabel(kind) {
  return kind === "total" ? "all" : kind;
}

/**
 * Memory at the end of every round that counts for growth, or nothing when a run has too few.
 * @param {RunResult} run
 * @param {(typeof PROCESS_KINDS)[number]} kind
 * @returns {number[]} In MB.
 */
function steadyRounds(run, kind) {
  const values = [];
  for (let round = FIRST_STEADY_ROUND; run.memory[`round ${round}`] !== undefined; round++) {
    values.push(Number(run.memory[`round ${round}`]?.[kind].used) / 1024);
  }
  return values.length < 2 ? [] : values;
}

/**
 * The memory tables of one build: every checkpoint split by process and kind of memory, then what
 * each further round of use added. The change between two rounds shows how far a single round
 * strays, which a growth smaller than it cannot be told from.
 * @param {string} profile
 * @param {Pick<Column, "label" | "runs">} build
 * @returns {string}
 */
export function renderMemory(profile, { label, runs }) {
  const phases = [...new Set(runs.flatMap((run) => Object.keys(run.memory)))];
  const used = PROCESS_KINDS.filter((kind) => kind !== "other" || runs.some((run) => Object.values(run.memory).some((sample) => sample?.other.used)));
  const cell = (/** @type {string} */ phase, /** @type {(typeof used)[number]} */ kind, /** @type {keyof MemorySplit} */ part) =>
    formatSpread(runs.map((run) => toMb(run.memory[phase]?.[kind][part])).filter((value) => value !== null).map(Number), 1);
  const partial = partialReason(runs);
  const heading = (/** @type {string} */ name) => (partial === null ? name : `${name}, PARTIAL`);
  const lines = [
    `Memory of ${label} on profile \`${profile}\` in MB, median (range) over repeats. Used is Pss plus SwapPss.${partial === null ? "" : ` ${partial}.`}`,
    "",
    `| Checkpoint | Process | ${["Used", "Anonymous", "File", "Shared", "Swapped"].map(heading).join(" | ")} |`,
    "| --- | --- | ---: | ---: | ---: | ---: | ---: |",
  ];
  for (const phase of phases) {
    const visited = runs.map((run) => run.visited[phase]).find((count) => count !== undefined);
    const checkpoint = visited === undefined ? phase : `${visited} ${phase}`;
    for (const kind of used) {
      const cells = /** @type {const} */ (["used", "anonymous", "file", "shared", "swapped"]).map((part) => cell(phase, kind, part));
      lines.push(`| ${checkpoint} | ${processLabel(kind)} | ${cells.join(" | ")} |`);
    }
  }
  if (runs.every((run) => steadyRounds(run, "total").length === 0)) return lines.join("\n");
  lines.push(
    "",
    `Memory each round added from round ${FIRST_STEADY_ROUND} on, in MB: the slope over the rounds of a run, then the change from one round to the next, each as median (range).`,
    "",
    `| Process | ${heading("Added per round")} | ${heading("Change between two rounds")} |`,
    "| --- | ---: | ---: |",
  );
  for (const kind of used) {
    const rounds = runs.map((run) => steadyRounds(run, kind));
    const slopes = rounds.map(slope).filter((value) => value !== null).map(Number);
    const changes = rounds.flatMap((values) => values.slice(1).map((value, index) => value - values[index]));
    lines.push(`| ${processLabel(kind)} | ${formatSpread(slopes, 2)} | ${formatSpread(changes, 2)} |`);
  }
  return lines.join("\n");
}

/**
 * How much longer each seeded vault takes to usable paint than the empty one, from the medians.
 * @param {readonly { label: string, runs: Readonly<Record<string, readonly RunResult[]>>, launches: Readonly<Record<string, LaunchTally>> }[]} builds Runs and launches by profile.
 * @param {readonly string[]} profiles
 * @returns {string | null} Null unless `empty` ran together with another profile.
 */
export function renderLaunchRatios(builds, profiles) {
  const seeded = profiles.filter((profile) => profile !== "empty");
  if (seeded.length === profiles.length || seeded.length === 0) return null;
  const median = (/** @type {readonly RunResult[]} */ runs) =>
    spread(runs.map((run) => run.launchMs).filter((value) => value !== null).map(Number))?.median ?? null;
  const lines = [
    `| Metric | ${builds.map((build) => build.label).join(" | ")} |`,
    `| --- | ${builds.map(() => "---").join(" | ")} |`,
  ];
  for (const profile of seeded) {
    const cells = builds.map((build) => {
      const empty = median(build.runs.empty);
      const value = median(build.runs[profile]);
      return (empty === null || value === null ? "n/a" : (value / empty).toFixed(2)) + failedLaunches(build.launches[profile]);
    });
    lines.push(`| Launch to usable paint, \`${profile}\` over \`empty\` | ${cells.join(" | ")} |`);
  }
  return lines.join("\n");
}

/**
 * Refuses run folders whose Unix sockets would exceed the kernel's path limit, which the session
 * bus and Broadway otherwise only report after the builds are done.
 * @param {readonly string[]} roots Root of every run.
 * @throws {UsageError}
 */
export function checkSocketPaths(roots) {
  const limit = MAX_SOCKET_PATH_BYTES - SOCKET_NAME_BYTES;
  for (const root of roots) {
    const excess = Buffer.byteLength(runFolders(root).runtime) - limit;
    if (excess > 0) throw new UsageError(`--work is ${excess} bytes too long for the Unix sockets under ${root}`);
  }
}

/**
 * @typedef {object} RunFolders
 * @property {string} root
 * @property {string} home
 * @property {string} config
 * @property {string} data
 * @property {string} cache
 * @property {string} state
 * @property {string} runtime
 * @property {string} documents
 * @property {string} vault
 */

/**
 * Folders of one throwaway run root.
 * @param {string} root
 * @returns {RunFolders}
 */
export function runFolders(root) {
  const home = join(root, "home");
  return {
    root,
    home,
    config: join(home, ".config"),
    data: join(home, ".local", "share"),
    cache: join(home, ".cache"),
    state: join(home, ".local", "state"),
    runtime: join(root, "run"),
    documents: join(home, "Documents"),
    vault: join(root, "vault"),
  };
}

/**
 * The whole environment of an app run: nothing is inherited, so no session bus, keyring, agent
 * socket, or provider CLI of the person running the script reaches the app. Only a run that draws in
 * their session gets their display.
 * @param {RunFolders} folders
 * @param {{ env: Readonly<Record<string, string>> } | null} display Display to draw on, or null for a display server itself.
 * @param {string | null} token App run token, or null for the priming launch.
 * @param {boolean} [logGc] Ask JavaScriptCore to log every collection with the heap size it left.
 * @returns {Record<string, string>}
 */
export function isolatedEnv(folders, display, token, logGc = false) {
  /** @type {Record<string, string>} */
  const env = {
    HOME: folders.home,
    USER: "app-run",
    LOGNAME: "app-run",
    PATH: "/usr/bin:/bin",
    LANG: "C.UTF-8",
    XDG_CONFIG_HOME: folders.config,
    XDG_DATA_HOME: folders.data,
    XDG_CACHE_HOME: folders.cache,
    XDG_STATE_HOME: folders.state,
    XDG_RUNTIME_DIR: folders.runtime,
    XDG_DATA_DIRS: "/usr/local/share:/usr/share",
    XDG_CONFIG_DIRS: "/etc/xdg",
    DBUS_SYSTEM_BUS_ADDRESS: `unix:path=${join(folders.runtime, "no-system-bus")}`,
    GSETTINGS_BACKEND: "memory",
    ...display?.env,
  };
  if (token !== null) env[APP_RUN_ENV] = token;
  if (logGc) env.JSC_logGC = "1";
  return env;
}

/**
 * A session bus configuration that listens only inside `runtime` and activates no services.
 * @param {string} runtime
 */
export function sessionBusConfig(runtime) {
  return `<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <keep_umask/>
  <listen>unix:dir=${runtime}</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
`;
}

/**
 * The primed app state with the run's vault active and nothing else remembered.
 * @param {Record<string, unknown>} template App state the binary wrote on its priming launch.
 * @param {string} vault Path of the run's vault copy.
 * @returns {Record<string, unknown>}
 */
export function appStateForVault(template, vault) {
  return { ...template, activeVaultPath: vault, recentVaultPaths: [vault] };
}

/**
 * The marker of an empty measurement vault, as the app writes for a new vault.
 * @param {string} createdAt ISO timestamp.
 */
export function emptyVaultMarker(createdAt) {
  return {
    app: VAULT_APP_MARKER,
    schemaVersion: VAULT_SCHEMA_VERSION,
    vaultId: MEASUREMENT_VAULT_ID,
    displayName: "Measurement empty",
    createdAt,
    hasData: false,
  };
}

/**
 * The one-shot request the app's claim checks.
 * @param {string} token
 * @param {number} nowMs
 * @param {AppRunOptions} options
 */
export function appRunRequest(token, nowMs, options) {
  return {
    harnessVersion: APP_RUN_HARNESS_VERSION,
    token,
    vaultId: MEASUREMENT_VAULT_ID,
    createdAtMs: nowMs,
    plan: {
      tour: options.tour,
      sampleHoldMs: options.sampleHoldMs,
      tourStepMs: options.tourStepMs,
      calendarWeekSteps: options.calendarWeekSteps,
      calendarSettleMs: options.calendarSettleMs,
      visitedItems: options.visitedItems,
      rounds: options.rounds,
      roundSettleMs: options.roundSettleMs,
    },
  };
}

/**
 * Whether the vault database has a person identity.
 * @param {string} path
 */
export function hasPersonIdentity(path) {
  const database = new DatabaseSync(path, { readOnly: true });
  try {
    return database.prepare("SELECT 1 FROM contacts_local_identity").get() !== undefined;
  } finally {
    database.close();
  }
}

/**
 * Listens on `port` of 127.0.0.1 until this process ends and drops whoever connects. While it
 * listens the kernel refuses the same port on every address, where the app opens its LAN sync
 * listener; the app then logs the error and starts neither the listener nor its announcements.
 * The server does not keep the process alive.
 * @param {number} port
 * @returns {Promise<import("node:net").Server>}
 * @throws {Error} When the port is taken.
 */
export function holdPort(port) {
  return new Promise((resolveHeld, reject) => {
    const server = createServer((socket) => socket.destroy());
    server.once("error", (error) => {
      const taken = "code" in error && error.code === "EADDRINUSE";
      reject(taken
        ? new Error(`port ${port}, which Ganbaru serves LAN sync on, is already in use; quit the Ganbaru or app run that holds it`)
        : error);
    });
    server.listen({ port, host: "127.0.0.1" }, () => resolveHeld(server.unref()));
  });
}

/**
 * The last `count` non-empty lines of `text`.
 * @param {string} text
 * @param {number} count
 */
export function tailLines(text, count) {
  return text
    .split("\n")
    .filter((line) => line.trim() !== "")
    .slice(-count)
    .join("\n");
}

/**
 * The manifest kept beside a binary built from a clean checkout.
 * @typedef {{ commit: string, identifier: string, binary: string, sha256: string, builtAt: string }} BuildManifest
 */

/**
 * Why a stored build cannot stand for `commit`, or null when it can.
 * @param {unknown} manifest Parsed manifest file.
 * @param {string} commit Full hash of the commit asked for.
 * @param {string} sha256 Digest of the stored binary.
 * @returns {string | null}
 */
export function storedBuildProblem(manifest, commit, sha256) {
  if (typeof manifest !== "object" || manifest === null) return "its manifest is not an object";
  const record = /** @type {Record<string, unknown>} */ (manifest);
  for (const key of ["commit", "identifier", "binary", "sha256", "builtAt"]) {
    if (typeof record[key] !== "string" || record[key] === "") return `its manifest has no ${key}`;
  }
  if (record.commit !== commit) return `its manifest names commit ${String(record.commit)}`;
  if (record.sha256 !== sha256) return "its binary does not match the recorded SHA-256";
  return null;
}

// The rest of the file is the process and file system side, exercised by the app runs.

/**
 * SHA-256 of a file, read in blocks because a release binary is a few hundred megabytes.
 * @param {string} path
 */
function fileSha256(path) {
  const hash = createHash("sha256");
  const block = Buffer.alloc(4 * 1024 * 1024);
  const fd = openSync(path, "r");
  try {
    for (;;) {
      const length = readSync(fd, block, 0, block.length, null);
      if (length === 0) return hash.digest("hex");
      hash.update(block.subarray(0, length));
    }
  } finally {
    closeSync(fd);
  }
}

/**
 * The end of a log file, or a note that it is missing or empty.
 * @param {string} path
 * @param {number} count
 */
export function logTail(path, count) {
  const tail = tailLines(readText(path) ?? "", count);
  return tail === "" ? `(${path} is missing or empty)` : tail;
}

/** @param {number} ms */
export function sleep(ms) {
  return new Promise((resolveSleep) => setTimeout(resolveSleep, ms));
}

/** @param {string} path */
function readText(path) {
  try {
    return readFileSync(path, "utf8");
  } catch {
    return null;
  }
}

/**
 * Tauri configuration fields of the repository a binary was built from.
 * @param {string} root Repository root.
 * @returns {{ identifier: string, binaryName: string }}
 */
export function tauriIdentity(root) {
  const config = JSON.parse(readFileSync(join(root, "apps/client/src-tauri/tauri.conf.json"), "utf8"));
  if (typeof config.identifier !== "string" || typeof config.mainBinaryName !== "string") {
    throw new Error("tauri.conf.json has no identifier or mainBinaryName");
  }
  return { identifier: config.identifier, binaryName: config.mainBinaryName };
}

/**
 * Every process's parent, from `/proc`.
 * @returns {Map<number, number>}
 */
function parentMap() {
  const parents = new Map();
  for (const entry of readdirSync("/proc")) {
    if (!/^\d+$/.test(entry)) continue;
    const stat = readText(`/proc/${entry}/stat`);
    const parsed = stat ? parseProcStat(stat) : null;
    if (parsed) parents.set(Number(entry), parsed.ppid);
  }
  return parents;
}

/**
 * `root` and every process below it.
 * @param {number} root
 * @returns {number[]}
 */
export function processTree(root) {
  const parents = parentMap();
  /** @type {Map<number, number[]>} */
  const children = new Map();
  for (const [pid, ppid] of parents) {
    const list = children.get(ppid) ?? [];
    list.push(pid);
    children.set(ppid, list);
  }
  const tree = [];
  const pending = [root];
  while (pending.length > 0) {
    const pid = /** @type {number} */ (pending.pop());
    if (!parents.has(pid)) continue;
    tree.push(pid);
    pending.push(...(children.get(pid) ?? []));
  }
  return tree;
}

/** @param {number} pid */
function processExe(pid) {
  try {
    return readlinkSync(`/proc/${pid}/exe`);
  } catch {
    return null;
  }
}

/**
 * The app's main process below `launcher`, once it exists.
 * @param {number} launcher
 * @param {string} binary Resolved binary path.
 */
export function findMainProcess(launcher, binary) {
  return processTree(launcher).find((pid) => processExe(pid) === binary) ?? null;
}

/**
 * Memory per kind over the app's process tree.
 * @param {number} main
 * @param {string} binary
 * @returns {MemoryByKind}
 */
export function sampleMemory(main, binary) {
  const processes = [];
  for (const pid of processTree(main)) {
    const stat = readText(`/proc/${pid}/stat`);
    const parsed = stat ? parseProcStat(stat) : null;
    const rollup = readText(`/proc/${pid}/smaps_rollup`);
    const memory = rollup ? parseSmapsRollup(rollup) : null;
    if (!parsed || memory === null) continue;
    processes.push({ kind: classifyProcess(parsed.comm, processExe(pid), binary), memory });
  }
  return sumMemory(processes);
}

/**
 * Reads what the rest of the machine does beside a run, so a disturbed run can be told from its
 * table. The run's own share is the process trees of the app and its display server.
 * @param {number | undefined} displayServer
 * @param {number} clockTicks
 * @returns {(main: number | null) => number} CPU cores kept busy by everything else since this call, on average.
 */
function watchOtherCpu(displayServer, clockTicks) {
  const startedAt = Date.now();
  const busyAtStart = parseBusyTicks(readText("/proc/stat") ?? "");
  return (main) => {
    const own = [main, displayServer].filter((pid) => typeof pid === "number")
      .flatMap((pid) => [...sampleCpu(pid).ticks.values()])
      .reduce((sum, ticks) => sum + ticks, 0);
    const other = (parseBusyTicks(readText("/proc/stat") ?? "") - busyAtStart - own) / clockTicks;
    return Math.max(0, other) / ((Date.now() - startedAt) / 1000);
  };
}

/**
 * CPU ticks per process start identity and voluntary switches per thread over the app's tree.
 * @param {number} main
 */
export function sampleCpu(main) {
  /** @type {Map<string, number>} */
  const ticks = new Map();
  /** @type {Map<string, number>} */
  const switches = new Map();
  for (const pid of processTree(main)) {
    const stat = readText(`/proc/${pid}/stat`);
    const parsed = stat ? parseProcStat(stat) : null;
    if (!parsed) continue;
    ticks.set(`${pid}:${parsed.startTicks}`, parsed.utimeTicks + parsed.stimeTicks);
    let threads = [];
    try {
      threads = readdirSync(`/proc/${pid}/task`);
    } catch {
      continue;
    }
    for (const tid of threads) {
      const status = readText(`/proc/${pid}/task/${tid}/status`);
      if (status) switches.set(`${pid}:${parsed.startTicks}:${tid}`, parseVoluntarySwitches(status));
    }
  }
  return { ticks, switches };
}

/** Clock ticks per second, the unit of the times in `/proc/<pid>/stat`. */
export function clockTicksPerSecond() {
  return Number(spawnSync("getconf", ["CLK_TCK"], { encoding: "utf8" }).stdout.trim()) || 100;
}

/**
 * Wall clock time at which a process started. The boot time comes from the uptime, because the
 * `btime` of `/proc/stat` has only whole seconds.
 * @param {number} pid
 * @param {number} clockTicks
 * @returns {number} Milliseconds since the epoch.
 * @throws {Error} When the process is gone.
 */
export function processStartEpochMs(pid, clockTicks) {
  const stat = parseProcStat(readText(`/proc/${pid}/stat`) ?? "");
  const uptime = Number.parseFloat(readText("/proc/uptime") ?? "");
  if (stat === null || Number.isNaN(uptime)) throw new Error(`the start time of process ${pid} cannot be read`);
  return Date.now() - uptime * 1000 + (stat.startTicks / clockTicks) * 1000;
}

/**
 * Graphics memory that the process tree of an app holds, from the DRM clients in `/proc`. It is 0
 * when the app draws in software.
 * @param {number} main
 * @returns {number} In kB.
 */
export function sampleGraphicsMemory(main) {
  const clients = [];
  for (const pid of processTree(main)) {
    const folder = `/proc/${pid}/fdinfo`;
    /** @type {string[]} */
    let descriptors = [];
    try {
      descriptors = readdirSync(folder);
    } catch {
      continue;
    }
    for (const descriptor of descriptors) {
      const client = parseDrmClient(readText(join(folder, descriptor)) ?? "");
      if (client !== null) clients.push(client);
    }
  }
  return sumGraphicsMemory(clients);
}

/**
 * Growth of every counter from `before` to `after`; counters that appeared count in full.
 * @param {Map<string, number>} before
 * @param {Map<string, number>} after
 */
export function counterGrowth(before, after) {
  let total = 0;
  for (const [key, value] of after) total += Math.max(0, value - (before.get(key) ?? 0));
  return total;
}

/**
 * Every `-wal` file below `folders`.
 * @param {readonly string[]} folders
 */
function walFiles(folders) {
  /** @type {string[]} */
  const files = [];
  for (const folder of folders) {
    let entries = [];
    try {
      entries = readdirSync(folder, { recursive: true, withFileTypes: true });
    } catch {
      continue;
    }
    for (const entry of entries) {
      if (entry.isFile() && entry.name.endsWith("-wal")) files.push(join(entry.parentPath, entry.name));
    }
  }
  return files;
}

/**
 * The current generation and valid frame count of one WAL file, reading frame headers from where
 * `previous` stopped when it is the same generation.
 * @param {string} path
 * @param {WalObservation | null} previous
 * @returns {WalObservation | null}
 */
function observeWal(path, previous) {
  let fd;
  try {
    fd = openSync(path, "r");
  } catch {
    return null;
  }
  try {
    const head = Buffer.alloc(32);
    if (readSync(fd, head, 0, 32, 0) < 32) return null;
    const header = parseWalHeader(head);
    if (!header) return null;
    const generation = `${header.checkpointSeq}:${header.salt1}:${header.salt2}`;
    const frameBytes = header.pageSize + 24;
    const size = fstatSync(fd).size;
    let frames = previous && previous.generation === generation ? previous.frames : 0;
    const frame = Buffer.alloc(24);
    while (32 + (frames + 1) * frameBytes <= size) {
      if (readSync(fd, frame, 0, 24, 32 + frames * frameBytes) < 24 || !walFrameMatches(frame, header)) break;
      frames++;
    }
    return { generation, frames, frameBytes };
  } finally {
    closeSync(fd);
  }
}

/**
 * Samples every WAL file below `folders` each second until `durationMs` passed, returning the
 * frame bytes appended.
 * @param {readonly string[]} folders
 * @param {number} durationMs
 */
async function measureWalBytes(folders, durationMs) {
  /** @type {Map<string, WalObservation>} */
  const observations = new Map();
  for (const path of walFiles(folders)) {
    const observed = observeWal(path, null);
    if (observed) observations.set(path, observed);
  }
  let written = 0;
  const end = Date.now() + durationMs;
  while (Date.now() < end) {
    await sleep(Math.min(WAL_SAMPLE_MS, Math.max(0, end - Date.now())));
    for (const path of walFiles(folders)) {
      const previous = observations.get(path) ?? null;
      const observed = observeWal(path, previous);
      if (!observed) continue;
      written += previous === null
        ? observed.frames * observed.frameBytes
        : walBytesWritten(previous, observed);
      observations.set(path, observed);
    }
  }
  return written;
}

/**
 * Sends `signal` to a process group.
 * @param {number} group
 * @param {NodeJS.Signals | 0} signal 0 only asks whether the group has a process.
 * @returns {boolean} Whether the group still exists.
 */
function signalGroup(group, signal) {
  try {
    process.kill(-group, signal);
    return true;
  } catch {
    return false;
  }
}

/**
 * Stops a detached process group, politely first, and returns once every process of it is gone,
 * so the keyring and the bus never outlive a run and the vault's files are closed.
 * @param {import("node:child_process").ChildProcess} child
 */
export async function stopGroup(child) {
  if (child.pid === undefined) return;
  for (const signal of /** @type {const} */ (["SIGTERM", "SIGKILL"])) {
    if (!signalGroup(child.pid, signal)) return;
    const deadline = Date.now() + STOP_GRACE_MS;
    while (Date.now() < deadline) {
      await sleep(50);
      if (!signalGroup(child.pid, 0)) return;
    }
  }
  throw new Error(`process group ${child.pid} did not stop`);
}

/** @type {Promise<number> | null} */
let heldCoordinatorPort = null;

/**
 * Takes the LAN sync port once and keeps it until the script exits.
 * @returns {Promise<number>} The port.
 */
export function holdCoordinatorPort() {
  heldCoordinatorPort ??= (async () => {
    const port = coordinatorPort(readFileSync(join(repoRoot, COORDINATOR_PORT_SOURCE), "utf8"));
    await holdPort(port);
    return port;
  })();
  return heldCoordinatorPort;
}

/** @type {Set<import("node:child_process").ChildProcess>} */
const liveGroups = new Set();

/**
 * Starts `command` detached in its own process group with output appended to `log`.
 * @param {string} command
 * @param {readonly string[]} args
 * @param {Record<string, string>} env
 * @param {string} log
 * @param {string} [out] Another file for the standard output.
 */
function startGroup(command, args, env, log, out = log) {
  const errors = openSync(log, "a");
  const output = openSync(out, "a");
  const child = spawn(command, args, { env, detached: true, stdio: ["ignore", output, errors] });
  closeSync(output);
  closeSync(errors);
  liveGroups.add(child);
  child.once("exit", () => liveGroups.delete(child));
  return child;
}

/**
 * Creates the throwaway folders of one run, all private to the user.
 * @param {RunFolders} folders
 */
function createFolders(folders) {
  rmSync(folders.root, { recursive: true, force: true });
  for (const folder of [folders.config, folders.data, folders.cache, folders.state, folders.runtime, folders.documents]) {
    mkdirSync(folder, { recursive: true, mode: 0o700 });
  }
  writeFileSync(
    join(folders.config, "user-dirs.dirs"),
    `XDG_DOCUMENTS_DIR="${folders.documents}"\n`,
  );
  writeFileSync(join(folders.root, "session-bus.conf"), sessionBusConfig(folders.runtime));
}

/**
 * A started app with the display that it draws on.
 * @typedef {{ app: import("node:child_process").ChildProcess, display: import("./app-run-display.mjs").RunDisplay }} StartedApp
 */

/**
 * Starts a display and an app with `folders` as its whole world. The launched process is the
 * session bus runner; {@link findMainProcess} finds the app below it.
 * @param {object} request
 * @param {RunFolders} request.folders Folders that exist already.
 * @param {readonly string[]} request.command The app's binary and its arguments.
 * @param {import("./app-run-display.mjs").DisplayKind} request.display
 * @param {string | null} request.token App run token, or null for a launch without a tour.
 * @param {boolean} [request.trace] Record network syscalls to `strace.log`.
 * @param {boolean} [request.logGc] Log JavaScriptCore collections to `app.log`.
 * @returns {Promise<StartedApp>} Stop it with {@link stopRun}.
 */
export async function launch({ folders, command: appCommand, display: kind, token, trace = false, logGc = false }) {
  await holdCoordinatorPort();
  const display = await openDisplay(kind, folders, (command, args, name, out = name) =>
    startGroup(command, args, isolatedEnv(folders, null, null), join(folders.root, name), join(folders.root, out)));
  const env = isolatedEnv(folders, display, token, logGc);
  const command = [
    "dbus-run-session", "--config-file", join(folders.root, "session-bus.conf"), "--",
    "/bin/sh", "-c", KEYRING_LAUNCHER, "keyring-launcher", join(folders.runtime, "keyring"), ...appCommand,
  ];
  const traced = trace
    // Without the kernel filter strace stops on every syscall, and a launch that reads a large
    // vault then takes many times longer.
    ? ["strace", "-f", "--seccomp-bpf", "-qq", "-ttt", "-e", `trace=${TRACED_NETWORK_CALLS.join(",")}`, "-o", join(folders.root, "strace.log"), ...command]
    : command;
  const app = startGroup(traced[0], traced.slice(1), env, join(folders.root, "app.log"));
  return { app, display };
}

/**
 * Stops an app and then the display that was started for it.
 * @param {StartedApp} started
 */
export async function stopRun({ app, display }) {
  await stopGroup(app);
  if (display.server !== null) await stopGroup(display.server);
}

/**
 * Launches the binary once without a vault so it writes its own app state, and returns it.
 * @param {string} work
 * @param {{ key: string, label: string, binary: string, identifier: string }} build
 * @param {number} timeoutMs Longest wait for the app state.
 * @param {boolean} trace Record and print network syscalls of this launch too.
 * @param {import("./app-run-display.mjs").DisplayKind} display
 */
export async function primeAppState(work, build, timeoutMs, trace, display) {
  const folders = runFolders(primeRoot(work, build.key));
  createFolders(folders);
  const started = await launch({ folders, command: [build.binary], display, token: null, trace });
  const { app } = started;
  const statePath = join(folders.config, build.identifier, APP_STATE_FILE);
  /** @type {Record<string, unknown> | null} */
  let appState = null;
  try {
    const deadline = Date.now() + timeoutMs;
    for (;;) {
      const text = readText(statePath);
      if (text) {
        const parsed = JSON.parse(text);
        if (typeof parsed.deviceId === "string") {
          appState = parsed;
          break;
        }
      }
      const exited = app.exitCode !== null || app.signalCode !== null;
      if (exited || Date.now() > deadline) {
        const reason = exited ? `exited (${app.exitCode ?? app.signalCode})` : `wrote no app state within ${timeoutMs} ms`;
        throw new Error(`${build.label} ${reason}; app log tail:\n${logTail(join(folders.root, "app.log"), FAILURE_LOG_LINES)}`);
      }
      await sleep(POLL_MS);
    }
  } finally {
    await stopRun(started);
  }
  if (trace) await checkTrace(folders, `${build.label} priming launch`, [], false, started.display.sockets);
  rmSync(folders.root, { recursive: true, force: true });
  return /** @type {Record<string, unknown>} */ (/** @type {unknown} */ (appState));
}

/**
 * Proves from the trace of a finished launch that it stayed on loopback and in its run folder.
 * @param {RunFolders} folders
 * @param {string} label
 * @param {readonly TourStepEvidence[]} steps Tour steps of the launch, to place a violation.
 * @param {boolean} wantsListener Whether the vault had a person identity at launch, so the app
 *   must have tried its LAN sync listener.
 * @param {readonly string[]} [displaySockets] Unix sockets the app reaches its display through.
 * @throws {Error} When a socket reached anything else, or when the trace lacks the calls it must have.
 */
export async function checkTrace(folders, label, steps, wantsListener, displaySockets = []) {
  const summary = summarizeNetworkCalls(readText(join(folders.root, "strace.log")) ?? "", folders.root, await holdCoordinatorPort(), displaySockets);
  if (summary.checked === 0) throw new Error(`strace, ${label}: recorded no network call, so it proves nothing`);
  console.error(`strace, ${label}: ${summary.checked} network calls, ${summary.outside.length} outside loopback and ${folders.root}, ${summary.refused} refused LAN sync listeners`);
  if (summary.outside.length === 0) {
    if (wantsListener && summary.refused === 0) {
      throw new Error(`strace, ${label}: the app never tried its LAN sync listener, so the run does not prove that it stays closed`);
    }
    return;
  }
  const groups = groupNetworkCalls(summary.outside)
    .map(({ call, count, firstEpochMs }) => `  ${count} x ${call}, first ${tourStepAt(steps, firstEpochMs)}`);
  throw new Error(`${label} left loopback and its folder, so no number may be recorded; its folder is kept at ${folders.root}:\n${groups.join("\n")}`);
}

/**
 * @param {string} work
 * @param {string} key
 */
export function primeRoot(work, key) {
  return join(work, "prime", key);
}

/**
 * @param {string} work
 * @param {string} profile
 * @param {string} key
 * @param {string} runName
 */
export function runRoot(work, profile, key, runName) {
  return join(work, "runs", profile, `${key}-${runName}`);
}

/**
 * The run name of a launch try, so a retry never deletes the logs of the failed one.
 * @param {string} name
 * @param {number} attempt
 */
function retryRunName(name, attempt) {
  return attempt === 1 ? name : `${name}-${attempt}`;
}

/**
 * Writes the measurement vault of `profile` into `folder` once.
 * @param {string} profile
 * @param {string} folder
 */
export function prepareVault(profile, folder) {
  if (existsSync(join(folder, VAULT_MARKER_FILE))) return;
  rmSync(folder, { recursive: true, force: true });
  if (profile === "empty") {
    mkdirSync(folder, { recursive: true, mode: 0o700 });
    writeFileSync(join(folder, VAULT_MARKER_FILE), `${JSON.stringify(emptyVaultMarker(new Date().toISOString()), null, 2)}\n`);
    return;
  }
  const result = spawnSync("pnpm", ["-w", "run", "seed:vault", "--", profile, folder], { cwd: repoRoot, stdio: ["ignore", 2, 2] });
  if (result.status !== 0) throw new Error(`seed:vault ${profile} failed`);
}

/**
 * Reads the app run report, or null while there is none.
 * @param {string} path
 * @param {string} token
 * @returns {{ phases: { phase: string, atMs: number, detail?: Record<string, unknown> }[], tourSteps: number, steps?: TourStepEvidence[], viewErrors?: ViewError[], exclusions?: Exclusion[] } | null}
 */
export function readReport(path, token) {
  const text = readText(path);
  if (!text) return null;
  const file = JSON.parse(text);
  if (file.token !== token || file.harnessVersion !== APP_RUN_HARNESS_VERSION) {
    throw new Error("the app run report belongs to another run");
  }
  return file.report;
}

/**
 * @typedef {{ key: string, label: string, binary: string, identifier: string, app?: AppName, appState: Record<string, unknown> | null }} PrimedBuild `app` is `tauri` when absent, and `appState` is null for an app that gets its vault by argument.
 */

/**
 * Starts `build` in a fresh run root on a copy of `vault`, with a one-shot request for the tour.
 * @param {AppRunOptions} options
 * @param {PrimedBuild} build
 * @param {string} root
 * @param {string} vault
 * @param {boolean} trace
 */
export async function startAppRun(options, build, root, vault, trace) {
  const folders = runFolders(root);
  createFolders(folders);
  cpSync(vault, folders.vault, { recursive: true });
  const configDir = join(folders.config, build.identifier);
  mkdirSync(configDir, { recursive: true, mode: 0o700 });
  if (build.appState !== null) {
    writeFileSync(join(configDir, APP_STATE_FILE), JSON.stringify(appStateForVault(build.appState, folders.vault)));
  }
  mkdirSync(join(configDir, DEVICE_PREFERENCES_FOLDER), { mode: 0o700 });
  writeFileSync(
    join(configDir, DEVICE_PREFERENCES_FOLDER, `${MEASUREMENT_VAULT_ID}.json`),
    JSON.stringify(RUN_DEVICE_PREFERENCES),
    { mode: 0o600 },
  );
  const token = randomBytes(16).toString("hex");
  writeFileSync(join(configDir, REQUEST_FILE), JSON.stringify(appRunRequest(token, Date.now(), options)));
  const started = await launch({
    folders,
    command: [build.binary, ...APPS[build.app ?? "tauri"].args(folders)],
    display: options.display,
    token,
    trace,
    logGc: options.logGc === true,
  });
  return { folders, configDir, token, started };
}

/**
 * Why the first open of a vault failed, or null while it may still finish.
 * @param {{ phases: readonly { phase: string, detail?: Record<string, unknown> }[], viewErrors?: readonly ViewError[] } | null} report
 * @param {boolean} exited
 * @param {number} elapsedMs
 * @param {{ launchTimeoutSeconds: number, tourTimeoutMinutes: number, allowFailedViews: readonly string[], display: import("./app-run-display.mjs").DisplayKind }} limits
 * @returns {string | null}
 */
export function openingProblem(report, exited, elapsedMs, { launchTimeoutSeconds, tourTimeoutMinutes, allowFailedViews, display }) {
  const phases = report?.phases ?? [];
  const failed = phases.find(({ phase }) => phase === "failed");
  if (failed) return String(failed.detail?.message);
  const launched = phases.find(({ phase }) => phase === "launched");
  const windowProblem = launched ? viewportProblem(launched.detail?.viewport, expectedScreen(display)) : null;
  if (windowProblem !== null) return windowProblem;
  const viewProblem = viewErrorProblem(report?.viewErrors ?? [], allowFailedViews);
  if (viewProblem !== null) return viewProblem;
  if (exited) return "the app exited";
  if (phases.length === 0 && elapsedMs > launchTimeoutSeconds * 1000) return `usable paint was not reached within ${launchTimeoutSeconds} s`;
  if (elapsedMs > tourTimeoutMinutes * 60_000) return `the tour did not finish within ${tourTimeoutMinutes} min`;
  return null;
}

/**
 * Calls `open` until its launch reaches usable paint, at most `LAUNCH_ATTEMPTS` times, and counts
 * every try in `launches`. Any other error passes through at once.
 * @template T
 * @param {LaunchTally} launches
 * @param {string} name Names the open in the list of failed launches.
 * @param {(attempt: number) => Promise<T>} open
 * @returns {Promise<T | null>} Null when every launch failed.
 */
export async function retryLaunch(launches, name, open) {
  for (let attempt = 1; attempt <= LAUNCH_ATTEMPTS; attempt++) {
    launches.started++;
    try {
      return await open(attempt);
    } catch (error) {
      if (!(error instanceof LaunchFailure)) throw error;
      launches.failures.push(`${name}, launch ${attempt}: ${error.message}`);
      console.error(`app run: ${name}, launch ${attempt} of at most ${LAUNCH_ATTEMPTS} failed: ${error.message}`);
    }
  }
  return null;
}

/**
 * Opens a copy of the profile's vault once with `build` and keeps it for the measured repeats.
 * Creating the database, applying migrations the seed does not have, and first-open work would
 * otherwise count in every launch, the empty vault's above all. The app is stopped at a fixed
 * phase, so every build and profile keeps a vault that went through the same steps.
 * @param {AppRunOptions} options
 * @param {PrimedBuild} build
 * @param {string} profile
 * @param {string} lastPhase Phase the driver reports once it opened everything it will.
 * @returns {Promise<string>} The opened vault.
 * @throws {LaunchFailure} When the app never reached usable paint.
 */
export async function openVaultOnce(options, build, profile, lastPhase) {
  const { folders, configDir, token, started } = await startAppRun(
    { ...options, rounds: 1 }, build, primeRoot(options.work, build.key), join(options.work, "vaults", profile), false,
  );
  const { app } = started;
  /** @type {string[]} */
  let excluded = [];
  try {
    const startedAt = Date.now();
    for (;;) {
      const report = readReport(join(configDir, REPORT_FILE), token);
      const reason = openingProblem(report, app.exitCode !== null || app.signalCode !== null, Date.now() - startedAt, options);
      if (reason !== null) {
        const tail = logTail(join(folders.root, "app.log"), FAILURE_LOG_LINES);
        if (!report?.phases.length) {
          console.error(`app log tail:\n${tail}`);
          throw new LaunchFailure(reason);
        }
        throw new Error(`${build.label} did not open the ${profile} vault: ${reason}; app log tail:\n${tail}`);
      }
      if (report?.phases.some(({ phase }) => phase === lastPhase)) {
        excluded = excludedViews(report.exclusions);
        break;
      }
      await sleep(POLL_MS);
    }
    await sleep(OPENED_VAULT_SETTLE_MS);
  } finally {
    await stopRun(started);
  }
  const opensIdentityView = IDENTITY_VIEW_STEPS.some((step) => !excluded.some((view) => step === `view ${view}`));
  if (opensIdentityView && !hasPersonIdentity(join(folders.vault, VAULT_DATABASE))) {
    throw new Error(`${build.label} opened Notes and Chat on the ${profile} vault without creating a person identity; the folder is kept at ${folders.root}`);
  }
  const opened = join(options.work, OPENED_VAULTS, profile, build.key);
  rmSync(opened, { recursive: true, force: true });
  mkdirSync(dirname(opened), { recursive: true });
  renameSync(folders.vault, opened);
  rmSync(folders.root, { recursive: true, force: true });
  return opened;
}

/**
 * One measured repeat of `build`. A traced one runs a single round, because further rounds only
 * repeat the same actions.
 * @param {AppRunOptions} runOptions
 * @param {PrimedBuild} build
 * @param {string} profile
 * @param {string} vault Vault to copy, already opened once by this build.
 * @param {string} runName Names the run's folder, such as `2` or `traced`.
 * @param {boolean} trace Run under strace; such a run only proves isolation, its numbers are skewed.
 * @returns {Promise<RunResult>}
 * @throws {LaunchFailure} When the app never reached usable paint.
 */
async function runOnce(runOptions, build, profile, vault, runName, trace) {
  const options = trace ? { ...runOptions, rounds: 1 } : runOptions;
  /** @type {RunResult} */
  const result = {
    launchMs: null,
    weekDrawnMs: null,
    excludedViews: [],
    memory: {},
    visited: {},
    cpuSeconds: null,
    voluntarySwitches: null,
    walBytes: null,
    tourSteps: null,
    unchangedSteps: [],
    viewErrors: [],
    weekSteps: null,
    loadBefore: loadavg()[0],
    otherCpuLaunch: null,
    otherCpuRun: null,
    failure: null,
  };
  const root = runRoot(options.work, profile, build.key, runName);
  const { folders, configDir, token, started } = await startAppRun(options, build, root, vault, trace);
  const { app, display } = started;
  const clockTicks = clockTicksPerSecond();
  const readOtherCpu = watchOtherCpu(display.server?.pid, clockTicks);
  const reportPath = join(configDir, REPORT_FILE);
  /** @type {TourStepEvidence[]} */
  let steps = [];
  /** @type {LaunchFailure | null} */
  let launchFailure = null;
  try {
    const startedAt = Date.now();
    let main = null;
    /** @type {Set<string>} */
    const seen = new Set();
    for (;;) {
      if (app.exitCode !== null || app.signalCode !== null) {
        throw seen.size === 0 ? new LaunchFailure("the app exited") : new Error("the app exited during the tour");
      }
      main ??= findMainProcess(/** @type {number} */ (app.pid), build.binary);
      const report = readReport(reportPath, token);
      for (const phase of report?.phases ?? []) {
        if (seen.has(phase.phase)) continue;
        seen.add(phase.phase);
        if (options.logGc) appendFileSync(join(folders.root, "app.log"), `app run phase: ${phase.phase}\n`);
        if (phase.phase === "failed") throw new Error(`driver failed: ${String(phase.detail?.message)}`);
        // The driver holds still after every phase but the last, which is sampled after the idle time.
        if (main !== null && phase.phase !== "idle") result.memory[phase.phase] = sampleMemory(main, build.binary);
        if (typeof phase.detail?.visited === "number") result.visited[phase.phase] = phase.detail.visited;
        if (phase.phase === "launched") {
          const problem = viewportProblem(phase.detail?.viewport, expectedScreen(options.display));
          if (problem !== null) throw new Error(problem);
        }
        if (phase.phase === "launched" && typeof phase.detail?.launchTotalMs === "number") {
          result.launchMs = phase.detail.launchTotalMs;
          result.otherCpuLaunch = readOtherCpu(main);
        }
        if (phase.phase === "launched" && main !== null && typeof phase.detail?.weekDrawnAtEpochMs === "number") {
          result.weekDrawnMs = phase.detail.weekDrawnAtEpochMs - processStartEpochMs(main, clockTicks);
        }
        if (phase.phase === "calendar-after" && typeof phase.detail?.moves === "number") result.weekSteps = phase.detail.moves;
      }
      result.tourSteps = report?.tourSteps ?? result.tourSteps;
      result.viewErrors = report?.viewErrors ?? result.viewErrors;
      result.excludedViews = report ? excludedViews(report.exclusions) : result.excludedViews;
      const viewProblem = viewErrorProblem(result.viewErrors, options.allowFailedViews);
      if (viewProblem !== null) throw new Error(viewProblem);
      if (report?.steps) {
        steps = report.steps;
        result.unchangedSteps = unchangedTourSteps(steps);
      }
      if (seen.has("idle")) break;
      const elapsed = Date.now() - startedAt;
      if (seen.size === 0 && elapsed > options.launchTimeoutSeconds * 1000) {
        throw new LaunchFailure(`usable paint was not reached within ${options.launchTimeoutSeconds} s`);
      }
      if (elapsed > options.tourTimeoutMinutes * options.rounds * 60_000) throw new Error("the tour did not finish");
      await sleep(POLL_MS);
    }
    if (main === null) throw new Error("the app's main process was not found");
    const identityProblem = identityViewProblem(steps, profile, [...options.allowFailedViews, ...result.excludedViews]);
    if (identityProblem !== null) throw new Error(identityProblem);
    await sleep((options.idleMinutes - options.cpuMinutes) * 60_000);
    const before = sampleCpu(main);
    result.walBytes = await measureWalBytes([folders.vault, configDir], options.cpuMinutes * 60_000);
    const after = sampleCpu(main);
    result.cpuSeconds = counterGrowth(before.ticks, after.ticks) / clockTicks;
    result.voluntarySwitches = counterGrowth(before.switches, after.switches);
    result.memory.idle = sampleMemory(main, build.binary);
    if (options.logGc) appendFileSync(join(folders.root, "app.log"), "app run phase: idle sampled\n");
    result.otherCpuRun = readOtherCpu(main);
  } catch (error) {
    if (error instanceof LaunchFailure) launchFailure = error;
    result.failure = error instanceof Error ? error.message : String(error);
  } finally {
    await stopRun(started);
  }
  if (trace) {
    const wantsListener = hasPersonIdentity(join(folders.vault, VAULT_DATABASE));
    await checkTrace(folders, `${build.label} run ${runName}`, steps, wantsListener, display.sockets);
  }
  // A failed run keeps its folder, because its logs are the only evidence of the cause.
  if (!options.keep && result.failure === null) rmSync(folders.root, { recursive: true, force: true });
  if (launchFailure !== null) throw launchFailure;
  return result;
}

/**
 * The full hash of `commit`, refused when its build could not run the measured tour.
 * @param {string} commit
 */
function resolveMeasurableCommit(commit) {
  const result = spawnSync("git", ["rev-parse", "--verify", `${commit}^{commit}`], { cwd: repoRoot, encoding: "utf8" });
  if (result.status !== 0) throw new Error(`${commit} is not a commit of this repository`);
  const hash = result.stdout.trim();
  for (const source of APP_RUN_SOURCES) {
    if (spawnSync("git", ["cat-file", "-e", `${hash}:${source}`], { cwd: repoRoot }).status !== 0) {
      throw new Error(`${commit} has no ${source}, so its build cannot run the measured tour`);
    }
  }
  return hash;
}

/**
 * The kept build of `commit`, or null when there is none.
 * @param {string} commit Full hash.
 * @param {string} folder Where a build of this commit is kept.
 * @returns {{ binary: string, identifier: string } | null}
 * @throws {Error} When a build is there but does not prove it is this commit's.
 */
function storedBuild(commit, folder) {
  const text = readText(join(folder, BUILD_MANIFEST));
  if (text === null) return null;
  const manifest = /** @type {BuildManifest} */ (JSON.parse(text));
  const binary = join(folder, basename(String(manifest?.binary)));
  const problem = storedBuildProblem(manifest, commit, existsSync(binary) ? fileSha256(binary) : "");
  if (problem !== null) throw new Error(`the build kept in ${folder} cannot be used: ${problem}; delete the folder to build again`);
  console.error(`app run: reusing the binary of ${commit} built ${manifest.builtAt}, SHA-256 ${manifest.sha256}`);
  return { binary, identifier: manifest.identifier };
}

/**
 * Builds `commit` from a clean checkout in `worktree` and keeps the binary with its manifest in
 * `destination`, so the next commit can reuse the worktree and the compiled dependencies in the
 * target folder, and a later run can reuse the binary.
 * @param {string} commit Full hash.
 * @param {string} worktree
 * @param {string} target Cargo target folder.
 * @param {string} destination
 * @returns {{ binary: string, identifier: string }}
 */
function buildCommit(commit, worktree, target, destination) {
  const run = (/** @type {string} */ command, /** @type {string[]} */ args, /** @type {string} */ cwd, /** @type {NodeJS.ProcessEnv} */ env = process.env) => {
    // Build output goes to stderr, so stdout holds nothing but the tables.
    const result = spawnSync(command, args, { cwd, env, stdio: ["ignore", 2, 2] });
    if (result.status !== 0) throw new Error(`${command} ${args.join(" ")} failed in ${cwd}`);
  };
  // Forced, because a build may rewrite tracked generated files in this throwaway worktree.
  if (existsSync(worktree)) run("git", ["checkout", "--force", "--detach", commit], worktree);
  else run("git", ["worktree", "add", "--detach", worktree, commit], repoRoot);
  run("pnpm", ["install", "--frozen-lockfile", "--offline"], worktree);
  const state = spawnSync("git", ["status", "--porcelain"], { cwd: worktree, encoding: "utf8" });
  const head = spawnSync("git", ["rev-parse", "HEAD"], { cwd: worktree, encoding: "utf8" }).stdout.trim();
  if (state.status !== 0 || state.stdout !== "" || head !== commit) {
    throw new Error(`${worktree} is not a clean checkout of ${commit}`);
  }
  run(
    "pnpm",
    ["--dir", "apps/client", "tauri", "build", "--no-bundle", "--", "--locked"],
    worktree,
    { ...process.env, CARGO_TARGET_DIR: target },
  );
  const { binaryName, identifier } = tauriIdentity(worktree);
  // The manifest goes last, so an interrupted copy is never taken for a finished build.
  rmSync(destination, { recursive: true, force: true });
  mkdirSync(destination, { recursive: true });
  const binary = join(destination, binaryName);
  cpSync(join(target, "release", binaryName), binary);
  /** @type {BuildManifest} */
  const manifest = { commit, identifier, binary: binaryName, sha256: fileSha256(binary), builtAt: new Date().toISOString() };
  writeFileSync(join(destination, BUILD_MANIFEST), `${JSON.stringify(manifest, null, 2)}\n`);
  return { binary, identifier };
}

/**
 * Removes the build worktree and its target folder.
 * @param {string} worktree
 * @param {string} target
 */
function removeBuilds(worktree, target) {
  if (existsSync(worktree)) {
    spawnSync("git", ["worktree", "remove", "--force", worktree], { cwd: repoRoot, stdio: ["ignore", 2, 2] });
    rmSync(worktree, { recursive: true, force: true });
    spawnSync("git", ["worktree", "prune"], { cwd: repoRoot, stdio: ["ignore", 2, 2] });
  }
  rmSync(target, { recursive: true, force: true });
}

/** Kills every process group still running, for an interrupted or failed run. */
export function killLiveGroups() {
  for (const child of liveGroups) {
    if (child.pid !== undefined) signalGroup(child.pid, "SIGKILL");
  }
}

/**
 * Runs every build on every profile and prints one table per profile.
 * @param {AppRunOptions} options
 * @returns {Promise<boolean>} Whether every launch and every repeat completed.
 */
async function main(options) {
  for (const tool of [...displayTools(options.display), "dbus-run-session", "gnome-keyring-daemon", "gdbus", ...(options.strace ? ["strace"] : [])]) {
    if (spawnSync("which", [tool]).status !== 0) throw new Error(`${tool} is not installed`);
  }
  if (options.binary !== null && !existsSync(options.binary)) throw new Error(`${options.binary} does not exist`);
  await holdCoordinatorPort();
  /** @type {{ key: string, commit: string | null }[]} */
  const columns = [];
  if (options.baseline) columns.push({ key: "baseline", commit: resolveMeasurableCommit(options.baseline) });
  columns.push({ key: "current", commit: options.commit ? resolveMeasurableCommit(options.commit) : null });
  checkSocketPaths(columns.flatMap(({ key }) => [
    primeRoot(options.work, key),
    ...options.profiles.flatMap((profile) => [retryRunName(String(options.repeats), LAUNCH_ATTEMPTS), retryRunName("traced", LAUNCH_ATTEMPTS)].map((name) => runRoot(options.work, profile, key, name))),
  ]));
  const worktree = join(options.work, BUILD_WORKTREE);
  const kept = new Map(columns.flatMap(({ commit }) => {
    const build = commit === null ? null : storedBuild(commit, join(options.binaries, commit));
    return build === null ? [] : [[commit, build]];
  }));
  const builtHere = columns.some(({ commit }) => commit !== null && !kept.has(commit));
  // Checked before the cleanup below is armed, so a folder this run did not create is never deleted.
  const leftover = builtHere ? [worktree, options.buildTarget].find((folder) => existsSync(folder)) : undefined;
  if (leftover !== undefined) throw new Error(`${leftover} already exists; remove it or name another folder`);
  mkdirSync(options.work, { recursive: true, mode: 0o700 });

  const cleanup = () => {
    killLiveGroups();
    if (builtHere) removeBuilds(worktree, options.buildTarget);
    rmSync(join(options.work, OPENED_VAULTS), { recursive: true, force: true });
  };
  const onSignal = () => {
    cleanup();
    process.exit(130);
  };
  process.once("SIGINT", onSignal);
  process.once("SIGTERM", onSignal);
  try {
    /** @type {{ key: string, label: string, binary: string, identifier: string, app: AppName }[]} */
    const built = columns.map(({ key, commit }) => {
      if (commit === null) {
        const binary = realpathSync(/** @type {string} */ (options.binary));
        return { key, label: key, binary, identifier: APPS[options.app].identifier(), app: options.app };
      }
      const { binary, identifier } = kept.get(commit) ?? buildCommit(commit, worktree, options.buildTarget, join(options.binaries, commit));
      return { key, label: `${key} ${commit.slice(0, 9)}`, binary: realpathSync(binary), identifier, app: options.app };
    });
    for (const profile of options.profiles) prepareVault(profile, join(options.work, "vaults", profile));
    const builds = [];
    for (const build of built) {
      const appState = APPS[build.app].remembersVault
        ? await primeAppState(options.work, build, options.launchTimeoutSeconds * 1000, options.strace, options.display)
        : null;
      const runs = /** @type {Record<string, RunResult[]>} */ (Object.fromEntries(options.profiles.map((profile) => [profile, []])));
      const launches = /** @type {Record<string, LaunchTally>} */ (Object.fromEntries(options.profiles.map((profile) => [profile, { started: 0, failures: [] }])));
      const primed = { ...build, appState };
      /** @type {Record<string, string | null>} Null when no launch on that vault succeeded. */
      const vaults = {};
      for (const profile of options.profiles) {
        console.error(`app run: ${profile}, ${build.label}, first open outside the table`);
        vaults[profile] = await retryLaunch(launches[profile], "first open", () => openVaultOnce(options, primed, profile, "idle"));
      }
      builds.push({ ...primed, vaults, runs, launches });
    }
    if (options.strace) {
      for (const profile of options.profiles) {
        for (const build of builds) {
          console.error(`app run: ${profile}, ${build.label}, traced run outside the table`);
          const vault = build.vaults[profile];
          const traced = vault === null ? null : await retryLaunch(build.launches[profile], "traced run", (attempt) =>
            runOnce(options, build, profile, vault, retryRunName("traced", attempt), true));
          if (traced === null || traced.failure) {
            throw new Error(`traced run on ${profile} failed, so isolation is not proven: ${traced?.failure ?? "no launch reached usable paint"}`);
          }
        }
      }
      if (options.repeats === 0) return true;
    }
    for (let repeat = 1; repeat <= options.repeats; repeat++) {
      for (const profile of options.profiles) {
        for (const build of builds) {
          const vault = build.vaults[profile];
          if (vault === null) continue;
          console.error(`app run: ${profile}, ${build.label}, repeat ${repeat} of ${options.repeats}`);
          const result = await retryLaunch(build.launches[profile], `repeat ${repeat}`, (attempt) =>
            runOnce(options, build, profile, vault, retryRunName(String(repeat), attempt), false));
          if (result !== null) build.runs[profile].push(result);
        }
      }
    }
    const tables = options.profiles.flatMap((profile) => {
      const columns = builds.map((build) => ({ label: build.label, runs: build.runs[profile], launches: build.launches[profile] }));
      return [renderTable(options, profile, columns), ...columns.map((column) => renderMemory(profile, column))];
    });
    const ratios = renderLaunchRatios(builds, options.profiles);
    console.log([...tables, ...(ratios === null ? [] : [ratios])].join("\n\n"));
    return builds.every((build) => Object.values(build.runs).flat().every((run) => !run.failure)
      && Object.values(build.launches).every(({ failures }) => failures.length === 0));
  } finally {
    cleanup();
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  const argv = process.argv.slice(2);
  if (argv.includes("--help")) {
    console.log(USAGE);
    process.exit(0);
  }
  let options;
  try {
    options = parseArgs(argv, process.env.INIT_CWD ?? process.cwd(), homedir());
  } catch (error) {
    if (!(error instanceof UsageError)) throw error;
    console.error(`app-run: ${error.message}`);
    console.error(USAGE);
    process.exit(1);
  }
  main(options).then((complete) => {
    // The table still prints, so a failed repeat keeps the numbers of the others.
    if (!complete) process.exitCode = 2;
  }, (error) => {
    console.error(`app-run: ${error instanceof Error ? error.message : String(error)}`);
    process.exit(1);
  });
}
