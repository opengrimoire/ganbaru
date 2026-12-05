import { describe, expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ Channel: class {}, invoke: vi.fn() }));

import { parseMobileUpdateEvent, parseMobileUpdateOutcome, toMobileUpdateError } from "./mobile-updates";

describe("parseMobileUpdateEvent", () => {
  it("reads every event kind the updater sends", () => {
    expect(parseMobileUpdateEvent({ kind: "permission" })).toEqual({ kind: "permission" });
    expect(parseMobileUpdateEvent({ kind: "verifying" })).toEqual({ kind: "verifying" });
    expect(parseMobileUpdateEvent({ kind: "installing" })).toEqual({ kind: "installing" });
    expect(parseMobileUpdateEvent({ kind: "download", receivedBytes: 5, totalBytes: 10 })).toEqual({
      kind: "download",
      receivedBytes: 5,
      totalBytes: 10,
    });
  });

  it("treats a missing or null total as unknown", () => {
    expect(parseMobileUpdateEvent({ kind: "download", receivedBytes: 5, totalBytes: null })).toMatchObject({ totalBytes: null });
    expect(parseMobileUpdateEvent({ kind: "download", receivedBytes: 5 })).toMatchObject({ totalBytes: null });
  });

  it("rejects unknown kinds and invalid byte counts", () => {
    expect(() => parseMobileUpdateEvent({ kind: "done" })).toThrow();
    expect(() => parseMobileUpdateEvent(null)).toThrow();
    expect(() => parseMobileUpdateEvent({ kind: "download", receivedBytes: -1 })).toThrow();
    expect(() => parseMobileUpdateEvent({ kind: "download", receivedBytes: 1.5 })).toThrow();
    expect(() => parseMobileUpdateEvent({ kind: "download", receivedBytes: 1, totalBytes: "2" })).toThrow();
  });
});

describe("parseMobileUpdateOutcome", () => {
  it("accepts only the known outcomes", () => {
    expect(parseMobileUpdateOutcome("installed")).toBe("installed");
    expect(parseMobileUpdateOutcome("cancelled")).toBe("cancelled");
    expect(() => parseMobileUpdateOutcome("restarted")).toThrow();
    expect(() => parseMobileUpdateOutcome({ outcome: "installed" })).toThrow();
  });
});

describe("toMobileUpdateError", () => {
  it("keeps a recognized code and message", () => {
    const error = toMobileUpdateError({ code: "packageMismatch", message: "different signer" });
    expect(error.code).toBe("packageMismatch");
    expect(error.message).toBe("different signer");
  });

  it("maps unrecognized rejections to the unknown code", () => {
    expect(toMobileUpdateError({ code: "exploded", message: "x" }).code).toBe("unknown");
    expect(toMobileUpdateError("command not found").code).toBe("unknown");
    expect(toMobileUpdateError(new Error("boom"))).toMatchObject({ code: "unknown", message: "boom" });
  });
});
