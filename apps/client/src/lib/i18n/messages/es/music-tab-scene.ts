/** Texts of the scene that turns on music in the browser extension, which only desktop builds show. */
export const musicTabScene = {
  question: (name: string) => `"${name}" ha solicitado permisos adicionales`,
  noSession: "Sin sesión",
  focus: "Enfoque",
  deny: "Denegar",
  allow: "Permitir",
  youtube: {
    description:
      "Una animación corta de un navegador, donde se abre el menú de extensiones, se elige Ganbaru, se activa Música de YouTube en su ventana y se permite el acceso a YouTube que el navegador solicita.",
    permission: "Leer y modificar tus datos en www.youtube.com",
  },
  spotify: {
    description:
      "Una animación corta de un navegador, donde se abre el menú de extensiones, se elige Ganbaru, se activa Música de Spotify en su ventana y se permite el acceso a Spotify que el navegador solicita.",
    permission: "Leer y modificar tus datos en open.spotify.com",
  },
} as const;
