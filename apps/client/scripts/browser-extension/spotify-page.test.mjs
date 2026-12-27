import { describe, expect, it } from "vitest";

import {
  isSpotifyId,
  isSpotifyPage,
  spotifyPlaylistIdFromUrl,
  spotifyPlaylistUrl,
  trackIdFromUrl,
  trackUrl,
} from "../../../../extensions/chromium/spotify-page.js";

const ID = "6ZFbXIJkuI1dVNWvzJzown";

describe("Spotify addresses", () => {
  it("round-trips songs and playlists", () => {
    expect(trackIdFromUrl(trackUrl(ID))).toBe(ID);
    expect(spotifyPlaylistIdFromUrl(spotifyPlaylistUrl(ID))).toBe(ID);
    expect(trackIdFromUrl(spotifyPlaylistUrl(ID))).toBeNull();
    expect(spotifyPlaylistIdFromUrl(trackUrl(ID))).toBeNull();
  });

  it("reads a song page of another language or with a query", () => {
    expect(trackIdFromUrl(`https://open.spotify.com/intl-es/track/${ID}?si=abc`)).toBe(ID);
  });

  it("refuses other hosts and malformed IDs", () => {
    for (const url of [
      `https://open.spotify.com.example.com/track/${ID}`,
      `http://open.spotify.com/track/${ID}`,
      `https://example.com/?u=https://open.spotify.com/track/${ID}`,
      `https://open.spotify.com/track/${ID}x`,
      "https://open.spotify.com/track/",
      undefined,
    ]) {
      expect(trackIdFromUrl(url), String(url)).toBeNull();
    }
    expect(isSpotifyId(`${ID.slice(1)}/`)).toBe(false);
    expect(isSpotifyPage("https://accounts.spotify.com/login")).toBe(false);
    expect(isSpotifyPage("https://open.spotify.com/")).toBe(true);
  });
});
