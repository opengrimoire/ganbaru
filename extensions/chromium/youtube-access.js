/** The site access that playback needs. The user turns it on in the popup. */
export const YOUTUBE_ACCESS = { origins: ["https://www.youtube.com/*"] };

/**
 * Adds to a message for the native host whether YouTube is allowed. Every message carries it,
 * because the app keeps only the newest one.
 *
 * @param {typeof chrome.permissions} permissions Permissions API of the browser.
 * @param {Record<string, unknown>} message Message for the native host.
 * @returns {Promise<Record<string, unknown>>} The message to send.
 */
export async function withYouTubeAccess(permissions, message) {
  return { ...message, youtubeAccess: await permissions.contains(YOUTUBE_ACCESS) };
}
