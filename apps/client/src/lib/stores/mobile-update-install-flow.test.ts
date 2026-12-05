import { describe, expect, it } from "vitest";

import {
  IDLE_MOBILE_UPDATE_INSTALL,
  isMobileUpdateInFlight,
  mobileUpdateDownloadFraction,
  transitionMobileUpdateInstall,
  type MobileUpdateInstallEvent,
  type MobileUpdateInstallState,
} from "./mobile-update-install-flow";

function run(events: readonly MobileUpdateInstallEvent[], from = IDLE_MOBILE_UPDATE_INSTALL): MobileUpdateInstallState {
  return events.reduce(transitionMobileUpdateInstall, from);
}

const start = { type: "start", token: 1, version: "0.2.0" } as const;

function download(receivedBytes: number, totalBytes: number | null, token = 1): MobileUpdateInstallEvent {
  return { type: "progress", token, event: { kind: "download", receivedBytes, totalBytes } };
}

describe("transitionMobileUpdateInstall", () => {
  it("walks an attempt through every phase and returns to idle when it finishes", () => {
    const phases = [
      start,
      { type: "progress", token: 1, event: { kind: "permission" } },
      download(10, 100),
      download(60, 100),
      { type: "progress", token: 1, event: { kind: "verifying" } },
      { type: "progress", token: 1, event: { kind: "installing" } },
      { type: "finished", token: 1, outcome: "installed" },
    ] as const satisfies readonly MobileUpdateInstallEvent[];
    const seen = phases.reduce<MobileUpdateInstallState[]>(
      (states, event) => [...states, transitionMobileUpdateInstall(states.at(-1) ?? IDLE_MOBILE_UPDATE_INSTALL, event)],
      [],
    );
    expect(seen.map((state) => state.phase)).toEqual([
      "preparing",
      "permission",
      "downloading",
      "downloading",
      "verifying",
      "installing",
      "idle",
    ]);
    expect(seen[3]).toEqual({ phase: "downloading", token: 1, version: "0.2.0", receivedBytes: 60, totalBytes: 100 });
  });

  it("returns to idle when the user cancels the system confirmation", () => {
    expect(run([start, { type: "finished", token: 1, outcome: "cancelled" }])).toEqual(IDLE_MOBILE_UPDATE_INSTALL);
  });

  it("keeps the failure code and version until the failure is dismissed", () => {
    const failed = run([start, download(5, 10), { type: "failed", token: 1, code: "verification" }]);
    expect(failed).toEqual({ phase: "failed", version: "0.2.0", code: "verification" });
    expect(isMobileUpdateInFlight(failed)).toBe(false);
    expect(transitionMobileUpdateInstall(failed, { type: "dismiss" })).toEqual(IDLE_MOBILE_UPDATE_INSTALL);
  });

  it("starts a retry from a failure with the new token", () => {
    const failed = run([start, { type: "failed", token: 1, code: "network" }]);
    const retried = run([{ type: "start", token: 2, version: "0.2.0" }, download(1, null, 1), download(2, null, 2)], failed);
    expect(retried).toEqual({ phase: "downloading", token: 2, version: "0.2.0", receivedBytes: 2, totalBytes: null });
  });

  it("ignores a second start while an attempt runs", () => {
    const running = run([start, download(4, 8)]);
    expect(transitionMobileUpdateInstall(running, { type: "start", token: 2, version: "0.3.0" })).toBe(running);
  });

  it("ignores progress, results, and failures that carry another attempt's token", () => {
    const running = run([start, download(4, 8)]);
    for (const event of [
      download(8, 8, 9),
      { type: "finished", token: 9, outcome: "installed" },
      { type: "failed", token: 9, code: "network" },
    ] as const satisfies readonly MobileUpdateInstallEvent[]) {
      expect(transitionMobileUpdateInstall(running, event)).toBe(running);
    }
  });

  it("ignores progress, results, and dismissals when no attempt runs", () => {
    for (const event of [
      download(1, 2),
      { type: "finished", token: 1, outcome: "installed" },
      { type: "failed", token: 1, code: "busy" },
      { type: "dismiss" },
    ] as const satisfies readonly MobileUpdateInstallEvent[]) {
      expect(transitionMobileUpdateInstall(IDLE_MOBILE_UPDATE_INSTALL, event)).toBe(IDLE_MOBILE_UPDATE_INSTALL);
    }
  });

  it("never moves an attempt backward", () => {
    const verifying = run([start, download(10, 10), { type: "progress", token: 1, event: { kind: "verifying" } }]);
    expect(transitionMobileUpdateInstall(verifying, download(10, 10))).toBe(verifying);
    expect(transitionMobileUpdateInstall(verifying, { type: "progress", token: 1, event: { kind: "permission" } })).toBe(verifying);
    const downloading = run([start, download(50, 100)]);
    expect(transitionMobileUpdateInstall(downloading, download(40, 100))).toBe(downloading);
  });

  it("does not dismiss a running attempt", () => {
    const running = run([start]);
    expect(transitionMobileUpdateInstall(running, { type: "dismiss" })).toBe(running);
  });
});

describe("mobileUpdateDownloadFraction", () => {
  it("reports the downloaded fraction only when the total is known", () => {
    expect(mobileUpdateDownloadFraction(run([start, download(25, 100)]))).toBe(0.25);
    expect(mobileUpdateDownloadFraction(run([start, download(25, null)]))).toBeNull();
    expect(mobileUpdateDownloadFraction(run([start, download(0, 0)]))).toBeNull();
    expect(mobileUpdateDownloadFraction(run([start]))).toBeNull();
  });

  it("caps a download that overshoots its declared size", () => {
    expect(mobileUpdateDownloadFraction(run([start, download(120, 100)]))).toBe(1);
  });
});
