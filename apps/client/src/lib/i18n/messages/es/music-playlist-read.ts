/** Texts that follow how the browser reads a playlist, which only desktop builds do. */
export const musicPlaylistRead = {
  explanation: "Para ver qué canciones tiene una playlist, Ganbaru la abre en tu navegador durante unos segundos y luego la cierra solo.",
  sceneDescription:
    "Una animación corta de un navegador, donde la playlist se abre en una pestaña nueva, su lista de canciones se desplaza hasta el final y la pestaña se cierra.",
  connecting: "Esperando un navegador con la extensión de Ganbaru…",
  opening: "Abriendo la playlist…",
  reading: (read: number, total: number | null) =>
    total === null
      ? `${read} ${read === 1 ? "canción leída" : "canciones leídas"}`
      : `${read} de ${total} ${total === 1 ? "canción leída" : "canciones leídas"}`,
  hidden: "Mantén la página de Spotify a la vista para continuar.",
} as const;
