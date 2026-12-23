// @vitest-environment jsdom

import { createRawSnippet, flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ScopeRelay } from "$lib/api/collaboration";
import { OFF_SYNC_STATUS } from "$lib/api/sync";
import ConnectivityLine from "./ConnectivityLine.svelte";
import { DELIVERY_REFRESH_MS, RETRY_READ_MS, RETRY_WAIT_MS } from "./connectivity";

const sync = vi.hoisted(() => ({
  paused: false,
  requestSync: vi.fn<() => Promise<void>>(),
  setPaused: vi.fn<(paused: boolean) => Promise<void>>(),
}));

vi.mock("$lib/stores/sync.svelte", () => ({
  getSync: () => ({
    get status() {
      return { ...OFF_SYNC_STATUS, paused: sync.paused };
    },
    loaded: true,
    subscribe: () => () => undefined,
    requestSync: sync.requestSync,
    setPaused: sync.setPaused,
  }),
}));
const launcher = vi.hoisted(() => ({ open: vi.fn<(section: string) => void>() }));
vi.mock("$lib/stores/settings-launcher.svelte", () => ({ getSettingsLauncher: () => launcher }));
const server = vi.hoisted(() => ({ setup: {} as object, refresh: () => Promise.resolve(), openDialog: vi.fn<() => void>() }));
vi.mock("$lib/stores/invitation-server.svelte", () => ({ getInvitationServer: () => server }));

const FAILING: ScopeRelay = { kind: "failing", problem: "unreachable", passAtMs: 1 };

describe("ConnectivityLine", () => {
  let component: ReturnType<typeof mount> | undefined;
  /** What the next read of the delivery finds. */
  let found: ScopeRelay;
  const refresh = vi.fn<() => Promise<void>>();

  const fallback = createRawSnippet(() => ({ render: () => "<p>Member changes wait</p>" }));

  function show(relay: ScopeRelay): void {
    found = relay;
    const props = $state({
      delivery: { relay, lapsed: [] },
      isOwner: true,
      onRefresh: refresh,
      fallback,
    });
    refresh.mockImplementation(() => {
      props.delivery = { relay: found, lapsed: [] };
      return Promise.resolve();
    });
    component = mount(ConnectivityLine, { target: document.body, props });
    flushSync();
  }

  const retryState = (): string | undefined => document.querySelector<HTMLElement>("[data-notice-retry]")?.dataset.noticeRetry;

  async function pressRetry(): Promise<void> {
    document.querySelector<HTMLButtonElement>("[data-notice-retry]")?.click();
    await vi.advanceTimersByTimeAsync(0);
  }

  beforeEach(() => {
    vi.useFakeTimers();
    sync.paused = false;
    sync.requestSync.mockReset().mockResolvedValue();
    sync.setPaused.mockReset().mockResolvedValue();
    refresh.mockReset();
  });

  afterEach(async () => {
    if (component) await unmount(component);
    component = undefined;
    vi.useRealTimers();
  });

  it("clears a failure the next pass resolved without any status event", async () => {
    show(FAILING);
    expect(document.body.textContent).toContain("Server unreachable");
    found = { kind: "carried", passAtMs: 2 };
    await vi.advanceTimersByTimeAsync(DELIVERY_REFRESH_MS);
    expect(document.body.textContent).not.toContain("Server unreachable");
    expect(document.body.querySelector("[role='status']")).toBeNull();
  });

  it.each([
    ["in place when the vault's full copy does not deliver yet", { state: "off", host: "192.168.1.20" }, 1, 0],
    ["in Settings when the vault has no server", null, 0, 1],
  ] as const)("sets the server up %s", async (_where, vaultServer, dialogs, settings) => {
    launcher.open.mockReset();
    server.openDialog.mockReset();
    server.setup = { phase: "none", vaultServer, refreshing: null };
    show({ kind: "none", ownServer: false });
    [...document.querySelectorAll("button")].find((button) => button.textContent === "Set up a server")?.click();
    await vi.dynamicImportSettled();
    await vi.advanceTimersByTimeAsync(0);
    expect(server.openDialog).toHaveBeenCalledTimes(dialogs);
    expect(launcher.open).toHaveBeenCalledTimes(settings);
  });

  it("shows the fallback line until a problem takes its place", async () => {
    show({ kind: "carried", passAtMs: 1 });
    expect(document.body.textContent).toContain("Member changes wait");
    found = FAILING;
    await vi.advanceTimersByTimeAsync(DELIVERY_REFRESH_MS);
    expect(document.body.textContent).toContain("Server unreachable");
    expect(document.body.textContent).not.toContain("Member changes wait");
  });

  it("names a server on another version without a retry that would fail the same way", () => {
    show({ kind: "failing", problem: "relayNeedsUpdate", passAtMs: 1 });
    expect(document.body.textContent).toContain("Your server needs an update");
    expect(document.querySelector("[data-notice-retry]")).toBeNull();
  });

  it("keeps a retry pending until a pass reports, then shows the failure that remains", async () => {
    show(FAILING);
    await pressRetry();
    await vi.advanceTimersByTimeAsync(RETRY_READ_MS * 3);
    expect(sync.requestSync).toHaveBeenCalledTimes(1);
    expect(retryState()).toBe("pending");
    found = { ...FAILING, passAtMs: 2 };
    await vi.advanceTimersByTimeAsync(RETRY_READ_MS);
    expect(retryState()).toBe("idle");
    expect(document.body.textContent).toContain("Server unreachable");
  });

  it("ends a retry no pass answered as failed", async () => {
    show({ kind: "unnamed", reason: "claimLimit" });
    await pressRetry();
    await vi.advanceTimersByTimeAsync(RETRY_WAIT_MS + RETRY_READ_MS);
    expect(retryState()).toBe("idle");
  });

  it("resumes paused sync in place", async () => {
    sync.paused = true;
    show({ kind: "carried", passAtMs: 1 });
    expect(document.body.textContent).not.toContain("travel through");
    await pressRetry();
    expect(sync.setPaused).toHaveBeenCalledWith(false);
  });

  it("stops reading the delivery once it is closed", async () => {
    show(FAILING);
    await pressRetry();
    await vi.advanceTimersByTimeAsync(RETRY_READ_MS);
    if (component) await unmount(component);
    component = undefined;
    refresh.mockClear();
    await vi.advanceTimersByTimeAsync(RETRY_WAIT_MS);
    expect(refresh).not.toHaveBeenCalled();
  });
});
