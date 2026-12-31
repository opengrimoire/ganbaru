import { beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: vi.fn() }));

import { mapDictationStatus, mapSystemShortcutSetup, setDictationShortcut } from "./dictation-shortcut";

const shortcut = { control: true, alt: true, shift: false, meta: false, key: "space" };

beforeEach(() => invokeMock.mockReset());

describe("mapSystemShortcutSetup", () => {
  it("reads each kind of desktop", () => {
    expect(mapSystemShortcutSetup({ kind: "managed", shortcut })).toEqual({ kind: "managed", shortcut });
    expect(mapSystemShortcutSetup({ kind: "managed", shortcut: null })).toEqual({ kind: "managed", shortcut: null });
    expect(mapSystemShortcutSetup({ kind: "manual", command: "ganbaru --dictate" }))
      .toEqual({ kind: "manual", command: "ganbaru --dictate" });
    expect(mapSystemShortcutSetup({ kind: "unavailable" })).toEqual({ kind: "unavailable" });
  });

  it("refuses incomplete answers", () => {
    expect(() => mapSystemShortcutSetup({ kind: "managed", shortcut: { ...shortcut, alt: 1 } })).toThrow();
    expect(() => mapSystemShortcutSetup({ kind: "managed" })).toThrow();
    expect(() => mapSystemShortcutSetup({ kind: "manual" })).toThrow();
    expect(() => mapSystemShortcutSetup({ kind: "other" })).toThrow();
  });
});

describe("mapDictationStatus", () => {
  const status = { listening: "hearing", text: "Listening", pending: "hello wor", level: 0.2 };

  it("reads what the microphone does and the words that can change", () => {
    expect(mapDictationStatus(status)).toEqual(status);
    expect(mapDictationStatus({ ...status, listening: "finishing", pending: "" }).listening).toBe("finishing");
  });

  it("refuses incomplete statuses", () => {
    expect(() => mapDictationStatus(null)).toThrow();
    expect(() => mapDictationStatus({ ...status, listening: "other" })).toThrow();
    expect(() => mapDictationStatus({ ...status, pending: undefined })).toThrow();
    expect(() => mapDictationStatus({ ...status, level: null })).toThrow();
  });
});

describe("setDictationShortcut", () => {
  it("tells a shortcut in use apart from a failure", async () => {
    invokeMock.mockResolvedValueOnce(null);
    await expect(setDictationShortcut(shortcut)).resolves.toBe("set");
    invokeMock.mockRejectedValueOnce({ code: "taken" });
    await expect(setDictationShortcut(shortcut)).resolves.toBe("taken");
    invokeMock.mockRejectedValueOnce({ code: "failed", message: "gsettings" });
    await expect(setDictationShortcut(null)).rejects.toMatchObject({ code: "failed" });
  });
});
