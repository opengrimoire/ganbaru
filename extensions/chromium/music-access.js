/** Site access that each music service needs. The user turns each one on in the popup. */
export const YOUTUBE_ACCESS = { origins: ["https://www.youtube.com/*"] };
export const SPOTIFY_ACCESS = { origins: ["https://open.spotify.com/*"] };

/**
 * Adds to a message for the native host which music services are allowed. Every message carries
 * them, because the app keeps only the newest one.
 *
 * @param {typeof chrome.permissions} permissions Permissions API of the browser.
 * @param {Record<string, unknown>} message Message for the native host.
 * @returns {Promise<Record<string, unknown>>} The message to send.
 */
export async function withMusicAccess(permissions, message) {
  const [youtubeAccess, spotifyAccess] = await Promise.all([
    permissions.contains(YOUTUBE_ACCESS),
    permissions.contains(SPOTIFY_ACCESS),
  ]);
  return { ...message, youtubeAccess, spotifyAccess };
}
