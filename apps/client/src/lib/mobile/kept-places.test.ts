import { describe, expect, it } from "vitest";
import { isMobileKeptPlace, MOBILE_KEPT_PLACE_LIMIT, nextMobilePlaces, type MobilePlaceEntry } from "./kept-places";

const calendar: MobilePlaceEntry = { place: "calendar", inProject: false };
const projects: MobilePlaceEntry = { place: "projects", inProject: false };
const notes: MobilePlaceEntry = { place: "notes", inProject: true };
const chat: MobilePlaceEntry = { place: "chat", inProject: true };

describe("nextMobilePlaces", () => {
  it("puts the shown place first and keeps the ones left, most recent first", () => {
    let mounted = nextMobilePlaces([], calendar, 3);
    mounted = nextMobilePlaces(mounted, projects, 3);
    mounted = nextMobilePlaces(mounted, notes, 3);
    expect(mounted).toEqual([notes, projects, calendar]);
  });

  it("keeps one instance per place, with the props it is shown with now", () => {
    const mounted = nextMobilePlaces([projects, notes, calendar], { place: "notes", inProject: false }, 3);
    expect(mounted).toEqual([{ place: "notes", inProject: false }, projects, calendar]);
  });

  it("drops the least recently shown place past the limit", () => {
    expect(nextMobilePlaces([notes, projects, calendar], chat, 2)).toEqual([chat, notes, projects]);
  });

  it("keeps every place mounted but hidden when none is shown", () => {
    expect(nextMobilePlaces([projects, calendar], null, 3)).toEqual([projects, calendar]);
    expect(nextMobilePlaces([projects, calendar], null, 1)).toEqual([projects]);
  });

  it("keeps the first listed instance of a place listed twice", () => {
    const restored = [projects, calendar, { place: "projects", inProject: true } as const, notes];
    expect(nextMobilePlaces(restored, chat, 3)).toEqual([chat, projects, calendar, notes]);
  });

  it("keeps nothing hidden for a zero or negative limit", () => {
    expect(nextMobilePlaces([projects, calendar], notes, 0)).toEqual([notes]);
    expect(nextMobilePlaces([projects, calendar], null, -1)).toEqual([]);
  });

  it("keeps every other bottom bar place by default", () => {
    let mounted: MobilePlaceEntry[] = [];
    for (const entry of [calendar, projects, notes, chat, calendar]) {
      mounted = nextMobilePlaces(mounted, entry, MOBILE_KEPT_PLACE_LIMIT);
    }
    expect(mounted.map((entry) => entry.place)).toEqual(["calendar", "chat", "notes", "projects"]);
  });
});

describe("isMobileKeptPlace", () => {
  it("names only the bottom bar places", () => {
    expect(["calendar", "projects", "notes", "chat"].every(isMobileKeptPlace)).toBe(true);
    expect(isMobileKeptPlace("settings")).toBe(false);
    expect(isMobileKeptPlace("music")).toBe(false);
  });
});
