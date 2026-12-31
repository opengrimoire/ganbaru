import { describe, expect, it } from "vitest";
import { en } from "$lib/i18n/messages/en";
import { es } from "$lib/i18n/messages/es";
import type { Translate } from "$lib/i18n/translator.svelte";
import { MAX_SOUNDSCAPE_LAYERS, type MusicSoundscapeDefinition } from "./contracts";
import {
  formatPresetLevelAdjustment,
  presetDisplayName,
  presetLevelAdjustment,
  presetLevelFromAdjustment,
  setPresetDraftSoundLevel,
  setPresetDraftSoundVariation,
  soundDisplayName,
  togglePresetDraftSound,
} from "./presets";

function sound(id: string, name: string): MusicSoundscapeDefinition {
  return {
    id, sourceKind: "local-loop", generatedKind: null, bundledIdentity: null, name, icon: "lucide:audio-lines",
    availability: "available", localPath: `/sounds/${id}.ogg`, createdAtMs: 1, updatedAtMs: 1, version: 1,
  };
}

const ids = (sounds: readonly { soundscapeId: string }[]) => sounds.map((entry) => entry.soundscapeId);

describe("soundscape preset drafts", () => {
  it("adds sounds at full share at the end and removes them without reordering the rest", () => {
    expect(togglePresetDraftSound([], "rain")).toEqual([{ soundscapeId: "rain", level: 1, variation: 0 }]);
    const draft = [{ soundscapeId: "rain", level: 0.4, variation: 0.3 }, { soundscapeId: "cafe", level: 1, variation: 0 }];
    expect(ids(togglePresetDraftSound(draft, "fire"))).toEqual(["rain", "cafe", "fire"]);
    expect(togglePresetDraftSound([...draft, { soundscapeId: "fire", level: 1, variation: 0 }], "cafe")).toEqual([{ soundscapeId: "rain", level: 0.4, variation: 0.3 }, { soundscapeId: "fire", level: 1, variation: 0 }]);
  });

  it("refuses to grow past the layer limit but still allows removal at the limit", () => {
    const full = Array.from({ length: MAX_SOUNDSCAPE_LAYERS }, (_, index) => ({ soundscapeId: `sound-${index}`, level: 1, variation: 0 }));
    expect(togglePresetDraftSound(full, "extra")).toEqual(full);
    expect(togglePresetDraftSound(full, "sound-0")).toHaveLength(MAX_SOUNDSCAPE_LAYERS - 1);
  });

  it("changes one sound's share and clamps it from silent to full", () => {
    const draft = [{ soundscapeId: "rain", level: 1, variation: 0 }, { soundscapeId: "cafe", level: 1, variation: 0.5 }];
    expect(setPresetDraftSoundLevel(draft, "cafe", 0.25)).toEqual([draft[0], { soundscapeId: "cafe", level: 0.25, variation: 0.5 }]);
    expect(setPresetDraftSoundLevel(draft, "rain", 1.4)[0].level).toBe(1);
    expect(setPresetDraftSoundLevel(draft, "rain", -0.2)[0].level).toBe(0);
  });

  it("changes how much one sound varies without touching its level, clamped from steady to strongest", () => {
    const draft = [{ soundscapeId: "rain", level: 1, variation: 0 }, { soundscapeId: "cafe", level: 0.6, variation: 0 }];
    expect(setPresetDraftSoundVariation(draft, "cafe", 0.35)).toEqual([draft[0], { soundscapeId: "cafe", level: 0.6, variation: 0.35 }]);
    expect(setPresetDraftSoundVariation(draft, "rain", 1.4)[0].variation).toBe(1);
    expect(setPresetDraftSoundVariation(draft, "rain", -0.2)[0].variation).toBe(0);
  });
});

describe("soundscape preset levels", () => {
  it("maps the slider center to the Music volume and its ends to silence and double", () => {
    expect(presetLevelFromAdjustment(0)).toBe(1);
    expect(presetLevelFromAdjustment(-100)).toBe(0);
    expect(presetLevelFromAdjustment(-50)).toBe(0.5);
    expect(presetLevelFromAdjustment(100)).toBe(2);
    expect(presetLevelAdjustment(0.5)).toBe(-50);
    expect(presetLevelAdjustment(1.5)).toBe(50);
  });

  it("clamps slider positions outside the supported range", () => {
    expect(presetLevelFromAdjustment(-150)).toBe(0);
    expect(presetLevelFromAdjustment(140)).toBe(2);
  });

  it("formats slider positions as signed percents in the reader's locale", () => {
    expect(formatPresetLevelAdjustment("en", 25)).toBe("+25%");
    expect(formatPresetLevelAdjustment("en", -100)).toBe("-100%");
    expect(formatPresetLevelAdjustment("en", 0)).toBe("0%");
    expect(formatPresetLevelAdjustment("es", 25)).toBe("+25\u00a0%");
  });
});

describe("soundscape preset names", () => {
  const t = ((key: string) => `translated:${key}`) as Translate;

  it("localizes seeded presets until the listener renames them", () => {
    expect(presetDisplayName({ id: "preset-generated-pink-noise", name: "Rain (moderate)" }, t)).toBe("translated:music.soundscape.seededName.rainModerate");
    expect(presetDisplayName({ id: "preset-generated-rain-forest", name: "Rain (forest)" }, t)).toBe("translated:music.soundscape.seededName.rainForest");
    expect(presetDisplayName({ id: "preset-generated-pink-noise", name: "Desk rain" }, t)).toBe("Desk rain");
    expect(presetDisplayName({ id: "evening", name: "Rain (moderate)" }, t)).toBe("Rain (moderate)");
  });
});

describe("soundscape layer names", () => {
  const t = ((key: string) => `translated:${key}`) as Translate;

  it("names generated layers by their localized noise and local layers by their stored name", () => {
    expect(soundDisplayName({ ...sound("generated-brown-noise", "Brown noise"), sourceKind: "generated-noise", generatedKind: "brown", localPath: null }, t)).toBe("translated:music.soundscape.generatedName.brown");
    expect(soundDisplayName(sound("thunder", "Thunder"), t)).toBe("Thunder");
  });

  it("never names a layer like another layer or like a soundscape", () => {
    for (const { music } of [en, es]) {
      const layers = Object.values(music.soundscape.generatedName);
      const soundscapes = new Set<string>(Object.values(music.soundscape.seededName));
      expect(new Set<string>(layers).size).toBe(layers.length);
      expect(layers.filter((name) => soundscapes.has(name))).toEqual([]);
    }
  });
});
