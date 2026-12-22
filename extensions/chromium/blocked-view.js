/** @typedef {import("./messages.js").Messages} Messages */

/**
 * Text of the block page.
 *
 * @typedef {object} BlockedView
 * @property {string} title
 * @property {string} copy
 * @property {string} detail Time left in the phase, or empty when it does not matter or is unknown.
 */

/**
 * Describes why a site is blocked.
 *
 * @param {Record<string, unknown> | null} state Stored or refreshed state of the blocked page.
 * @param {Messages} messages Catalog for the browser language.
 * @returns {BlockedView}
 */
export function blockedView(state, messages) {
  const host = typeof state?.host === "string" ? state.host.replace(/^www\./i, "") : null;
  const rule = typeof state?.matchedRuleName === "string" ? state.matchedRuleName : "";
  const period = rule.startsWith("daily limit:")
    ? "day"
    : rule.startsWith("weekly limit:") ? "week" : null;
  if (period) {
    return {
      title: messages.siteLimitReached[period](host),
      copy: messages.limitReturn[period],
      detail: "",
    };
  }
  return {
    title: messages.siteBlocked(host),
    copy: messages.encouragement,
    detail: sessionDetail(state, messages),
  };
}

/**
 * @param {Record<string, unknown> | null} state
 * @param {Messages} messages
 * @returns {string}
 */
function sessionDetail(state, messages) {
  if (state?.paused === true) return messages.sessionPaused;
  const timeLeft = typeof state?.phase === "string" && Object.hasOwn(messages.timeLeft, state.phase)
    ? messages.timeLeft[state.phase]
    : null;
  const seconds = state?.remainingSeconds;
  if (!timeLeft || typeof seconds !== "number" || !(seconds > 0)) return "";
  return timeLeft(formatMinutes(Math.ceil(seconds / 60) * 60, messages.locale));
}

/**
 * Formats a duration in whole minutes, such as `45 min` or `1 h 30 min`.
 *
 * @param {number} seconds
 * @param {string} locale
 * @returns {string}
 */
function formatMinutes(seconds, locale) {
  const minutes = Math.floor(seconds / 60);
  const number = new Intl.NumberFormat(locale);
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  if (hours === 0) return `${rest} min`;
  return rest === 0 ? `${number.format(hours)} h` : `${number.format(hours)} h ${rest} min`;
}
