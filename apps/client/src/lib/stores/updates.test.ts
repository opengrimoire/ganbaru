import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const tauri = vi.hoisted(() => ({
  invoke: vi.fn<(command: string, args?: unknown) => Promise<unknown>>(),
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: tauri.invoke,
  Channel: class {
    constructor(public onmessage: (message: unknown) => void) {}
  },
}));
vi.mock("$lib/vault/config", () => ({ getConfigKey: (_key: string, fallback: unknown) => fallback, setConfigKey: vi.fn() }));

/** Creates a native request the test settles by hand. */
function deferred<T>() {
  let resolve: (value: T) => void = () => undefined;
  const promise = new Promise<T>((res) => { resolve = res; });
  return { promise, resolve };
}

/** Loads a fresh update manager whose native commands answer through `handlers`. */
async function updateManager(handlers: Record<string, () => Promise<unknown>>) {
  tauri.invoke.mockImplementation(async (command) => {
    const handler = handlers[command];
    if (!handler) throw new Error(`Unexpected command ${command}`);
    return handler();
  });
  const { getUpdateManager } = await import("./updates.svelte");
  return getUpdateManager();
}

const selfUpdater = async () => ({ selfUpdater: true, packageManager: null, copyCommand: null, releasePageUrl: null });
const offered = async () => ({ version: "0.3.0", currentVersion: "0.2.0", body: null });

describe("update manager install", () => {
  beforeEach(() => {
    vi.resetModules();
    vi.clearAllMocks();
    vi.stubGlobal("__GANBARU_BUILD_REF__", "0.2.0+abc123");
    vi.stubGlobal("__GANBARU_GITHUB_REPOSITORY__", "opengrimoire/ganbaru");
  });

  it("starts one install when Install is pressed twice", async () => {
    const install = deferred<undefined>();
    const updates = await updateManager({
      updater_install_context: selfUpdater,
      updates_check: offered,
      updates_install: () => install.promise,
      restart_app: async () => undefined,
    });
    await updates.checkForUpdates();
    expect(updates.status).toBe("available");

    const first = updates.installUpdate();
    const second = updates.installUpdate();
    expect(updates.status).toBe("downloading");
    install.resolve(undefined);
    await Promise.all([first, second]);

    expect(tauri.invoke.mock.calls.filter(([command]) => command === "updates_install")).toHaveLength(1);
    expect(updates.status).toBe("installed");
  });

  it("keeps the update offered when this install cannot update itself", async () => {
    const updates = await updateManager({
      updater_install_context: async () => ({ selfUpdater: false, packageManager: null, copyCommand: null, releasePageUrl: null }),
      updates_check: offered,
    });
    await updates.checkForUpdates();

    await updates.installUpdate();

    expect(updates.status).toBe("available");
    expect(tauri.invoke.mock.calls.some(([command]) => command === "updates_install")).toBe(false);
  });

  it("keeps the offer when an install fails, so it can be retried", async () => {
    const updates = await updateManager({
      updater_install_context: selfUpdater,
      updates_check: offered,
      updates_install: async () => { throw new Error("disk full"); },
    });
    await updates.checkForUpdates();

    await updates.installUpdate();

    expect(updates.status).toBe("available");
    expect(updates.latestVersion).toBe("0.3.0");
    expect(updates.errorMessage).not.toBeNull();
    expect(updates.showPrompt).toBe(true);
  });
});

describe("offered update", () => {
  const DAY_MS = 24 * 60 * 60 * 1_000;

  beforeEach(() => {
    vi.resetModules();
    vi.clearAllMocks();
    vi.stubEnv("DEV", false);
    vi.stubGlobal("__GANBARU_BUILD_REF__", "0.2.0+abc123");
    vi.stubGlobal("__GANBARU_GITHUB_REPOSITORY__", "opengrimoire/ganbaru");
    vi.useFakeTimers({ toFake: ["Date"], now: Date.UTC(2026, 11, 1) });
  });

  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllEnvs();
  });

  /** A manager that offers 0.3.0 and whose next daily check answers through `recheck`. */
  async function offeringManager(recheck: () => Promise<unknown>, install: () => Promise<unknown> = async () => undefined) {
    let check: () => Promise<unknown> = offered;
    const updates = await updateManager({
      updater_install_context: selfUpdater,
      updates_check: () => check(),
      updates_install: install,
      restart_app: async () => undefined,
    });
    await updates.checkForUpdates();
    check = recheck;
    vi.setSystemTime(Date.now() + 2 * DAY_MS);
    return updates;
  }

  it("stays while a daily check runs and when it fails", async () => {
    const answer = deferred<unknown>();
    const updates = await offeringManager(async () => {
      await answer.promise;
      throw new Error("offline");
    });

    const check = updates.checkAutomatically();
    expect(updates.status).toBe("available");
    answer.resolve(undefined);
    await check;

    expect(updates.status).toBe("available");
    expect(updates.latestVersion).toBe("0.3.0");
    expect(updates.errorMessage).toBeNull();
  });

  it("is replaced by a newer release", async () => {
    const updates = await offeringManager(async () => ({ version: "0.4.0", currentVersion: "0.2.0", body: null }));
    await updates.checkAutomatically();
    expect(updates.status).toBe("available");
    expect(updates.latestVersion).toBe("0.4.0");
  });

  it("stays closed for the same release and shows again for a newer one", async () => {
    let version = "0.3.0";
    const updates = await offeringManager(async () => ({ version, currentVersion: "0.2.0", body: null }));
    updates.dismissPrompt();
    await updates.checkAutomatically();
    expect(updates.showPrompt).toBe(false);

    version = "0.4.0";
    vi.setSystemTime(Date.now() + 2 * DAY_MS);
    await updates.checkAutomatically();
    expect(updates.showPrompt).toBe(true);
  });

  it("ignores a daily check that lands after an install started", async () => {
    const answer = deferred<unknown>();
    const install = deferred<undefined>();
    const updates = await offeringManager(() => answer.promise, () => install.promise);

    const check = updates.checkAutomatically();
    const installing = updates.installUpdate();
    answer.resolve({ version: "0.4.0", currentVersion: "0.2.0", body: null });
    await check;

    expect(updates.latestVersion).toBe("0.3.0");
    expect(updates.status).toBe("downloading");
    install.resolve(undefined);
    await installing;
  });
});
