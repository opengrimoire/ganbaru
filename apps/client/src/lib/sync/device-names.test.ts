import { describe, expect, it } from "vitest";
import { MAX_DEVICE_NAME_BYTES, normalizeDeviceName, parseDeviceNames } from "./device-names.svelte";

describe("device names", () => {
  it("trims and collapses spaces, and clears on an empty name", () => {
    expect(normalizeDeviceName("  Alice's   laptop ")).toEqual({ ok: true, name: "Alice's laptop" });
    expect(normalizeDeviceName("   ")).toEqual({ ok: true, name: null });
  });

  it("drops characters that spoof displayed text and keeps emoji joiners", () => {
    expect(normalizeDeviceName("desk‮pot\u0007")).toEqual({ ok: true, name: "deskpot" });
    expect(normalizeDeviceName("\u{1F468}‍\u{1F4BB} desk")).toEqual({ ok: true, name: "\u{1F468}‍\u{1F4BB} desk" });
  });

  it("bounds the name in UTF-8 bytes like the enrolled label", () => {
    expect(normalizeDeviceName("a".repeat(MAX_DEVICE_NAME_BYTES))).toEqual({
      ok: true,
      name: "a".repeat(MAX_DEVICE_NAME_BYTES),
    });
    expect(normalizeDeviceName("ñ".repeat(MAX_DEVICE_NAME_BYTES / 2 + 1))).toEqual({ ok: false, reason: "tooLong" });
  });

  it("keeps only named entries of a stored map", () => {
    expect(parseDeviceNames({ a: "Desk", b: "", c: 3, d: "  ", e: "a‮b" })).toEqual({ a: "Desk" });
    expect(parseDeviceNames(["Desk"])).toEqual({});
    expect(parseDeviceNames(null)).toEqual({});
  });
});
