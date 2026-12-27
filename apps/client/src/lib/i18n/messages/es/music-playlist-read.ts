/** Texts about the links that the browser reads, which only desktop builds do. */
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
  hidden: "La lectura está en pausa hasta que abras tu navegador y dejes visible la página de Spotify.",
  shortLinkFailed: "No se pudo leer este enlace corto, así que ábrelo en tu navegador y pega la dirección a la que lleva.",
} as const;
