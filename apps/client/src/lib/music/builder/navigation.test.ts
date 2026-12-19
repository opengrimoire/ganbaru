import { describe, expect, it } from "vitest";
import { projectMusicBuilderDestinationItems } from "./navigation";

describe("music builder destination items", () => {
  it("projects all destinations with playlist details activating Playlists", () => {
    const items = projectMusicBuilderDestinationItems({ kind: "playlist", playlistId: "focus" }, 12);
    expect(items.map((item) => item.kind)).toEqual([
      "review", "playlists", "sources", "soundscapes",
    ]);
    expect(items.find((item) => item.active)?.kind).toBe("playlists");
    expect(items.map((item) => item.shortcut)).toEqual(["Alt + 1", "Alt + 2", "Alt + 3", "Alt + 4"]);
  });

  it("shows a badge only when Review has pending tracks", () => {
    const items = projectMusicBuilderDestinationItems({ kind: "sources" }, 0);
    expect(items.find((item) => item.kind === "review")?.badge).toBeNull();
    expect(items.every((item) => item.badge === null)).toBe(true);
  });

  it("omits soundscapes when the platform has no soundscape engine", () => {
    const items = projectMusicBuilderDestinationItems({ kind: "playlists" }, 0, false);

    expect(items.map((item) => item.kind)).toEqual(["review", "playlists", "sources"]);
  });
});
