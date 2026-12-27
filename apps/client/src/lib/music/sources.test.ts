import { describe, expect, it } from "vitest";
import {
  parseMusicSourceInput,
  parseTimestampMs,
  youtubeVideoIdFromIdentity,
  spotifyTrackIdFromIdentity,
  spotifyTrackSourceFromId,
  youtubeVideoSourceFromId,
} from "./sources";

describe("parseMusicSourceInput", () => {
  it("parses YouTube watch links with timestamps", () => {
    const result = parseMusicSourceInput("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=1m20s");

    expect(result.error).toBeNull();
    expect(result.source).toMatchObject({
      kind: "youtube-video",
      videoId: "dQw4w9WgXcQ",
      identity: "youtube:video:dQw4w9WgXcQ",
      startMs: 80_000,
    });
  });

  it("parses YouTube Music playlist links", () => {
    const result = parseMusicSourceInput("https://music.youtube.com/playlist?list=PL1234567890");

    expect(result.error).toBeNull();
    expect(result.source).toMatchObject({
      kind: "youtube-playlist",
      playlistId: "PL1234567890",
      identity: "youtube:playlist:PL1234567890",
    });
  });

  it("prefers playlist identity when watch links include a list", () => {
    const result = parseMusicSourceInput("https://music.youtube.com/watch?v=abcDEF_1234&list=PLabcdef");

    expect(result.error).toBeNull();
    expect(result.source).toMatchObject({
      kind: "youtube-playlist",
      videoId: "abcDEF_1234",
      playlistId: "PLabcdef",
      identity: "youtube:playlist:PLabcdef:video:abcDEF_1234",
    });
  });

  it("parses YouTube Music song links", () => {
    const result = parseMusicSourceInput("https://music.youtube.com/watch?v=abcDEF_1234&si=shareToken");

    expect(result.error).toBeNull();
    expect(result.source).toMatchObject({ kind: "youtube-video", identity: "youtube:video:abcDEF_1234" });
  });

  it.each(["RDAMVMabcDEF_1234", "RDMMabcDEF_1234", "RDabcDEF_1234", "RDEMabcdef"])("takes only the song of a link to the automatic list %s", (list) => {
    const result = parseMusicSourceInput(`https://music.youtube.com/watch?v=abcDEF_1234&list=${list}`);

    expect(result.error).toBeNull();
    expect(result.source).toMatchObject({ kind: "youtube-video", identity: "youtube:video:abcDEF_1234" });
  });

  it.each(["RDCLAK5uy_abcdef", "OLAK5uy_abcdef"])("keeps the YouTube Music list %s when the link also names a song", (list) => {
    const result = parseMusicSourceInput(`https://music.youtube.com/watch?v=abcDEF_1234&list=${list}`);

    expect(result.source).toMatchObject({ kind: "youtube-playlist", playlistId: list });
  });

  it("parses YouTube playlist links without a starting video", () => {
    const result = parseMusicSourceInput("https://www.youtube.com/playlist?list=PLabcdef12345");

    expect(result.error).toBeNull();
    expect(result.source).toMatchObject({
      kind: "youtube-playlist",
      videoId: null,
      playlistId: "PLabcdef12345",
      identity: "youtube:playlist:PLabcdef12345",
    });
  });

  it("parses short youtu.be links", () => {
    const result = parseMusicSourceInput("https://youtu.be/dQw4w9WgXcQ?start=42");

    expect(result.error).toBeNull();
    expect(result.source).toMatchObject({
      kind: "youtube-video",
      videoId: "dQw4w9WgXcQ",
      startMs: 42_000,
    });
  });

  it("parses mobile YouTube links", () => {
    const result = parseMusicSourceInput("https://m.youtube.com/watch?v=dQw4w9WgXcQ");
    expect(result.error).toBeNull();
    expect(result.source).toMatchObject({ kind: "youtube-video", videoId: "dQw4w9WgXcQ" });
  });

  it("rejects malformed YouTube identities", () => {
    const result = parseMusicSourceInput("https://www.youtube.com/watch?v=bad!");
    expect(result.source).toBeNull();
    expect(result.error).toBe("invalid-youtube-video");
  });

  it("parses local absolute paths", () => {
    const result = parseMusicSourceInput("/home/person/Music/focus.flac");

    expect(result.error).toBeNull();
    expect(result.source).toMatchObject({
      kind: "local-file",
      path: "/home/person/Music/focus.flac",
      identity: "local:/home/person/Music/focus.flac",
      title: "focus",
    });
  });

  it.each([
    "https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC?si=abc",
    "https://open.spotify.com/intl-es/track/4uLU6hMCjMI75M1A2tKUQC",
    "spotify:track:4uLU6hMCjMI75M1A2tKUQC",
  ])("reads the Spotify song of %s", (input) => {
    expect(parseMusicSourceInput(input)).toEqual({
      source: { ...spotifyTrackSourceFromId("4uLU6hMCjMI75M1A2tKUQC"), originalInput: input },
      error: null,
    });
  });

  it.each([
    "https://open.spotify.com/playlist/5kQz7WmVb2TnRx9LpGc3Yd?si=abc",
    "https://open.spotify.com/user/someone/playlist/5kQz7WmVb2TnRx9LpGc3Yd",
    "spotify:playlist:5kQz7WmVb2TnRx9LpGc3Yd",
  ])("reads the Spotify playlist of %s", (input) => {
    expect(parseMusicSourceInput(input).source).toMatchObject({ kind: "spotify-playlist", playlistId: "5kQz7WmVb2TnRx9LpGc3Yd" });
  });

  it.each(["https://spotify.link/hRkBrwub9xb", "https://spotify.link/hRkBrwub9xb/?_p=abc"])("keeps the code of the short link %s", (input) => {
    expect(parseMusicSourceInput(input)).toEqual({
      source: { kind: "spotify-short-link", originalInput: input, code: "hRkBrwub9xb" },
      error: null,
    });
  });

  it.each([
    "https://open.spotify.com/album/4uLU6hMCjMI75M1A2tKUQC",
    "https://open.spotify.com/track/short",
    "https://open.spotify.com/",
    "https://spotify.link/",
    "https://spotify.link/some/path",
    "spotify:artist:4uLU6hMCjMI75M1A2tKUQC",
  ])("explains that %s is neither a song nor a playlist", (input) => {
    expect(parseMusicSourceInput(input)).toEqual({ source: null, error: "unsupported-spotify-link" });
  });

  it("rejects unsupported remote URLs", () => {
    const result = parseMusicSourceInput("https://example.com/file.mp3");

    expect(result.source).toBeNull();
    expect(result.error).toBe("unsupported");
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

describe("parseTimestampMs", () => {
  it("parses seconds, token, and colon forms", () => {
    expect(parseTimestampMs("90")).toBe(90_000);
    expect(parseTimestampMs("1h2m3s")).toBe(3_723_000);
    expect(parseTimestampMs("02:03")).toBe(123_000);
    expect(parseTimestampMs("01:02:03")).toBe(3_723_000);
  });

  it("returns null for invalid timestamp text", () => {
    expect(parseTimestampMs("soon")).toBeNull();
    expect(parseTimestampMs("1x2m")).toBeNull();
  });
});
