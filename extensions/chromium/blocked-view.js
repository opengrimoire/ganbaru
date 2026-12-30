/** @typedef {import("./messages.js").Messages} Messages */

/**
 * What blocks the site.
 *
 * @typedef {object} BlockedSource
 * @property {string} label Kind of rule, or empty when the name says it.
 * @property {string} name Name of the limit, the category, or the list.
 * @property {string} budget Time that a limit allows, or empty.
 */

/**
 * Text of the block page.
 *
 * @typedef {object} BlockedView
 * @property {string} title
 * @property {BlockedSource | null} source What blocks the site, or null when it is unknown.
 * @property {string} copy
 * @property {string | null} detail Time left in the phase or what the session waits for, empty
 *   when it does not matter or is unknown, or null when no session decides the block.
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
  const source = isRecord(state?.blockSource) ? state.blockSource : null;
  const period = limitPeriod(source, rule);
  if (period) {
    return {
      title: messages.siteLimitReached[period](host),
      source: limitSource(source, period, messages),
      copy: limitReturn(source, period, messages),
      detail: null,
    };
  }
  return {
    title: messages.siteBlocked(host),
    source: ruleSource(source, rule, messages),
    copy: messages.encouragement,
    detail: sessionDetail(state, messages),
  };
}

/**
 * @param {unknown} value
 * @returns {value is Record<string, unknown>}
 */
function isRecord(value) {
  return typeof value === "object" && value !== null;
}

/**
 * @param {unknown} value
 * @returns {string} The trimmed text, or empty when the value is not text.
 */
function text(value) {
  return typeof value === "string" ? value.trim() : "";
}

/**
 * Tells which budget of a limit ran out. A host that sends no source still names the period in
 * its rule label.
 *
 * @param {Record<string, unknown> | null} source
 * @param {string} rule
 * @returns {"day" | "week" | null} Null when no limit blocks the site.
 */
function limitPeriod(source, rule) {
  if (source) {
    if (source.kind !== "limit") return null;
    return source.period === "week" ? "week" : "day";
  }
  if (rule.startsWith("daily limit:")) return "day";
  return rule.startsWith("weekly limit:") ? "week" : null;
}

/**
 * Names the limit that ran out. The limit of a built-in category has the name of the category in
 * the language of the browser.
 *
 * @param {Record<string, unknown> | null} source
 * @param {"day" | "week"} period
 * @param {Messages} messages
 * @returns {BlockedSource | null}
 */
function limitSource(source, period, messages) {
  const name = categoryName(source?.category, messages) || text(source?.name);
  if (!name) return null;
  const seconds = source?.limitSeconds;
  const budget = typeof seconds === "number" && seconds >= 60
    ? messages.limitBudget[period](formatMinutes(seconds, messages.locale))
    : "";
  return { label: messages.blockSource.limit, name, budget };
}

/**
 * Says when the site returns. A week names the day after its last one.
 *
 * @param {Record<string, unknown> | null} source
 * @param {"day" | "week"} period
 * @param {Messages} messages
 * @returns {string}
 */
function limitReturn(source, period, messages) {
  const weekday = period === "week"
    ? weekdayAfter(source?.windowEndLocalDate, messages.locale)
    : null;
  return weekday ? messages.limitReturnOn(weekday) : messages.limitReturn[period];
}

/**
 * @param {unknown} localDate Date such as `2026-05-31`.
 * @param {string} locale
 * @returns {string | null} Name of the following weekday, or null for anything but a date.
 */
function weekdayAfter(localDate, locale) {
  const parts = typeof localDate === "string" ? /^(\d{4})-(\d{2})-(\d{2})$/.exec(localDate) : null;
  if (!parts) return null;
  const next = new Date(Date.UTC(Number(parts[1]), Number(parts[2]) - 1, Number(parts[3]) + 1));
  if (Number.isNaN(next.getTime())) return null;
  return new Intl.DateTimeFormat(locale, { weekday: "long", timeZone: "UTC" }).format(next);
}

/**
 * Names the rule that blocks a site during a session.
 *
 * @param {Record<string, unknown> | null} source
 * @param {string} rule Rule label of the host, which holds the English name of a category.
 * @param {Messages} messages
 * @returns {BlockedSource | null}
 */
function ruleSource(source, rule, messages) {
  const sources = messages.blockSource;
  if (source?.kind === "website") return { label: "", name: sources.website, budget: "" };
  if (source?.kind === "not_allowed") return { label: "", name: sources.notAllowed, budget: "" };
  const name = source?.kind === "category"
    ? categoryName(source.id, messages) || builtInLabel(rule)
    : source?.kind === "custom_category" ? text(source.name) : "";
  return name ? { label: sources.category, name, budget: "" } : null;
}

/**
 * @param {string} rule
 * @returns {string} English name of the built-in category in a rule label, or empty.
 */
function builtInLabel(rule) {
  return rule.startsWith("category:") ? rule.slice("category:".length).trim() : "";
}

/**
 * @param {unknown} id
 * @param {Messages} messages
 * @returns {string} Name of the built-in category `id`, or empty for any other value.
 */
function categoryName(id, messages) {
  return typeof id === "string" && Object.hasOwn(messages.categories, id)
    ? messages.categories[id]
    : "";
}

/**
 * @param {Record<string, unknown> | null} state
 * @param {Messages} messages
 * @returns {string}
 */
function sessionDetail(state, messages) {
  if (state?.paused === true) return messages.sessionPaused;
  if (state?.ended === true) return messages.sessionWaiting;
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

/** A site must stay unblocked this long before the tab returns to it. */
export const RELEASE_CONFIRMATION_MS = 3_000;

/**
 * What the block page does after an answer about its site.
 *
 * @typedef {{ kind: "stay" }
 *   | { kind: "confirm", waitMs: number }
 *   | { kind: "await_view" }
 *   | { kind: "return", url: string }} ReleaseStep
 */

/**
 * Decides whether the block page returns to its site. A hidden tab waits until the user looks at
 * it, so a site that plays by itself does not start in the background.
 *
 * @param {Record<string, unknown> | null | undefined} state Answer of the service worker.
 * @param {boolean} hidden Whether the tab is out of view.
 * @returns {ReleaseStep}
 */
export function releaseStep(state, hidden) {
  if (state?.ok !== true || state.blocked !== false) return { kind: "stay" };
  if (typeof state.originalUrl !== "string" || !state.originalUrl) return { kind: "stay" };
  const stableMs = typeof state.unblockedStableMs === "number" ? state.unblockedStableMs : 0;
  if (stableMs < RELEASE_CONFIRMATION_MS) {
    return { kind: "confirm", waitMs: RELEASE_CONFIRMATION_MS - stableMs };
  }
  return hidden ? { kind: "await_view" } : { kind: "return", url: state.originalUrl };
}
