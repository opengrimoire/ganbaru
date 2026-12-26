/** Texts that follow how the browser reads a playlist, which only desktop builds do. */
export const musicPlaylistRead = {
  explanation: "Ganbaru opens the playlist in your browser for a few seconds to read its songs, then closes it by itself.",
  sceneDescription:
    "A short animation of a browser, where the playlist opens in a new tab, its songs are read while the page scrolls, the tab closes, and the songs appear in Ganbaru.",
  connecting: "Waiting for a browser with the Ganbaru extension…",
  opening: "Opening the playlist…",
  reading: (read: number, total: number | null) =>
    total === null ? `${read} ${read === 1 ? "song" : "songs"} read` : `${read} of ${total} ${total === 1 ? "song" : "songs"} read`,
  hidden: "Keep the Spotify page in view to go on.",
} as const;
