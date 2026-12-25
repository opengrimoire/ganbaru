/**
 * Text of the popup, the block page, and the YouTube access page. They keep their own catalog
 * because the browser reads `_locales` only when it loads the manifest, so a running extension
 * would miss new text after an app update.
 *
 * @typedef {object} Messages
 * @property {string} locale Locale for numbers.
 * @property {Record<"focus" | "short_break" | "long_break", string>} phases
 * @property {string} paused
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
 * @property {Record<"focus" | "short_break" | "long_break", (time: string) => string>} timeLeft
 * @property {string} sessionPaused
 * @property {string} closeTab
 * @property {string} youtubeAccessTitle
 * @property {string} youtubeAccessText
 * @property {string} allowYouTube
 */

/** @type {Messages} */
const en = {
  locale: "en",
  phases: { focus: "Focus", short_break: "Short break", long_break: "Long break" },
  paused: "Paused",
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
  timeLeft: {
    focus: (time) => `${time} left in focus`,
    short_break: (time) => `${time} left in this break`,
    long_break: (time) => `${time} left in this break`,
  },
  sessionPaused: "Session paused",
  closeTab: "Close tab",
  youtubeAccessTitle: "Play your YouTube music here",
  youtubeAccessText: "Ganbaru opens one YouTube tab and controls it from the app.",
  allowYouTube: "Allow YouTube",
};

/** @type {Messages} */
const es = {
  locale: "es",
  phases: { focus: "Enfoque", short_break: "Descanso corto", long_break: "Descanso largo" },
  paused: "En pausa",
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
  timeLeft: {
    focus: (time) => `${time} restantes de enfoque`,
    short_break: (time) => `${time} restantes de descanso`,
    long_break: (time) => `${time} restantes de descanso`,
  },
  sessionPaused: "Sesión en pausa",
  closeTab: "Cerrar pestaña",
  youtubeAccessTitle: "Reproduce aquí tu música de YouTube",
  youtubeAccessText: "Ganbaru abre una pestaña de YouTube y la controla desde la aplicación.",
  allowYouTube: "Permitir YouTube",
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
