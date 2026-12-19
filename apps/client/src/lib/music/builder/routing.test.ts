import { describe, expect, it } from "vitest";
import {
  backMusicBuilderRoute,
  initialMusicBuilderRoute,
  musicBuilderDestinationForShortcut,
  musicBuilderDestinationShortcut,
  pushMusicBuilderRoute,
  repairMusicBuilderHistory,
} from "./routing";

const context = {
  playlistIds: new Set(["focus"]),
  itemIds: new Set(["track-1"]),
};

describe("music builder routing", () => {
  const key = (key: string, modifiers: Partial<{ altKey: boolean; ctrlKey: boolean; shiftKey: boolean }> = {}) => ({
    key,
    code: /^[0-9]$/u.test(key) ? `Digit${key}` : key,
    isComposing: false,
    altKey: false,
    ctrlKey: false,
    metaKey: false,
    shiftKey: false,
    ...modifiers,
  });

  it("opens the views with Alt and their number, as workspace tabs do", () => {
    const current = { kind: "review" } as const;
    expect(["1", "2", "3", "4"].map((digit) => musicBuilderDestinationForShortcut(key(digit, { altKey: true }), current))).toEqual([
      { kind: "review" },
      { kind: "playlists" },
      { kind: "sources" },
      { kind: "soundscapes" },
    ]);
    expect(musicBuilderDestinationForShortcut(key("9", { altKey: true }), current, false)).toEqual({ kind: "sources" });
    expect(musicBuilderDestinationForShortcut(key("4", { altKey: true }), current, false)).toBeNull();
    expect(musicBuilderDestinationForShortcut(key("1"), current)).toBeNull();
    expect(musicBuilderDestinationForShortcut(key("1", { altKey: true, shiftKey: true }), current)).toBeNull();
    expect(musicBuilderDestinationShortcut("playlist")).toBe("Alt + 2");
    expect(musicBuilderDestinationShortcut("soundscapes")).toBe("Alt + 4");
  });

  it("steps through the views with Ctrl + Tab and Ctrl + Shift + Tab, wrapping at either end", () => {
    expect(musicBuilderDestinationForShortcut(key("Tab", { ctrlKey: true }), { kind: "playlist", playlistId: "focus" })).toEqual({ kind: "sources" });
    expect(musicBuilderDestinationForShortcut(key("Tab", { ctrlKey: true }), { kind: "soundscapes" })).toEqual({ kind: "review" });
    expect(musicBuilderDestinationForShortcut(key("Tab", { ctrlKey: true }), { kind: "sources" }, false)).toEqual({ kind: "review" });
    expect(musicBuilderDestinationForShortcut(key("Tab", { ctrlKey: true, shiftKey: true }), { kind: "review" })).toEqual({ kind: "soundscapes" });
    expect(musicBuilderDestinationForShortcut(key("Tab"), { kind: "review" })).toBeNull();
  });

  it("opens Review first only when work is waiting", () => {
    expect(initialMusicBuilderRoute(3, { kind: "sources" }, context).current.destination.kind).toBe("sources");
    expect(initialMusicBuilderRoute(3, null, context).current.destination.kind).toBe("review");
    expect(initialMusicBuilderRoute(0, null, context).current.destination.kind).toBe("playlists");
  });

  it("supports deep inspector routes and browser-like Back", () => {
    let history = initialMusicBuilderRoute(0, null, context);
    history = pushMusicBuilderRoute(history, {
      destination: { kind: "playlist", playlistId: "focus" },
      inspectorItemId: "track-1",
    }, context);
    expect(history.current.inspectorItemId).toBe("track-1");
    const back = backMusicBuilderRoute(history, context);
    expect(back?.current.destination.kind).toBe("playlists");
    expect(backMusicBuilderRoute(back!, context)).toBeNull();
  });

  it("repairs deleted playlists and items without corrupting history", () => {
    let history = initialMusicBuilderRoute(0, null, context);
    history = pushMusicBuilderRoute(history, {
      destination: { kind: "playlist", playlistId: "focus" },
      inspectorItemId: "track-1",
    }, context);
    const repaired = repairMusicBuilderHistory(history, {
      playlistIds: new Set(),
      itemIds: new Set(),
    });
    expect(repaired.current).toEqual({ destination: { kind: "playlists" }, inspectorItemId: null });
  });
});
