import { formatNumber } from "$lib/i18n/formatters";
import type { AppLocale } from "$lib/i18n/locales";
import type { Translate } from "$lib/i18n/translator.svelte";
import {
  BUNDLED_RECORDINGS,
  MAX_SOUNDSCAPE_LAYERS,
  MAX_SOUNDSCAPE_PRESET_LEVEL,
  SOUNDSCAPE_PAUSE_SECONDS,
  type MusicGeneratedNoiseKind,
  type MusicSoundscapeDefinition,
  type MusicSoundscapePreset,
  type MusicSoundscapePresetSound,
} from "./contracts";

type SeededPresetName =
  | "rainSoft"
  | "rainModerate"
  | "rainHeavy"
  | "rainWindow"
  | "rainForest"
  | "thunderstorm"
  | "stream"
  | "waves"
  | "forestMorning"
  | "summerNight"
  | "fireplace"
  | "campfire"
  | "coffeeShop"
  | "library"
  | "nightTrain";

/** Seeded soundscapes keyed by id, with their localized name and the English name they are stored under. */
const SEEDED_PRESETS: Readonly<Record<string, { name: SeededPresetName; storedName: string }>> = {
  "preset-generated-brown-noise": { name: "rainSoft", storedName: "Rain (soft)" },
  "preset-generated-pink-noise": { name: "rainModerate", storedName: "Rain (moderate)" },
  "preset-generated-white-noise": { name: "rainHeavy", storedName: "Rain (heavy)" },
  "preset-generated-rain-window": { name: "rainWindow", storedName: "Rain (window)" },
  "preset-generated-rain-forest": { name: "rainForest", storedName: "Rain (forest)" },
  "preset-generated-thunderstorm": { name: "thunderstorm", storedName: "Thunderstorm" },
  "preset-generated-stream": { name: "stream", storedName: "Stream" },
  "preset-generated-waves": { name: "waves", storedName: "Ocean waves" },
  "preset-generated-forest-morning": { name: "forestMorning", storedName: "Forest morning" },
  "preset-generated-summer-night": { name: "summerNight", storedName: "Summer night" },
  "preset-generated-fireplace": { name: "fireplace", storedName: "Fireplace" },
  "preset-generated-campfire": { name: "campfire", storedName: "Campfire" },
  "preset-generated-coffee-shop": { name: "coffeeShop", storedName: "Coffee shop" },
  "preset-generated-library": { name: "library", storedName: "Library" },
  "preset-generated-night-train": { name: "nightTrain", storedName: "Night train" },
};

/** Level a sound joins a preset draft at: the full preset level. */
export const DEFAULT_PRESET_SOUND_LEVEL = 1;
/** Variation a sound joins a preset draft with: none, so an added sound plays as it is until the listener asks for more. */
export const DEFAULT_PRESET_SOUND_VARIATION = 0;
/** Average pause a sound that comes now and then joins a preset draft with, in seconds. */
export const DEFAULT_PRESET_SOUND_PAUSE_SECONDS = 30;

/** Average pauses the editor offers, in seconds: fine steps for a near storm or a busy place, wide ones for rare sounds. */
export const PRESET_SOUND_PAUSE_STEPS = [15, 30, 45, 60, 120, 180, 240, 300, 480, 600, 900, 1200, 1800] as const;

/** Ends of the preset level slider, in percent of the Music volume setting. */
export const PRESET_LEVEL_ADJUSTMENT_RANGE = { min: -100, max: 100 } as const;

/** Signed, localized percent for a preset level slider position, such as +25% or -50%. */
export function formatPresetLevelAdjustment(locale: AppLocale, adjustment: number): string {
  return formatNumber(locale, adjustment / 100, { style: "percent", signDisplay: "exceptZero", maximumFractionDigits: 0 });
}

/** Slider position from -100 to +100 for a preset level, where 0 matches the Music volume setting. */
export function presetLevelAdjustment(level: number): number {
  return Math.round((level - 1) * 100);
}

/** Preset level for a slider position from -100 to +100, clamped to the supported range. */
export function presetLevelFromAdjustment(adjustment: number): number {
  return Math.min(MAX_SOUNDSCAPE_PRESET_LEVEL, Math.max(0, 1 + adjustment / 100));
}

/** Localized name of a seeded preset until the listener renames it; other presets keep their stored name. */
export function presetDisplayName(preset: Pick<MusicSoundscapePreset, "id" | "name">, t: Translate): string {
  const seeded = SEEDED_PRESETS[preset.id];
  return seeded && preset.name === seeded.storedName ? t(`music.soundscape.seededName.${seeded.name}`) : preset.name;
}

/** Display name of a layer: a sound that comes with the app uses its localized name. */
export function soundDisplayName(definition: MusicSoundscapeDefinition, t: Translate): string {
  if (definition.generatedKind) return t(`music.soundscape.generatedName.${definition.generatedKind}`);
  const recording = BUNDLED_RECORDINGS.find((identity) => identity === definition.bundledIdentity);
  return recording ? t(`music.soundscape.bundledName.${recording}`) : definition.name;
}

/** Add or remove one sound from a preset draft, keeping order and never growing past the layer limit. */
export function togglePresetDraftSound(sounds: readonly MusicSoundscapePresetSound[], id: string): MusicSoundscapePresetSound[] {
  if (sounds.some((sound) => sound.soundscapeId === id)) return sounds.filter((sound) => sound.soundscapeId !== id);
  if (sounds.length >= MAX_SOUNDSCAPE_LAYERS) return [...sounds];
  return [...sounds, { soundscapeId: id, level: DEFAULT_PRESET_SOUND_LEVEL, variation: DEFAULT_PRESET_SOUND_VARIATION, pauseSeconds: DEFAULT_PRESET_SOUND_PAUSE_SECONDS }];
}

/** Change how much one sound varies on its own, clamped from steady to the strongest variation. */
export function setPresetDraftSoundVariation(sounds: readonly MusicSoundscapePresetSound[], id: string, variation: number): MusicSoundscapePresetSound[] {
  const next = Math.min(1, Math.max(0, variation));
  return sounds.map((sound) => sound.soundscapeId === id ? { ...sound, variation: next } : sound);
}

/** Generated sounds that rest between one time and the next. */
const KINDS_WITH_PAUSES: ReadonlySet<MusicGeneratedNoiseKind | null> = new Set<MusicGeneratedNoiseKind>(["thunder", "owl"]);

/** Whether a layer sounds now and then, with a pause the listener can choose, instead of all the time. */
export function soundComesNowAndThen(definition: Pick<MusicSoundscapeDefinition, "generatedKind">): boolean {
  return KINDS_WITH_PAUSES.has(definition.generatedKind);
}

/** Position of the offered pause closest to a stored one. */
export function presetSoundPauseStep(seconds: number): number {
  const distances = PRESET_SOUND_PAUSE_STEPS.map((step) => Math.abs(step - seconds));
  return distances.indexOf(Math.min(...distances));
}

/** Localized average pause, in minutes from one minute on. */
export function formatPresetSoundPause(locale: AppLocale, seconds: number): string {
  const minutes = seconds >= 60;
  return formatNumber(locale, minutes ? seconds / 60 : seconds, { style: "unit", unit: minutes ? "minute" : "second", unitDisplay: "short", maximumFractionDigits: 0 });
}

/** Change the average pause of one sound that comes now and then, clamped to the supported range. */
export function setPresetDraftSoundPause(sounds: readonly MusicSoundscapePresetSound[], id: string, pauseSeconds: number): MusicSoundscapePresetSound[] {
  const next = Math.min(SOUNDSCAPE_PAUSE_SECONDS.max, Math.max(SOUNDSCAPE_PAUSE_SECONDS.min, pauseSeconds));
  return sounds.map((sound) => sound.soundscapeId === id ? { ...sound, pauseSeconds: next } : sound);
}

/** Change one sound's share of the preset level, clamped from silent to full. */
export function setPresetDraftSoundLevel(sounds: readonly MusicSoundscapePresetSound[], id: string, level: number): MusicSoundscapePresetSound[] {
  const next = Math.min(1, Math.max(0, level));
  return sounds.map((sound) => sound.soundscapeId === id ? { ...sound, level: next } : sound);
}
