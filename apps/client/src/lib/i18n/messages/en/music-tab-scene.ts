/** Texts of the scene that turns on music in the browser extension, which only desktop builds show. */
export const musicTabScene = {
  question: (name: string) => `"${name}" has requested additional permissions`,
  noSession: "No session",
  focus: "Focus",
  deny: "Deny",
  allow: "Allow",
  youtube: {
    description:
      "A short animation of a browser, where the extensions menu is opened, Ganbaru is chosen in it, YouTube music is turned on in its popup, and the access to YouTube that the browser asks for is allowed.",
    permission: "Read and change your data on www.youtube.com",
  },
  spotify: {
    description:
      "A short animation of a browser, where the extensions menu is opened, Ganbaru is chosen in it, Spotify music is turned on in its popup, and the access to Spotify that the browser asks for is allowed.",
    permission: "Read and change your data on open.spotify.com",
  },
} as const;
