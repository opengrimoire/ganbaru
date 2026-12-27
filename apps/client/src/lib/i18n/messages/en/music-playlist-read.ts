/** Texts about the links that the browser reads, which only desktop builds do. */
export const musicPlaylistRead = {
  explanation: "To see which songs a playlist has, Ganbaru opens it in your browser for a few seconds, then closes it by itself.",
  sceneDescription:
    "A short animation of a browser, where the playlist opens in a new tab, its list of songs scrolls to the end, and the tab closes.",
  connecting: "Waiting for a browser with the Ganbaru extension…",
  opening: "Opening the playlist…",
  reading: (read: number, total: number | null) =>
    total === null ? `${read} ${read === 1 ? "song" : "songs"} read` : `${read} of ${total} ${total === 1 ? "song" : "songs"} read`,
  hidden: "Reading is paused until you open your browser and leave the Spotify page visible.",
  shortLinkFailed: "This short link could not be read, so open it in your browser and paste the address it leads to.",
} as const;
