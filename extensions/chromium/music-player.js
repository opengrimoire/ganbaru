import { createSpotifyPlayer } from "./spotify-player.js";
import { createYouTubePlayer } from "./youtube-player.js";

const PROTOCOL_VERSION = 2;

/**
 * Runs the browser music of the Ganbaru app. The app sends commands over one native messaging
 * port, and each names the service whose tab it is for.
 *
 * @param {{ browser: typeof chrome, hostName: string, setTimer?: typeof setTimeout, clearTimer?: typeof clearTimeout, random?: () => number }} options
 *   Browser API and native host name.
 */
export function createMusicPlayer({
  browser,
  hostName,
  setTimer = (callback, delay) => setTimeout(callback, delay),
  clearTimer = (timer) => clearTimeout(timer),
  random = Math.random,
}) {
  /** @type {{ kind: "closed" } | { kind: "connecting" | "open", port: chrome.runtime.Port }} */
  let connection = { kind: "closed" };

  function sender(service) {
    return (message) => {
      if (connection.kind === "open") connection.port.postMessage({ service, ...message });
    };
  }

  const players = new Map([
    ["youtube", createYouTubePlayer({ browser, send: sender("youtube"), setTimer, clearTimer })],
    ["spotify", createSpotifyPlayer({ browser, send: sender("spotify"), setTimer, random })],
  ]);

  function closeConnection() {
    connection = { kind: "closed" };
    for (const player of players.values()) player.appClosed();
  }

  return {
    /** Connects to the app when it asks for a player. Safe to call on every state poll. */
    connect() {
      if (connection.kind !== "closed") return;
      const port = browser.runtime.connectNative(hostName);
      connection = { kind: "connecting", port };
      port.onMessage.addListener((message) => {
        if (connection.kind === "closed" || connection.port !== port) return;
        if (connection.kind === "connecting") {
          if (message?.type === "welcome") connection = { kind: "open", port };
          return;
        }
        if (message && typeof message === "object") players.get(message.service)?.handleCommand(message);
      });
      port.onDisconnect.addListener(() => {
        void browser.runtime.lastError;
        if (connection.kind !== "closed" && connection.port === port) closeConnection();
      });
      port.postMessage({
        type: "player_connect",
        protocol: PROTOCOL_VERSION,
        extensionVersion: browser.runtime.getManifest().version,
      });
    },

    /**
     * Returns whether a page is music that the app plays, so the blocker leaves it alone. Only a
     * managed tab on its own song, and pages open for reading names, qualify.
     *
     * @param {number} tabId Tab that shows the page.
     * @param {string} url Page URL.
     * @returns {boolean} Whether the page belongs to the player.
     */
    ownsPage(tabId, url) {
      if (connection.kind !== "open") return false;
      return [...players.values()].some((player) => player.ownsPage(tabId, url));
    },
  };
}
