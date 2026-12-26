/** Texts that follow how the browser reads a playlist, which only desktop builds do. */
export const musicPlaylistRead = {
  explanation: "Ganbaru abre la playlist en tu navegador durante unos segundos para leer sus canciones y luego la cierra solo.",
  sceneDescription:
    "Una animación corta de un navegador, donde la playlist se abre en una pestaña nueva, sus canciones se leen mientras la página se desplaza, la pestaña se cierra y las canciones aparecen en Ganbaru.",
  connecting: "Esperando un navegador con la extensión de Ganbaru…",
  opening: "Abriendo la playlist…",
  reading: (read: number, total: number | null) =>
    total === null
      ? `${read} ${read === 1 ? "canción leída" : "canciones leídas"}`
      : `${read} de ${total} ${total === 1 ? "canción leída" : "canciones leídas"}`,
  hidden: "Mantén la página de Spotify a la vista para continuar.",
} as const;
