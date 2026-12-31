/**
 * Text of the popup and the block page. They keep their own catalog because the browser reads
 * `_locales` only when it loads the manifest, so a running extension would miss new text after an
 * app update.
 *
 * @typedef {object} Messages
 * @property {string} locale Locale for numbers.
 * @property {Record<"focus" | "short_break" | "long_break", string>} phases
 * @property {string} paused
 * @property {Record<"focus" | "short_break" | "long_break", string>} phaseEnded
 * @property {string} noSession
 * @property {string} closedTitle
 * @property {string} closedText
 * @property {string} disconnectedTitle
 * @property {string} disconnectedText
 * @property {string} tryAgain
 * @property {(host: string | null) => string} siteBlocked
 * @property {(host: string | null, category: string) => string} siteBlockedAs Title for a site
 *   of a blocked category.
 * @property {(host: string | null) => string} siteNotAllowed Title in whitelist mode.
 * @property {Record<"day" | "week", (host: string | null, limit: string) => string>}
 *   siteLimitReached Title for the limit named `limit`, or for an unnamed one when it is empty.
 * @property {string} encouragement
 * @property {{
 *   day: (budget: string) => string,
 *   week: (budget: string, weekday: string | null) => string,
 * }} limitReturn Says when the site returns, after the time that the limit allows when `budget`
 *   is not empty. A week returns on the weekday after its last day, when that day is known.
 * @property {Record<string, string>} categories Names of the built-in categories, by id.
 * @property {Record<"focus" | "short_break" | "long_break", (time: string) => string>} timeLeft
 * @property {string} sessionPaused
 * @property {string} sessionWaiting
 * @property {string} closeTab
 * @property {string} youtubeMusic
 * @property {string} spotifyMusic
 */

/** @type {Messages} */
const en = {
  locale: "en",
  phases: { focus: "Focus", short_break: "Short break", long_break: "Long break" },
  paused: "Paused",
  phaseEnded: { focus: "Focus ended", short_break: "Break ended", long_break: "Break ended" },
  noSession: "No session",
  closedTitle: "Ganbaru is closed",
  closedText: "Open it to block distracting websites.",
  disconnectedTitle: "Can't connect to Ganbaru",
  disconnectedText: "Open Ganbaru and follow the extension steps in Settings > Distractions.",
  tryAgain: "Try again",
  siteBlocked: (host) => `${host ?? "This site"} is blocked`,
  siteBlockedAs: (host, category) => `${host ?? "This site"} is blocked as ${category}`,
  siteNotAllowed: (host) => `${host ?? "This site"} is not in the whitelist`,
  siteLimitReached: {
    day: (host, limit) =>
      `${host ?? "This site"} reached today's ${limit ? `${limit} limit` : "limit"}`,
    week: (host, limit) =>
      `${host ?? "This site"} reached this week's ${limit ? `${limit} limit` : "limit"}`,
  },
  encouragement: "Stay strong and keep moving forward.",
  limitReturn: {
    day: (budget) =>
      budget ? `The limit is ${budget} a day, come back tomorrow.` : "Come back tomorrow.",
    week: (budget, weekday) => {
      const day = weekday ? `on ${weekday}` : "next week";
      return budget ? `The limit is ${budget} a week, come back ${day}.` : `Come back ${day}.`;
    },
  },
  categories: {
    "social-media": "Social media",
    streaming: "Streaming",
    news: "News",
    sports: "Sports",
    nsfw: "NSFW",
    gambling: "Gambling",
    gaming: "Gaming",
    shopping: "Shopping",
    dating: "Dating",
    trading: "Trading",
  },
  timeLeft: {
    focus: (time) => `${time} left in focus`,
    short_break: (time) => `${time} left in this break`,
    long_break: (time) => `${time} left in this break`,
  },
  sessionPaused: "Session paused",
  sessionWaiting: "Ganbaru is waiting for you to continue",
  closeTab: "Close tab",
  youtubeMusic: "YouTube music",
  spotifyMusic: "Spotify music",
};

/** @type {Messages} */
const es = {
  locale: "es",
  phases: { focus: "Enfoque", short_break: "Descanso corto", long_break: "Descanso largo" },
  paused: "En pausa",
  phaseEnded: {
    focus: "Enfoque terminado",
    short_break: "Descanso terminado",
    long_break: "Descanso terminado",
  },
  noSession: "Sin sesión",
  closedTitle: "Ganbaru está cerrado",
  closedText: "Ábrelo para bloquear sitios que distraen.",
  disconnectedTitle: "No se puede conectar con Ganbaru",
  disconnectedText: "Abre Ganbaru y sigue los pasos de la extensión en Ajustes > Distracciones.",
  tryAgain: "Reintentar",
  siteBlocked: (host) => `${host ?? "Este sitio"} está bloqueado`,
  siteBlockedAs: (host, category) => `${host ?? "Este sitio"} está bloqueado como ${category}`,
  siteNotAllowed: (host) => `${host ?? "Este sitio"} no está en la lista permitida`,
  siteLimitReached: {
    day: (host, limit) =>
      `${host ?? "Este sitio"} alcanzó el límite ${limit ? `de ${limit} ` : ""}de hoy`,
    week: (host, limit) =>
      `${host ?? "Este sitio"} alcanzó el límite ${limit ? `de ${limit} ` : ""}de esta semana`,
  },
  encouragement: "Mantente fuerte y sigue adelante.",
  limitReturn: {
    day: (budget) =>
      budget ? `El límite es de ${budget} al día, vuelve mañana.` : "Vuelve mañana.",
    week: (budget, weekday) => {
      const day = weekday ? `el ${weekday}` : "la próxima semana";
      return budget ? `El límite es de ${budget} a la semana, vuelve ${day}.` : `Vuelve ${day}.`;
    },
  },
  categories: {
    "social-media": "Redes sociales",
    streaming: "Streaming",
    news: "Noticias",
    sports: "Deportes",
    nsfw: "NSFW",
    gambling: "Apuestas",
    gaming: "Videojuegos",
    shopping: "Compras",
    dating: "Citas",
    trading: "Trading",
  },
  timeLeft: {
    focus: (time) => `${time} restantes de enfoque`,
    short_break: (time) => `${time} restantes de descanso`,
    long_break: (time) => `${time} restantes de descanso`,
  },
  sessionPaused: "Sesión en pausa",
  sessionWaiting: "Ganbaru espera a que continúes",
  closeTab: "Cerrar pestaña",
  youtubeMusic: "Música de YouTube",
  spotifyMusic: "Música de Spotify",
};

/**
 * Returns the catalog for a browser language tag.
 *
 * @param {string | undefined} language Language tag such as `es-MX`.
 * @returns {Messages} Spanish for any Spanish tag, English otherwise.
 */
export function messagesFor(language) {
  return language?.toLowerCase().split("-")[0] === "es" ? es : en;
}
