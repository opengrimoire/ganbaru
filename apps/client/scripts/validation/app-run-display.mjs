import { spawnSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import { existsSync, readFileSync } from "node:fs";
import { connect, createServer } from "node:net";
import { join } from "node:path";

/**
 * The displays a measured app run draws on.
 *
 * - `broadway`: GTK's own headless display, which needs no package beyond GTK. Only the Tauri app
 *   can draw on it.
 * - `xvfb`: a headless X11 display, which every app can draw on.
 * - `session`: the Wayland session of the person who runs the script, for numbers with a real
 *   graphics card. The window is visible and has the size that the session gives it.
 */
export const DISPLAYS = /** @type {const} */ (["broadway", "xvfb", "session"]);

/** @typedef {(typeof DISPLAYS)[number]} DisplayKind */

/**
 * A display that an app can draw on.
 * @typedef {object} RunDisplay
 * @property {DisplayKind} kind
 * @property {Readonly<Record<string, string>>} env Variables that lead the app to the display.
 * @property {import("node:child_process").ChildProcess | null} server Null for a display that the run did not start.
 * @property {readonly string[]} sockets Unix sockets outside the run folder that the app reaches the display through.
 */

/**
 * Starts a display server in the isolated environment of the run. `name` names its log file, and
 * `out` a separate file for its standard output.
 * @typedef {(command: string, args: readonly string[], name: string, out?: string) => import("node:child_process").ChildProcess} StartServer
 */

/** Programs each display needs. */
const DISPLAY_TOOLS = /** @type {const} */ ({ broadway: ["broadwayd", "cc"], xvfb: ["Xvfb", "cc"], session: [] });

const FIRST_BROADWAY_DISPLAY = 40;
const LAST_BROADWAY_DISPLAY = 99;
const BROADWAY_BASE_PORT = 8080;
const SCREEN_SIZE_SETTLE_MS = 250;
const SERVER_START_MS = 10_000;
const POLL_MS = 50;

/** The screen of a headless display, a common desktop, which the main window fills. */
export const SCREEN = Object.freeze({ width: 1920, height: 1080, scale: 1 });

/**
 * Programs that must be installed to draw on `kind`.
 * @param {DisplayKind} kind
 * @returns {readonly string[]}
 */
export function displayTools(kind) {
  return DISPLAY_TOOLS[kind];
}

/**
 * The window size that a display gives the app, or null when only the session decides it.
 * @param {DisplayKind} kind
 * @returns {{ width: number, height: number } | null}
 */
export function expectedScreen(kind) {
  return kind === "session" ? null : SCREEN;
}

/**
 * Why the window an app reports is not the one an app run draws, so a run in a broken window is
 * never reported.
 * @param {unknown} viewport `width`, `height`, and `devicePixelRatio` as the app reads them.
 * @param {{ width: number, height: number } | null} [expected] Null accepts any real window.
 * @returns {string | null}
 */
export function viewportProblem(viewport, expected = SCREEN) {
  const { width, height, devicePixelRatio } = /** @type {Record<string, unknown>} */ (viewport ?? {});
  const drew = `the page drew in ${width} by ${height} at scale ${devicePixelRatio}`;
  if (expected === null) {
    const real = [width, height, devicePixelRatio].every((value) => typeof value === "number" && Number.isFinite(value) && value > 0);
    return real ? null : `${drew}, which is no window`;
  }
  if (width === expected.width && height === expected.height && devicePixelRatio === SCREEN.scale) return null;
  return `${drew}, not ${expected.width} by ${expected.height} at scale ${SCREEN.scale}`;
}

/**
 * The masked WebSocket frame with which a Broadway client reports its screen size.
 * @param {{ width: number, height: number }} screen
 */
export function screenSizeFrame({ width, height }) {
  // Event code, serial, timestamp, width, and height, as Broadway's own page sends them.
  const fields = ["d".charCodeAt(0), 0, 0, width, height];
  const header = 6;
  const frame = Buffer.alloc(header + fields.length * 4);
  frame[0] = 0x82;
  frame[1] = 0x80 | (fields.length * 4);
  fields.forEach((field, index) => frame.writeInt32BE(field, header + index * 4));
  return frame;
}

/**
 * Gives a Broadway display the size of `SCREEN`; without a client it stays at 1024 by 768. The
 * client leaves again, so no frame is sent anywhere during a run.
 * @param {number} port
 * @returns {Promise<void>}
 */
function sizeScreen(port) {
  return new Promise((resolveSized, reject) => {
    const socket = connect(port, "127.0.0.1");
    socket.once("error", reject);
    socket.once("connect", () => {
      socket.write([
        "GET /socket HTTP/1.1", `Host: 127.0.0.1:${port}`, "Upgrade: websocket", "Connection: Upgrade",
        `Sec-WebSocket-Key: ${randomBytes(16).toString("base64")}`, "Sec-WebSocket-Version: 13",
        "Sec-WebSocket-Protocol: broadway", "", "",
      ].join("\r\n"));
    });
    socket.once("data", () => {
      socket.write(screenSizeFrame(SCREEN));
      // Broadway answers nothing, and reads the event on its next main loop turn.
      setTimeout(() => {
        socket.off("error", reject);
        socket.on("error", () => undefined);
        socket.destroy();
        resolveSized();
      }, SCREEN_SIZE_SETTLE_MS);
    });
  });
}

/**
 * A GTK module that stands in for what a desktop does for the app. It makes the main window fill
 * the screen when it appears, as a window manager does. Broadway maximizes on request, but never
 * sends the configure event from which Tauri asks for that. An X11 screen without a window manager
 * ignores the request, so the module moves and resizes the window there. It also gives the display
 * the resolution of `SCREEN`: Broadway reports none, and WebKit then scales the page by -1/96,
 * which lays the app out in a negative viewport. A settings file does not help, because GTK 3
 * passes `gtk-xft-dpi` on to the screen only when the process itself sets it. The property takes
 * dots per inch in 1,024ths.
 * @param {"broadway" | "xvfb"} kind
 */
function desktopModule(kind) {
  const fill = kind === "xvfb"
    ? `gtk_window_move(widget, 0, 0);\n  gtk_window_resize(widget, ${SCREEN.width}, ${SCREEN.height});`
    : "gtk_window_maximize(widget);";
  return `
typedef struct GdkDisplay GdkDisplay;
typedef struct GdkScreen GdkScreen;
typedef struct GtkSettings GtkSettings;
extern GdkScreen *gdk_display_get_default_screen(GdkDisplay *);
extern GtkSettings *gtk_settings_get_for_screen(GdkScreen *);
extern void g_object_set(void *, const char *, ...);
extern unsigned long gtk_application_window_get_type(void);
extern int g_type_check_instance_is_a(void *, unsigned long);
extern void *g_value_get_object(const void *);
extern unsigned int g_signal_lookup(const char *, unsigned long);
extern unsigned long g_signal_add_emission_hook(unsigned int, unsigned int, int (*)(void *, unsigned int, const void *, void *), void *, void (*)(void *));
extern void gtk_window_maximize(void *);
extern void gtk_window_move(void *, int, int);
extern void gtk_window_resize(void *, int, int);

static int fill_screen(void *hint, unsigned int count, const void *values, void *data) {
  void *widget = g_value_get_object(values);
  if (!g_type_check_instance_is_a(widget, gtk_application_window_get_type())) return 1;
  ${fill}
  return 0;
}

void gtk_module_init(int *argc, char ***argv) {}

void gtk_module_display_init(GdkDisplay *display) {
  GtkSettings *settings = gtk_settings_get_for_screen(gdk_display_get_default_screen(display));
  g_object_set(settings, "gtk-xft-dpi", ${96 * SCREEN.scale} * 1024, (char *)0);
  g_signal_add_emission_hook(g_signal_lookup("map", gtk_application_window_get_type()), 0, fill_screen, 0, 0);
}
`;
}

/**
 * Compiles the desktop module into the run folder with the C compiler that building the app needs too.
 * @param {"broadway" | "xvfb"} kind
 * @param {string} root
 * @returns {string} Path of the module.
 */
function buildDesktopModule(kind, root) {
  const path = join(root, "desktop-module.so");
  const built = spawnSync("cc", ["-shared", "-fPIC", "-x", "c", "-o", path, "-"], { input: desktopModule(kind), encoding: "utf8" });
  if (built.error) throw new Error("the desktop module needs a C compiler", { cause: built.error });
  if (built.status !== 0) throw new Error(`the desktop module did not compile: ${built.stderr}`);
  return path;
}

/** A free Broadway display number whose HTTP port is free on 127.0.0.1. */
async function freeBroadwayDisplay() {
  for (let display = FIRST_BROADWAY_DISPLAY; display <= LAST_BROADWAY_DISPLAY; display++) {
    const free = await new Promise((resolveFree) => {
      const server = createServer();
      server.once("error", () => resolveFree(false));
      server.listen(BROADWAY_BASE_PORT + display, "127.0.0.1", () => server.close(() => resolveFree(true)));
    });
    if (free) return display;
  }
  throw new Error("no free Broadway display");
}

/**
 * Waits until `ready` returns a value.
 * @template T
 * @param {string} name
 * @param {import("node:child_process").ChildProcess} server
 * @param {() => T | null} ready
 * @returns {Promise<T>}
 * @throws {Error} When the server ends or is not ready in time.
 */
async function waitForServer(name, server, ready) {
  const deadline = Date.now() + SERVER_START_MS;
  for (;;) {
    const value = ready();
    if (value !== null) return value;
    if (server.exitCode !== null || server.signalCode !== null) throw new Error(`${name} exited before it served a display`);
    if (Date.now() > deadline) throw new Error(`${name} served no display within ${SERVER_START_MS} ms`);
    await new Promise((resolveWait) => setTimeout(resolveWait, POLL_MS));
  }
}

/**
 * Environment of a Broadway display.
 * @param {number} display Display number.
 * @param {string} module Path of the desktop module.
 * @returns {Record<string, string>}
 */
export function broadwayEnv(display, module) {
  return { GDK_BACKEND: "broadway", BROADWAY_DISPLAY: `:${display}`, GTK_MODULES: module };
}

/**
 * Environment of an X11 display.
 * @param {number} display Display number.
 * @param {string} module Path of the desktop module.
 * @returns {Record<string, string>}
 */
export function xvfbEnv(display, module) {
  return { GDK_BACKEND: "x11", DISPLAY: `:${display}`, GTK_MODULES: module };
}

/**
 * The display number that Xvfb wrote, or null while the line is incomplete.
 * @param {string} text
 * @returns {number | null}
 */
export function parseDisplayNumber(text) {
  const number = /^(\d+)\n/.exec(text)?.[1];
  return number === undefined ? null : Number(number);
}

/**
 * The Wayland display of the session that `environment` belongs to. Its path is absolute, because
 * the app gets a runtime folder of its own.
 * @param {Readonly<Record<string, string | undefined>>} environment
 * @returns {RunDisplay}
 * @throws {Error} When the environment names no Wayland display.
 */
export function sessionDisplay(environment) {
  const name = environment.WAYLAND_DISPLAY;
  if (!name) throw new Error("--display session needs a Wayland session, and WAYLAND_DISPLAY is not set");
  const runtime = environment.XDG_RUNTIME_DIR;
  if (!name.startsWith("/") && !runtime) throw new Error("--display session needs XDG_RUNTIME_DIR to find the Wayland display");
  const socket = name.startsWith("/") ? name : join(String(runtime), name);
  return { kind: "session", env: { GDK_BACKEND: "wayland", WAYLAND_DISPLAY: socket }, server: null, sockets: [socket] };
}

/**
 * @param {{ root: string, runtime: string }} folders
 * @param {StartServer} start
 * @returns {Promise<RunDisplay>}
 */
async function openBroadway({ root, runtime }, start) {
  const module = buildDesktopModule("broadway", root);
  const display = await freeBroadwayDisplay();
  const port = BROADWAY_BASE_PORT + display;
  const server = start("broadwayd", ["--address", "127.0.0.1", "--port", String(port), `:${display}`], "broadwayd.log");
  // Broadway names its socket after the display number plus one.
  const socket = join(runtime, `broadway${display + 1}.socket`);
  await waitForServer("broadwayd", server, () => (existsSync(socket) ? true : null));
  await sizeScreen(port);
  return { kind: "broadway", env: broadwayEnv(display, module), server, sockets: [] };
}

/**
 * @param {{ root: string }} folders
 * @param {StartServer} start
 * @returns {Promise<RunDisplay>}
 */
async function openXvfb({ root }, start) {
  const module = buildDesktopModule("xvfb", root);
  const numberFile = "xvfb-display";
  const server = start(
    "Xvfb",
    ["-displayfd", "1", "-screen", "0", `${SCREEN.width}x${SCREEN.height}x24`, "-nolisten", "tcp"],
    "xvfb.log",
    numberFile,
  );
  const display = await waitForServer("Xvfb", server, () => parseDisplayNumber(readFileSync(join(root, numberFile), "utf8")));
  return { kind: "xvfb", env: xvfbEnv(display, module), server, sockets: [`/tmp/.X11-unix/X${display}`] };
}

/**
 * Opens the display of one launch.
 * @param {DisplayKind} kind
 * @param {{ root: string, runtime: string }} folders Folders of the run.
 * @param {StartServer} start
 * @returns {Promise<RunDisplay>}
 * @throws {Error} When the display does not start.
 */
export async function openDisplay(kind, folders, start) {
  switch (kind) {
    case "broadway":
      return openBroadway(folders, start);
    case "xvfb":
      return openXvfb(folders, start);
    case "session":
      return sessionDisplay(process.env);
  }
}
