import { fromThousandths, toThousandths } from "$lib/music/thousandths";
import { parseProjectIcon, serializeProjectIcon } from "$lib/projects/icons/values";

export type MusicSoundscapeSourceKind = "generated-noise" | "local-loop" | "bundled-loop";
/** Sounds the app generates, in the order lists show them: rain from light to near, weather and water, animals, fire, a room, a train, then plain noise from low to high. */
export const GENERATED_SOUND_KINDS = [
  "rain-distant",
  "rain-steady",
  "rain-heavy",
  "rain-leaves",
  "rain-window",
  "rain-dripping",
  "thunder",
  "wind",
  "stream",
  "waves",
  "birds",
  "crickets",
  "owl",
  "fire",
  "ventilation",
  "train",
  "brown",
  "pink",
  "white",
] as const;
export type MusicGeneratedNoiseKind = (typeof GENERATED_SOUND_KINDS)[number];
/** Recordings of real places that ship with the app, for sounds that generation cannot make real. */
export const BUNDLED_RECORDINGS = ["cafe", "reading-room"] as const;
export type MusicBundledRecording = (typeof BUNDLED_RECORDINGS)[number];
export type MusicSoundscapeAvailability = "available" | "missing" | "unsupported";
export type MusicSoundscapeStatus = "idle" | "playing" | "paused" | "error";
export const MAX_SOUNDSCAPE_LAYERS = 16;

export interface MusicSoundscapeDefinition {
  id: string;
  sourceKind: MusicSoundscapeSourceKind;
  generatedKind: MusicGeneratedNoiseKind | null;
  bundledIdentity: string | null;
  name: string;
  icon: string;
  availability: MusicSoundscapeAvailability;
  localPath: string | null;
  createdAtMs: number;
  updatedAtMs: number;
  version: number;
}

export interface MusicSoundscapeWrite {
  id: string;
  sourceKind: MusicSoundscapeSourceKind;
  generatedKind: MusicGeneratedNoiseKind | null;
  bundledIdentity: string | null;
  name: string;
  icon: string;
  localPath: string | null;
  expectedVersion: number | null;
  updatedAtMs: number;
}

/** The preset the soundscape plays; output follows the Music volume setting, so no volume is stored here. */
export interface MusicSoundscapeState {
  /** An automatic selection requires fresh native phase admission after restart. */
  automaticIntent: boolean;
  activePresetId: string | null;
  desiredPlaying: boolean;
  updatedAtMs: number;
  version: number;
}

/** Highest preset level: twice the Music volume setting before output clamps at full scale. */
export const MAX_SOUNDSCAPE_PRESET_LEVEL = 2;
/** Level of a new preset: the Music volume setting itself, shown as 0%. */
export const DEFAULT_SOUNDSCAPE_PRESET_LEVEL = 1;
/** Highest share of the preset level one sound plays at. */
const MAX_SOUNDSCAPE_PRESET_SOUND_LEVEL = 1;

/** Strongest natural variation of a sound in a preset. */
const MAX_SOUNDSCAPE_PRESET_SOUND_VARIATION = 1;
/** Shortest and longest average pause of a sound that comes now and then, in seconds. */
export const SOUNDSCAPE_PAUSE_SECONDS = { min: 15, max: 1800 } as const;

/** One sound in a preset mix. */
export interface MusicSoundscapePresetSound {
  soundscapeId: string;
  /** Share of the preset level, from 0 (silent) to 1 (full). */
  level: number;
  /** How far the sound drifts and swells on its own while it plays, from 0 (steady) to 1. */
  variation: number;
  /** Seconds that a sound which comes now and then rests on average; other sounds ignore it. */
  pauseSeconds: number;
}

/**
 * Named mix of soundscape sounds, the only thing a soundscape plays. Its level multiplies the Music volume setting.
 * Removing a sound can leave a preset empty until it is edited. Levels are multipliers here; the vault stores them as
 * integer thousandths, and the parser and {@link presetWriteWire} convert at the command boundary.
 */
export interface MusicSoundscapePreset {
  id: string;
  name: string;
  icon: string;
  level: number;
  sounds: MusicSoundscapePresetSound[];
  createdAtMs: number;
  updatedAtMs: number;
  version: number;
}

export interface MusicSoundscapePresetWrite {
  id: string;
  name: string;
  icon: string;
  level: number;
  sounds: MusicSoundscapePresetSound[];
  expectedVersion: number | null;
  updatedAtMs: number;
}

/** A preset sound as the save command takes it, with its level and variation in thousandths. */
export interface MusicSoundscapePresetSoundWire {
  soundscapeId: string;
  levelMilli: number;
  variationMilli: number;
  pauseSeconds: number;
}

/** A preset save as the command takes it, with levels in thousandths. */
export interface MusicSoundscapePresetWriteWire extends Omit<MusicSoundscapePresetWrite, "level" | "sounds"> {
  levelMilli: number;
  sounds: MusicSoundscapePresetSoundWire[];
}

/** A preset save with its multipliers rounded to the thousandths the vault stores. */
export function presetWriteWire(write: MusicSoundscapePresetWrite): MusicSoundscapePresetWriteWire {
  const { level: presetLevel, sounds, ...fields } = write;
  return {
    ...fields,
    levelMilli: toThousandths(presetLevel),
    sounds: sounds.map((sound) => ({
      soundscapeId: sound.soundscapeId,
      levelMilli: toThousandths(sound.level),
      variationMilli: toThousandths(sound.variation),
      pauseSeconds: sound.pauseSeconds,
    })),
  };
}

export interface MusicSoundscapeStateWrite {
  activePresetId: string | null;
  desiredPlaying: boolean;
  expectedVersion: number;
  updatedAtMs: number;
}

export interface MusicSoundscapeSnapshot {
  status: MusicSoundscapeStatus;
  sourceId: string | null;
  errorCode: string | null;
}

/** The adjustable part of a playing layer. */
export interface MusicSoundscapeLayerLevel {
  /** Share of the preset level, from 0 to 1. */
  level: number;
  /** How much the level varies on its own while the layer plays, from 0 to 1. */
  variation: number;
  /** Seconds that a sound which comes now and then rests on average; other sounds ignore it. */
  pauseSeconds: number;
}

export interface MusicSoundscapeStartLayer extends MusicSoundscapeLayerLevel {
  sourceId: string;
  generatedKind: MusicGeneratedNoiseKind | null;
  bundledIdentity: string | null;
  localPath: string | null;
}

export interface MusicSoundscapeStartRequest extends MusicSoundscapeStartLayer {
  extraSources: MusicSoundscapeStartLayer[];
  /** Multiplier of the Music volume setting, from 0 to 2. */
  presetLevel: number;
  /** Changes a playing mix in place, so layers that stay chosen keep playing and only new ones fade in. */
  keepPlayingLayers?: boolean;
}

const sourceKinds = new Set<MusicSoundscapeSourceKind>(["generated-noise", "local-loop", "bundled-loop"]);
const generatedKinds = new Set<MusicGeneratedNoiseKind>(GENERATED_SOUND_KINDS);
const availability = new Set<MusicSoundscapeAvailability>(["available", "missing", "unsupported"]);
const statuses = new Set<MusicSoundscapeStatus>(["idle", "playing", "paused", "error"]);

function record(value: unknown, label: string): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) throw new Error(`${label} must be an object`);
  return value as Record<string, unknown>;
}
function text(value: unknown, label: string): string { if (typeof value !== "string") throw new Error(`${label} must be a string`); return value; }
function iconText(value: unknown, label: string): string {
  const icon = text(value, label);
  if (icon.length > 500 || serializeProjectIcon(parseProjectIcon(icon)) !== icon) throw new Error(`${label} is invalid`);
  return icon;
}
function optionalText(value: unknown, label: string): string | null { return value === null ? null : text(value, label); }
function number(value: unknown, label: string): number { if (typeof value !== "number" || !Number.isFinite(value)) throw new Error(`${label} must be finite`); return value; }
function integer(value: unknown, label: string): number { const result = number(value, label); if (!Number.isSafeInteger(result)) throw new Error(`${label} must be an integer`); return result; }
function boolean(value: unknown, label: string): boolean { if (typeof value !== "boolean") throw new Error(`${label} must be boolean`); return value; }
function enumeration<T extends string>(value: unknown, values: ReadonlySet<T>, label: string): T { if (typeof value !== "string" || !values.has(value as T)) throw new Error(`${label} is unsupported`); return value as T; }

export function parseMusicSoundscape(value: unknown, label = "soundscape"): MusicSoundscapeDefinition {
  const row = record(value, label);
  return {
    id: text(row.id, `${label}.id`),
    sourceKind: enumeration(row.sourceKind, sourceKinds, `${label}.sourceKind`),
    generatedKind: row.generatedKind === null ? null : enumeration(row.generatedKind, generatedKinds, `${label}.generatedKind`),
    bundledIdentity: optionalText(row.bundledIdentity, `${label}.bundledIdentity`),
    name: text(row.name, `${label}.name`),
    icon: iconText(row.icon, `${label}.icon`),
    availability: enumeration(row.availability, availability, `${label}.availability`),
    localPath: optionalText(row.localPath, `${label}.localPath`),
    createdAtMs: integer(row.createdAtMs, `${label}.createdAtMs`),
    updatedAtMs: integer(row.updatedAtMs, `${label}.updatedAtMs`),
    version: integer(row.version, `${label}.version`),
  };
}
export function parseMusicSoundscapes(value: unknown): MusicSoundscapeDefinition[] {
  if (!Array.isArray(value)) throw new Error("soundscapes must be an array");
  return value.map((entry, index) => parseMusicSoundscape(entry, `soundscapes[${index}]`));
}
export function parseMusicSoundscapeState(value: unknown): MusicSoundscapeState {
  const row = record(value, "soundscape state");
  const activePresetId = optionalText(row.activePresetId, "soundscape state.activePresetId");
  const desiredPlaying = boolean(row.desiredPlaying, "soundscape state.desiredPlaying");
  if (desiredPlaying && activePresetId === null) throw new Error("soundscape state cannot play without a preset");
  return {
    automaticIntent: boolean(row.automaticIntent, "soundscape state.automaticIntent"),
    activePresetId,
    desiredPlaying,
    updatedAtMs: integer(row.updatedAtMs, "soundscape state.updatedAtMs"),
    version: integer(row.version, "soundscape state.version"),
  };
}
export function parseMusicSoundscapeSnapshot(value: unknown): MusicSoundscapeSnapshot {
  const row = record(value, "soundscape snapshot");
  return { status: enumeration(row.status, statuses, "soundscape snapshot.status"), sourceId: optionalText(row.sourceId, "soundscape snapshot.sourceId"), errorCode: optionalText(row.errorCode, "soundscape snapshot.errorCode") };
}
/** A stored level in thousandths, checked against its multiplier range and returned as a multiplier. */
function levelFromMilli(value: unknown, max: number, label: string): number {
  const milli = integer(value, label);
  if (milli < 0 || milli > toThousandths(max)) throw new Error(`${label} is out of range`);
  return fromThousandths(milli);
}
/** A stored average pause, checked against its range. */
function pauseSeconds(value: unknown, label: string): number {
  const seconds = integer(value, label);
  if (seconds < SOUNDSCAPE_PAUSE_SECONDS.min || seconds > SOUNDSCAPE_PAUSE_SECONDS.max) throw new Error(`${label} is out of range`);
  return seconds;
}
function presetSounds(value: unknown, label: string): MusicSoundscapePresetSound[] {
  if (!Array.isArray(value)) throw new Error(`${label} is invalid`);
  const sounds = value.map((entry, index) => {
    const sound = record(entry, `${label}[${index}]`);
    return {
      soundscapeId: text(sound.soundscapeId, `${label}[${index}].soundscapeId`),
      level: levelFromMilli(sound.levelMilli, MAX_SOUNDSCAPE_PRESET_SOUND_LEVEL, `${label}[${index}].levelMilli`),
      variation: levelFromMilli(sound.variationMilli, MAX_SOUNDSCAPE_PRESET_SOUND_VARIATION, `${label}[${index}].variationMilli`),
      pauseSeconds: pauseSeconds(sound.pauseSeconds, `${label}[${index}].pauseSeconds`),
    };
  });
  if (new Set(sounds.map((sound) => sound.soundscapeId)).size !== sounds.length) throw new Error(`${label} repeats a sound`);
  return sounds;
}
export function parseMusicSoundscapePreset(value: unknown, label = "sound preset"): MusicSoundscapePreset {
  const row = record(value, label);
  return {
    id: text(row.id, `${label}.id`),
    name: text(row.name, `${label}.name`),
    icon: iconText(row.icon, `${label}.icon`),
    level: levelFromMilli(row.levelMilli, MAX_SOUNDSCAPE_PRESET_LEVEL, `${label}.levelMilli`),
    sounds: presetSounds(row.sounds, `${label}.sounds`),
    createdAtMs: integer(row.createdAtMs, `${label}.createdAtMs`),
    updatedAtMs: integer(row.updatedAtMs, `${label}.updatedAtMs`),
    version: integer(row.version, `${label}.version`),
  };
}
export function parseMusicSoundscapePresets(value: unknown): MusicSoundscapePreset[] {
  if (!Array.isArray(value)) throw new Error("sound presets must be an array");
  return value.map((entry, index) => parseMusicSoundscapePreset(entry, `sound presets[${index}]`));
}
