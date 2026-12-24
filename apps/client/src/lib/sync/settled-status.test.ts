import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { OFF_SYNC_STATUS, type SyncState, type SyncStatusView } from "$lib/api/sync";
import { createSettledSyncStatus } from "./settled-status";

const DELAY_MS = 2_000;

function status(state: SyncState, waiting = 0): SyncStatusView {
  return { ...OFF_SYNC_STATUS, state, role: "client", waiting };
}

/** Feeds statuses through a presenter and records what it shows, tracking the shown status like the store does. */
function harness() {
  const shown: SyncStatusView[] = [];
  const presenter = createSettledSyncStatus((next) => shown.push(next), DELAY_MS);
  return {
    shown,
    presenter,
    receive(next: SyncStatusView): void {
      presenter.receive(next, shown.at(-1) ?? null);
    },
  };
}

describe("createSettledSyncStatus", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("keeps showing up to date through a short pass", () => {
    const { shown, receive } = harness();
    receive(status("idle"));
    receive(status("syncing"));
    vi.advanceTimersByTime(DELAY_MS - 1);
    receive(status("idle"));
    vi.advanceTimersByTime(DELAY_MS * 2);
    expect(shown.map((next) => next.state)).toEqual(["idle", "idle"]);
  });

  it("shows syncing once a pass outlasts the delay, with its latest status", () => {
    const { shown, receive } = harness();
    receive(status("idle"));
    receive(status("syncing", 1));
    receive(status("syncing", 5));
    vi.advanceTimersByTime(DELAY_MS);
    expect(shown.at(-1)).toEqual(status("syncing", 5));
    receive(status("syncing", 2));
    expect(shown.at(-1)).toEqual(status("syncing", 2));
  });

  it("shows the first status at once, even a pass", () => {
    const { shown, receive } = harness();
    receive(status("syncing"));
    expect(shown.map((next) => next.state)).toEqual(["syncing"]);
  });

  it("shows a failure at once and drops the held pass", () => {
    const { shown, receive } = harness();
    receive(status("idle"));
    receive(status("syncing"));
    receive(status("offline"));
    vi.advanceTimersByTime(DELAY_MS * 2);
    expect(shown.map((next) => next.state)).toEqual(["idle", "offline"]);
  });

  it("never reveals a pass held before a cancel", () => {
    const { shown, presenter, receive } = harness();
    receive(status("idle"));
    receive(status("syncing"));
    presenter.cancel();
    vi.advanceTimersByTime(DELAY_MS * 2);
    expect(shown.map((next) => next.state)).toEqual(["idle"]);
  });
});
