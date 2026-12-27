const SPOTIFY_ORIGIN = "https://open.spotify.com";
const SPOTIFY_ID = /^[A-Za-z0-9]{22}$/;
/** Spotify may put the language in front of the path, as in `/intl-es/track/`. */
const ITEM_PATH = /^(?:\/intl-[a-z-]+)?\/(track|playlist)\/([A-Za-z0-9]{22})\/?$/i;

/**
 * @param {unknown} value Candidate song or playlist ID.
 * @returns {value is string} Whether the value is a Spotify ID.
 */
export function isSpotifyId(value) {
  return typeof value === "string" && SPOTIFY_ID.test(value);
}

/**
 * @param {string} trackId Spotify song ID.
 * @returns {string} The song page URL.
 */
export function trackUrl(trackId) {
  return `${SPOTIFY_ORIGIN}/track/${trackId}`;
}

/**
 * @param {string} playlistId Spotify playlist ID.
 * @returns {string} The playlist page URL.
 */
export function spotifyPlaylistUrl(playlistId) {
  return `${SPOTIFY_ORIGIN}/playlist/${playlistId}`;
}

/**
 * Reads the song ID of a song page on the exact Spotify origin.
 *
 * @param {unknown} url Page URL.
 * @returns {string | null} The song ID, or null for any other page.
 */
export function trackIdFromUrl(url) {
  return itemId(url, "track");
}

/**
 * Reads the playlist ID of a playlist page on the exact Spotify origin.
 *
 * @param {unknown} url Page URL.
 * @returns {string | null} The playlist ID, or null for any other page.
 */
export function spotifyPlaylistIdFromUrl(url) {
  return itemId(url, "playlist");
}

/**
 * @param {unknown} url Page URL.
 * @returns {boolean} Whether the page is on the exact Spotify origin.
 */
export function isSpotifyPage(url) {
  return spotifyUrl(url) !== null;
}

function itemId(url, kind) {
  const match = spotifyUrl(url)?.pathname.match(ITEM_PATH);
  return match?.[1].toLowerCase() === kind ? match[2] : null;
}

function spotifyUrl(url) {
  if (typeof url !== "string") return null;
  try {
    const parsed = new URL(url);
    return parsed.origin === SPOTIFY_ORIGIN ? parsed : null;
  } catch {
    return null;
  }
}
