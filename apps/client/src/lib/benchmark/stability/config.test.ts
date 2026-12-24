import { describe, expect, it } from "vitest";
import { parseProbeConfig } from "./config";

const valid = { task: "surfaces", startAt: "2026-11-25T10:00:00", surfaces: null };

describe("parseProbeConfig", () => {
  it("accepts every surface or a list of them", () => {
    expect(parseProbeConfig({ ...valid, surfaces: null }).surfaces).toBeNull();
    expect(parseProbeConfig({ ...valid, surfaces: ["launch"] }).surfaces).toEqual(["launch"]);
  });

  it.each([null, {}, { ...valid, startAt: "soon" }, { ...valid, surfaces: [1] }, { ...valid, task: "both" }])("refuses %j", (value) => {
    expect(() => parseProbeConfig(value)).toThrow();
  });
});
