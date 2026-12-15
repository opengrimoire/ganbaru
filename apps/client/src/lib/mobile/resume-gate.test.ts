import { describe, expect, it, vi } from "vitest";
import { fingerprintOf, localDayFingerprint, ResumeReconcileGate } from "./resume-gate";

describe("ResumeReconcileGate", () => {
  it("skips fingerprinted work until its inputs change, however much time passes", async () => {
    let nowMs = 0;
    const gate = new ResumeReconcileGate<"calendar">(30_000, () => nowMs);
    const work = vi.fn(() => Promise.resolve());

    await gate.run("calendar", fingerprintOf(4, "en"), work);
    nowMs = 3_600_000;
    await gate.run("calendar", fingerprintOf(4, "en"), work);
    expect(work).toHaveBeenCalledTimes(1);

    await gate.run("calendar", fingerprintOf(5, "en"), work);
    await gate.run("calendar", fingerprintOf(5, "es"), work);
    expect(work).toHaveBeenCalledTimes(3);
  });

  it("runs work without a fingerprint again only once the interval has passed", async () => {
    let nowMs = 1_000;
    const gate = new ResumeReconcileGate<"usage">(30_000, () => nowMs);
    const work = vi.fn(() => Promise.resolve());

    await gate.run("usage", null, work);
    nowMs += 29_999;
    await gate.run("usage", null, work);
    expect(work).toHaveBeenCalledTimes(1);
    nowMs += 1;
    await gate.run("usage", null, work);
    expect(work).toHaveBeenCalledTimes(2);
  });

  it("records nothing for a failed run, so the next return tries again", async () => {
    const gate = new ResumeReconcileGate<"reminders">(30_000, () => 0);
    const work = vi.fn()
      .mockRejectedValueOnce(new Error("native queue unavailable"))
      .mockResolvedValue(undefined);

    await expect(gate.run("reminders", "same", work)).rejects.toThrow("native queue unavailable");
    await gate.run("reminders", "same", work);
    await gate.run("reminders", "same", work);
    expect(work).toHaveBeenCalledTimes(2);
  });

  it("keeps each key's last run apart", () => {
    const gate = new ResumeReconcileGate<"a" | "b">(30_000, () => 0);
    gate.record("a", "x");
    expect(gate.due("a", "x")).toBe(false);
    expect(gate.due("b", "x")).toBe(true);
  });
});

describe("localDayFingerprint", () => {
  it("changes when the local day rolls over and stays the same within a day", () => {
    const morning = new Date(2026, 11, 15, 8, 0);
    const evening = new Date(2026, 11, 15, 22, 30);
    const nextDay = new Date(2026, 11, 16, 0, 5);
    expect(localDayFingerprint(morning)).toBe(localDayFingerprint(evening));
    expect(localDayFingerprint(nextDay)).not.toBe(localDayFingerprint(evening));
  });
});
