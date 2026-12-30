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
 * @property {Record<"day" | "week", (host: string | null) => string>} siteLimitReached
 * @property {string} encouragement
 * @property {Record<"day" | "week", string>} limitReturn
 * @property {(weekday: string) => string} limitReturnOn Return on the weekday after the week ends.
 * @property {Record<"limit" | "category" | "website" | "notAllowed", string>} blockSource Kinds of
 *   rule that block a site.
 * @property {Record<"day" | "week", (time: string) => string>} limitBudget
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
  siteLimitReached: {
    day: (host) => `${host ?? "This site"} reached today's limit`,
    week: (host) => `${host ?? "This site"} reached this week's limit`,
  },
  encouragement: "Stay strong and keep moving forward.",
  limitReturn: { day: "Come back tomorrow.", week: "Come back next week." },
  limitReturnOn: (weekday) => `Come back on ${weekday}.`,
  blockSource: {
    limit: "Limit",
    category: "Category",
    website: "Blocked websites",
    notAllowed: "Whitelist mode",
  },
  limitBudget: { day: (time) => `${time} a day`, week: (time) => `${time} a week` },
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
  siteLimitReached: {
    day: (host) => `${host ?? "Este sitio"} alcanzó el límite de hoy`,
    week: (host) => `${host ?? "Este sitio"} alcanzó el límite de esta semana`,
  },
  encouragement: "Mantente fuerte y sigue adelante.",
  limitReturn: { day: "Vuelve mañana.", week: "Vuelve la próxima semana." },
  limitReturnOn: (weekday) => `Vuelve el ${weekday}.`,
  blockSource: {
    limit: "Límite",
    category: "Categoría",
    website: "Sitios bloqueados",
    notAllowed: "Modo de lista permitida",
  },
  limitBudget: { day: (time) => `${time} al día`, week: (time) => `${time} a la semana` },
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
