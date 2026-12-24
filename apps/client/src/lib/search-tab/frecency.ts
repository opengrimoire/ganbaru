import type { SearchPlaceWeight } from "$lib/api/navigation-search";

/**
 * How often and how recently places were opened, and which place each typed text led to, for one vault on one device.
 *
 * Scores decay exponentially, as Firefox frecency does since it replaced visit buckets: each use adds one to a score
 * that halves every half-life, so a place opened daily stays on top and one opened once a month ago fades. Typed text
 * works like Firefox input history: picking a place after typing "pla" boosts it the next time the person types any
 * prefix of "pla" again.
 */
export interface FrecencyState {
  places: FrecencyEntry[];
  inputs: FrecencyInput[];
}

export interface FrecencyEntry {
  key: string;
  /** Score as of `at`. */
  score: number;
  /** Epoch milliseconds the score was last updated. */
  at: number;
}

export interface FrecencyInput extends FrecencyEntry {
  /** Normalized text typed before the pick. */
  input: string;
}

export const FRECENCY_SCHEMA_VERSION = 1;
const DAY_MS = 86_400_000;
export const PLACE_HALF_LIFE_MS = 14 * DAY_MS;
/** Firefox decays input history by 0.975 a day, a half-life of about four weeks. */
export const INPUT_HALF_LIFE_MS = 27 * DAY_MS;
export const MAX_FRECENCY_PLACES = 500;
export const MAX_FRECENCY_INPUTS = 300;
const MAX_KEY_LENGTH = 1_100;
const MAX_INPUT_LENGTH = 64;
/** Scores below this are forgotten. */
const MIN_SCORE = 0.01;

export function emptyFrecency(): FrecencyState {
  return { places: [], inputs: [] };
}

/** Decay a score from `at` to `now`; a timestamp in the future counts as now. */
export function decayed(score: number, at: number, now: number, halfLife: number): number {
  const elapsed = Math.max(0, now - at);
  return score * 2 ** (-elapsed / halfLife);
}

/** Normalize typed text so the same words match regardless of case, accents, and spacing. */
export function normalizeInput(text: string): string {
  return text
    .normalize("NFKD")
    .replace(/\p{M}/gu, "")
    .toLowerCase()
    .replace(/\s+/gu, " ")
    .trim()
    .slice(0, MAX_INPUT_LENGTH);
}

function keepStrongest<T extends FrecencyEntry>(entries: T[], limit: number, now: number, halfLife: number): T[] {
  const live = entries.filter((entry) => decayed(entry.score, entry.at, now, halfLife) >= MIN_SCORE);
  if (live.length <= limit) return live;
  return live
    .map((entry) => ({ entry, score: decayed(entry.score, entry.at, now, halfLife) }))
    .sort((a, b) => b.score - a.score)
    .slice(0, limit)
    .map(({ entry }) => entry);
}

/** Record that a place was opened, and the text typed before it when it was picked from a search. */
export function recordUse(state: FrecencyState, key: string, now: number, typed = ""): FrecencyState {
  if (!key || key.length > MAX_KEY_LENGTH) return state;
  const place = state.places.find((entry) => entry.key === key);
  const placeScore = (place ? decayed(place.score, place.at, now, PLACE_HALF_LIFE_MS) : 0) + 1;
  const places = keepStrongest(
    [...state.places.filter((entry) => entry.key !== key), { key, score: placeScore, at: now }],
    MAX_FRECENCY_PLACES,
    now,
    PLACE_HALF_LIFE_MS,
  );
  const input = normalizeInput(typed);
  if (!input) return { places, inputs: state.inputs };
  const previous = state.inputs.find((entry) => entry.key === key && entry.input === input);
  const inputScore = (previous ? decayed(previous.score, previous.at, now, INPUT_HALF_LIFE_MS) : 0) + 1;
  const inputs = keepStrongest(
    [
      ...state.inputs.filter((entry) => entry.key !== key || entry.input !== input),
      { key, input, score: inputScore, at: now },
    ],
    MAX_FRECENCY_INPUTS,
    now,
    INPUT_HALF_LIFE_MS,
  );
  return { places, inputs };
}

/** Forget a place, such as one the person removed from their recents. */
export function forgetPlace(state: FrecencyState, key: string): FrecencyState {
  return {
    places: state.places.filter((entry) => entry.key !== key),
    inputs: state.inputs.filter((entry) => entry.key !== key),
  };
}

/** Every place's decayed score, strongest first. */
export function placeWeights(state: FrecencyState, now: number): SearchPlaceWeight[] {
  return state.places
    .map((entry) => ({ key: entry.key, weight: decayed(entry.score, entry.at, now, PLACE_HALF_LIFE_MS) }))
    .filter((entry) => entry.weight >= MIN_SCORE)
    .sort((a, b) => b.weight - a.weight);
}

/** Keys of the places picked last, newest first. */
export function recentPlaceKeys(state: FrecencyState): string[] {
  return [...state.places].sort((a, b) => b.at - a.at).map((entry) => entry.key);
}

/** Places picked before after typing text that starts with what is typed now, with their summed decayed scores. */
export function inputBoosts(state: FrecencyState, typed: string, now: number): SearchPlaceWeight[] {
  const input = normalizeInput(typed);
  if (!input) return [];
  const totals = new Map<string, number>();
  for (const entry of state.inputs) {
    if (!entry.input.startsWith(input)) continue;
    const weight = decayed(entry.score, entry.at, now, INPUT_HALF_LIFE_MS);
    totals.set(entry.key, (totals.get(entry.key) ?? 0) + weight);
  }
  return [...totals]
    .map(([key, weight]) => ({ key, weight }))
    .filter((entry) => entry.weight >= MIN_SCORE)
    .sort((a, b) => b.weight - a.weight);
}

export function serializeFrecency(state: FrecencyState): string {
  return JSON.stringify({ version: FRECENCY_SCHEMA_VERSION, places: state.places, inputs: state.inputs });
}

function isEntry(value: unknown): value is FrecencyEntry {
  if (typeof value !== "object" || value === null) return false;
  const { key, score, at } = value as Record<string, unknown>;
  return typeof key === "string" && key.length > 0 && key.length <= MAX_KEY_LENGTH
    && typeof score === "number" && Number.isFinite(score) && score > 0
    && typeof at === "number" && Number.isFinite(at);
}

function isInput(value: unknown): value is FrecencyInput {
  if (!isEntry(value)) return false;
  const { input } = value as unknown as Record<string, unknown>;
  return typeof input === "string" && input.length > 0 && input.length <= MAX_INPUT_LENGTH;
}

/** Read stored frecency; anything of another version or shape starts empty. Entries are bounded on read. */
export function parseFrecency(raw: string | null, now: number): FrecencyState {
  if (!raw) return emptyFrecency();
  let value: unknown;
  try {
    value = JSON.parse(raw);
  } catch {
    return emptyFrecency();
  }
  if (typeof value !== "object" || value === null) return emptyFrecency();
  const { version, places, inputs } = value as Record<string, unknown>;
  if (version !== FRECENCY_SCHEMA_VERSION || !Array.isArray(places) || !Array.isArray(inputs)) return emptyFrecency();
  return {
    places: keepStrongest(places.filter(isEntry), MAX_FRECENCY_PLACES, now, PLACE_HALF_LIFE_MS),
    inputs: keepStrongest(inputs.filter(isInput), MAX_FRECENCY_INPUTS, now, INPUT_HALF_LIFE_MS),
  };
}
