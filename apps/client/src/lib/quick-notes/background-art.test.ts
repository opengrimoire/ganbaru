import { describe, expect, it } from "vitest";
import {
  QUICK_NOTE_BACKGROUND_ART,
  QUICK_NOTE_BACKGROUND_MAX_DEPTH,
  QUICK_NOTE_BACKGROUND_MAX_SHAPE_OPACITY,
  QUICK_NOTE_BACKGROUND_VIEW,
} from "./background-art";
import { QUICK_NOTE_BACKGROUNDS } from "./types";

const PATH_DATA = /^[MLHVCSQTAZmlhvcsqtaz0-9 .,-]+$/;

describe("QUICK_NOTE_BACKGROUND_ART", () => {
  it("has one scene for every design a note may store", () => {
    expect(Object.keys(QUICK_NOTE_BACKGROUND_ART).sort()).toEqual([...QUICK_NOTE_BACKGROUNDS].sort());
    for (const design of QUICK_NOTE_BACKGROUNDS) {
      expect(QUICK_NOTE_BACKGROUND_ART[design].shapes.length, design).toBeGreaterThan(0);
    }
  });

  it("draws every shape with well-formed path data", () => {
    for (const design of QUICK_NOTE_BACKGROUNDS) {
      for (const shape of QUICK_NOTE_BACKGROUND_ART[design].shapes) {
        expect(shape.d, design).toMatch(/^M/);
        expect(shape.d, design).toMatch(PATH_DATA);
        if (shape.stroke !== undefined) expect(shape.stroke, design).toBeGreaterThan(0);
      }
    }
  });

  it("keeps every shape faint enough to sit under text", () => {
    for (const design of QUICK_NOTE_BACKGROUNDS) {
      for (const shape of QUICK_NOTE_BACKGROUND_ART[design].shapes) {
        expect(shape.opacity, design).toBeGreaterThan(0);
        expect(shape.opacity, design).toBeLessThanOrEqual(QUICK_NOTE_BACKGROUND_MAX_SHAPE_OPACITY);
      }
    }
  });

  it("never stacks more ink than the depth the text contrast is checked against", () => {
    for (const design of QUICK_NOTE_BACKGROUNDS) {
      const uncovered = QUICK_NOTE_BACKGROUND_ART[design].shapes
        .reduce((share, shape) => share * (1 - shape.opacity), 1);
      expect(1 - uncovered, design).toBeLessThanOrEqual(QUICK_NOTE_BACKGROUND_MAX_DEPTH);
    }
  });

  it("shows picker tiles a square inside the scene", () => {
    for (const design of QUICK_NOTE_BACKGROUNDS) {
      const { focus } = QUICK_NOTE_BACKGROUND_ART[design];
      expect(focus.size, design).toBeGreaterThan(0);
      expect(focus.x, design).toBeGreaterThanOrEqual(0);
      expect(focus.y, design).toBeGreaterThanOrEqual(0);
      expect(focus.x + focus.size, design).toBeLessThanOrEqual(QUICK_NOTE_BACKGROUND_VIEW.width);
      expect(focus.y + focus.size, design).toBeLessThanOrEqual(QUICK_NOTE_BACKGROUND_VIEW.height);
    }
  });
});
