import { describe, expect, it } from "vitest";
import {
  localFileSourceFromPath,
  parseMusicLinkReading,
  youtubeVideoIdFromIdentity,
  spotifyTrackIdFromIdentity,
  spotifyTrackSourceFromId,
  youtubeVideoSourceFromId,
} from "./sources";

describe("parseMusicLinkReading", () => {
  it("names the source of every kind of link", () => {
    const input = " https://youtu.be/abcDEF_1234?t=5 ";
    const originalInput = input.trim();
    const read = (source: object) => parseMusicLinkReading({ source, error: null }, input).source;

    expect(read({ kind: "youtube-video", videoId: "abcDEF_1234", startMs: 5_000, endMs: null })).toEqual({
      kind: "youtube-video", originalInput, identity: "youtube:video:abcDEF_1234", title: "abcDEF_1234",
      videoId: "abcDEF_1234", startMs: 5_000, endMs: null,
    });
    expect(read({ kind: "youtube-playlist", playlistId: "PLabcdef", videoId: "abcDEF_1234", startMs: null, endMs: 9 })).toEqual({
      kind: "youtube-playlist", originalInput, identity: "youtube:playlist:PLabcdef:video:abcDEF_1234", title: "PLabcdef",
      playlistId: "PLabcdef", videoId: "abcDEF_1234", startMs: null, endMs: 9,
    });
    expect(read({ kind: "youtube-playlist", playlistId: "PLabcdef", videoId: null, startMs: null, endMs: null }))
      .toMatchObject({ identity: "youtube:playlist:PLabcdef", videoId: null });
    expect(read({ kind: "spotify-track", trackId: "4uLU6hMCjMI75M1A2tKUQC" }))
      .toEqual({ ...spotifyTrackSourceFromId("4uLU6hMCjMI75M1A2tKUQC"), originalInput });
    expect(read({ kind: "spotify-playlist", playlistId: "5kQz7WmVb2TnRx9LpGc3Yd" }))
      .toMatchObject({ kind: "spotify-playlist", identity: "spotify-playlist:5kQz7WmVb2TnRx9LpGc3Yd", originalInput });
    expect(read({ kind: "spotify-short-link", code: "hRkBrwub9xb" }))
      .toEqual({ kind: "spotify-short-link", originalInput, code: "hRkBrwub9xb" });
  });

  it("keeps the reason of a link that leads to nothing", () => {
    expect(parseMusicLinkReading({ source: null, error: "missing-youtube-id" }, "https://youtube.com/"))
      .toEqual({ source: null, error: "missing-youtube-id" });
  });

  it.each([
    null,
    "youtube-video",
    {},
    { source: null, error: null },
    { source: null, error: "toString" },
    { source: { kind: "local-file", path: "/a.flac" }, error: null },
    { source: { kind: "youtube-video", startMs: null, endMs: null }, error: null },
    { source: { kind: "youtube-video", videoId: "abcDEF_1234", startMs: -1, endMs: null }, error: null },
    { source: { kind: "spotify-track", trackId: 4 }, error: null },
  ])("refuses the malformed answer %j", (answer) => {
    expect(() => parseMusicLinkReading(answer, "link")).toThrow("Invalid music link response");
  });
});

describe("localFileSourceFromPath", () => {
  it("names a file after its path", () => {
    expect(localFileSourceFromPath("/home/person/Music/focus.flac")).toMatchObject({
      kind: "local-file",
      path: "/home/person/Music/focus.flac",
      identity: "local:/home/person/Music/focus.flac",
      title: "focus",
    });
  });
});

describe("youtubeVideoIdFromIdentity", () => {
  it("extracts standalone video IDs without treating playlists or malformed identities as videos", () => {
    expect(youtubeVideoIdFromIdentity("youtube:video:dQw4w9WgXcQ")).toBe("dQw4w9WgXcQ");
    expect(youtubeVideoIdFromIdentity("youtube:playlist:PLabcdef:item:0:video:dQw4w9WgXcQ")).toBeNull();
    expect(youtubeVideoIdFromIdentity("youtube:video:bad!")).toBeNull();
  });
});

describe("spotifyTrackIdFromIdentity", () => {
  it("reads only well-formed track identities", () => {
    expect(spotifyTrackIdFromIdentity("spotify-track:4uLU6hMCjMI75M1A2tKUQC")).toBe("4uLU6hMCjMI75M1A2tKUQC");
    expect(spotifyTrackIdFromIdentity("spotify-track:short")).toBeNull();
    expect(spotifyTrackIdFromIdentity("youtube:video:dQw4w9WgXcQ")).toBeNull();
  });
});

describe("youtubeVideoSourceFromId", () => {
  it("uses the standalone library identity and keeps the played part", () => {
    expect(youtubeVideoSourceFromId("abcDEF_1234", {
      startMs: 10_000,
    })).toMatchObject({
      kind: "youtube-video",
      videoId: "abcDEF_1234",
      identity: "youtube:video:abcDEF_1234",
      startMs: 10_000,
    });
  });
});
