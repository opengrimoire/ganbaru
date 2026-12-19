/**
 * Text of the popup. The popup keeps its own catalog because the browser reads `_locales` only
 * when it loads the manifest, so a running extension would miss new text after an app update.
 *
 * @typedef {object} PopupMessages
 * @property {string} locale Locale for lists and numbers.
 * @property {Record<"focus" | "short_break" | "long_break", string>} phases
 * @property {string} paused
 * @property {string} noSession
 * @property {string} blockedNow
 * @property {string} notBlocked
 * @property {string} blockingOff
 * @property {(phases: string) => string} blockedDuring
 * @property {Record<"focus" | "short_break" | "long_break" | "breaks", string>} blockedPhases
 * @property {Record<"day" | "week", string>} limitReached
 * @property {Record<"day" | "week", (used: string, limit: string) => string>} limitUse
 * @property {string} closedTitle
 * @property {string} closedText
 * @property {string} disconnectedTitle
 * @property {string} disconnectedText
 * @property {string} tryAgain
 */

/** @type {PopupMessages} */
const en = {
  locale: "en",
  phases: { focus: "Focus", short_break: "Short break", long_break: "Long break" },
  paused: "Paused",
  noSession: "No session",
  blockedNow: "Blocked now",
  notBlocked: "Not blocked",
  blockingOff: "Blocking is off",
  blockedDuring: (phases) => `Blocked during ${phases}`,
  blockedPhases: {
    focus: "focus",
    short_break: "short breaks",
    long_break: "long breaks",
    breaks: "breaks",
  },
  limitReached: { day: "Daily limit reached", week: "Weekly limit reached" },
  limitUse: {
    day: (used, limit) => `${used} of ${limit} today`,
    week: (used, limit) => `${used} of ${limit} this week`,
  },
  closedTitle: "Ganbaru is closed",
  closedText: "Open it to block distracting websites.",
  disconnectedTitle: "Can't connect to Ganbaru",
  disconnectedText: "Open Ganbaru and follow the extension steps in Settings > Distractions.",
  tryAgain: "Try again",
};

/** @type {PopupMessages} */
const es = {
  locale: "es",
  phases: { focus: "Enfoque", short_break: "Descanso corto", long_break: "Descanso largo" },
  paused: "En pausa",
  noSession: "Sin sesión",
  blockedNow: "Bloqueado ahora",
  notBlocked: "Sin bloqueo",
  blockingOff: "Bloqueo desactivado",
  blockedDuring: (phases) => `Bloqueado en ${phases}`,
  blockedPhases: {
    focus: "enfoque",
    short_break: "descansos cortos",
    long_break: "descansos largos",
    breaks: "descansos",
  },
  limitReached: { day: "Límite diario alcanzado", week: "Límite semanal alcanzado" },
  limitUse: {
    day: (used, limit) => `${used} de ${limit} hoy`,
    week: (used, limit) => `${used} de ${limit} esta semana`,
  },
  closedTitle: "Ganbaru está cerrado",
  closedText: "Ábrelo para bloquear sitios que distraen.",
  disconnectedTitle: "No se puede conectar con Ganbaru",
  disconnectedText: "Abre Ganbaru y sigue los pasos de la extensión en Ajustes > Distracciones.",
  tryAgain: "Reintentar",
};

/**
 * Returns the catalog for a browser language tag.
 *
 * @param {string | undefined} language Language tag such as `es-MX`.
 * @returns {PopupMessages} Spanish for any Spanish tag, English otherwise.
 */
export function messagesFor(language) {
  return language?.toLowerCase().split("-")[0] === "es" ? es : en;
}
