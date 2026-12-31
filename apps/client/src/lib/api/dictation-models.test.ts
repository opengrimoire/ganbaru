import { describe, expect, it } from "vitest";
import { mapDictationModels, mapWantedDictationModels } from "./dictation-models";

describe("dictation models", () => {
  it("accepts the included model and every download state", () => {
    const models = [
      { languages: ["en", "es", "it", "pt"], downloadBytes: null, state: null },
      { languages: ["fr", "de"], downloadBytes: 33_000_000, state: { kind: "downloading", percent: 40 } },
      { languages: ["ko"], downloadBytes: 31_000_000, state: null },
    ];
    expect(mapDictationModels(models)).toEqual(models);
    const wanted = ["waiting", "installed", "failed"].map((kind) => ({ languages: ["ja"], state: { kind } }));
    expect(mapWantedDictationModels(wanted)).toEqual(wanted);
  });

  it("refuses malformed models", () => {
    for (const value of [
      null,
      [null],
      [{ languages: ["xx"], state: { kind: "installed" } }],
      [{ languages: ["fr"], state: { kind: "other" } }],
      [{ languages: ["fr"], state: { kind: "downloading", percent: 101 } }],
      [{ languages: ["fr"], state: { kind: "downloading" } }],
    ]) expect(() => mapWantedDictationModels(value)).toThrow("dictation model");
    expect(() => mapDictationModels([{ languages: ["fr"], downloadBytes: 0, state: null }])).toThrow("downloadBytes");
  });
});
