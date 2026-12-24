import { describe, expect, it } from "vitest";
import {
  FRECENCY_SCHEMA_VERSION,
  MAX_FRECENCY_PLACES,
  PLACE_HALF_LIFE_MS,
  decayed,
  emptyFrecency,
  forgetPlace,
  inputBoosts,
  normalizeInput,
  parseFrecency,
  placeWeights,
  recentPlaceKeys,
  recordUse,
  serializeFrecency,
} from "./frecency";

const NOW = 1_800_000_000_000;

describe("search tab frecency", () => {
  it("halves a score every half-life and never grows it for future timestamps", () => {
    expect(decayed(8, NOW, NOW + 2 * PLACE_HALF_LIFE_MS, PLACE_HALF_LIFE_MS)).toBeCloseTo(2);
    expect(decayed(8, NOW + 1_000, NOW, PLACE_HALF_LIFE_MS)).toBe(8);
  });

  it("ranks a place opened often above one opened once more recently", () => {
    let state = emptyFrecency();
    for (let day = 0; day < 5; day += 1) state = recordUse(state, "page:daily", NOW + day * 86_400_000);
    state = recordUse(state, "page:once", NOW + 6 * 86_400_000);
    expect(placeWeights(state, NOW + 6 * 86_400_000).map((entry) => entry.key)).toEqual(["page:daily", "page:once"]);
  });

  it("lists the places picked last, newest first, however often each was picked", () => {
    let state = recordUse(emptyFrecency(), "page:often", NOW);
    state = recordUse(state, "page:often", NOW + 1_000);
    state = recordUse(state, "page:b", NOW + 2_000);
    state = recordUse(state, "page:c", NOW + 3_000);
    expect(recentPlaceKeys(state)).toEqual(["page:c", "page:b", "page:often"]);
    expect(recentPlaceKeys(recordUse(state, "page:often", NOW + 4_000))[0]).toBe("page:often");
  });

  it("lets an old place fade below a fresh one", () => {
    let state = recordUse(emptyFrecency(), "page:old", NOW);
    state = recordUse(state, "page:old", NOW);
    state = recordUse(state, "page:new", NOW + 3 * PLACE_HALF_LIFE_MS);
    expect(placeWeights(state, NOW + 3 * PLACE_HALF_LIFE_MS)[0]?.key).toBe("page:new");
  });

  it("boosts what was picked for any longer text that starts with what is typed", () => {
    let state = recordUse(emptyFrecency(), "page:plan", NOW, "  Plán  Q3 ");
    state = recordUse(state, "project:plants", NOW, "plants");
    expect(inputBoosts(state, "PLA", NOW).map((entry) => entry.key).sort()).toEqual(["page:plan", "project:plants"]);
    expect(inputBoosts(state, "plan q", NOW).map((entry) => entry.key)).toEqual(["page:plan"]);
    expect(inputBoosts(state, "plans", NOW)).toEqual([]);
    expect(inputBoosts(state, "   ", NOW)).toEqual([]);
  });

  it("normalizes case, accents, and spacing", () => {
    expect(normalizeInput("  Café   Ñandú ")).toBe("cafe nandu");
  });

  it("keeps the strongest places within the bound", () => {
    let state = emptyFrecency();
    state = recordUse(state, "page:keep", NOW);
    state = recordUse(state, "page:keep", NOW);
    for (let index = 0; index < MAX_FRECENCY_PLACES + 20; index += 1) {
      state = recordUse(state, `page:${index}`, NOW - PLACE_HALF_LIFE_MS);
    }
    expect(state.places.length).toBe(MAX_FRECENCY_PLACES);
    expect(state.places.some((entry) => entry.key === "page:keep")).toBe(true);
  });

  it("forgets a place and its typed text", () => {
    const state = forgetPlace(recordUse(emptyFrecency(), "page:a", NOW, "a"), "page:a");
    expect(state).toEqual(emptyFrecency());
  });

  it("round-trips and drops stores of another version or shape", () => {
    const state = recordUse(emptyFrecency(), "page:a", NOW, "alpha");
    expect(parseFrecency(serializeFrecency(state), NOW)).toEqual(state);
    expect(parseFrecency(JSON.stringify({ version: FRECENCY_SCHEMA_VERSION + 1, places: [], inputs: [] }), NOW))
      .toEqual(emptyFrecency());
    expect(parseFrecency("not json", NOW)).toEqual(emptyFrecency());
    const tampered = JSON.stringify({
      version: FRECENCY_SCHEMA_VERSION,
      places: [{ key: "page:a", score: Number.MAX_VALUE, at: NOW }, { key: "", score: 1, at: NOW }, { key: 3 }],
      inputs: [{ key: "page:a", score: 1, at: NOW, input: "" }],
    });
    const parsed = parseFrecency(tampered, NOW);
    expect(parsed.places.map((entry) => entry.key)).toEqual(["page:a"]);
    expect(parsed.inputs).toEqual([]);
  });
});
