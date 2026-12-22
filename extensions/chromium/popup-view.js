/** @typedef {"focus" | "short_break" | "long_break"} Phase */

/**
 * What the popup shows about the session.
 *
 * @typedef {{ kind: "idle" }
 *   | { kind: "paused", phase: Phase, remainingMs: number, totalMs: number }
 *   | { kind: "running", phase: Phase, endsAtMs: number, totalMs: number }} SessionView
 */

/**
 * @typedef {{ kind: "disconnected" }
 *   | { kind: "closed" }
 *   | { kind: "open", session: SessionView }} PopupView
 */

const PHASES = ["focus", "short_break", "long_break"];

/**
 * Two answers about one running phase can place its end up to a second apart, because the app
 * publishes whole seconds. A smaller difference than this keeps the countdown steady.
 */
const DEADLINE_TOLERANCE_MS = 1500;

/**
 * @param {unknown} value
 * @returns {value is Record<string, unknown>}
 */
function isRecord(value) {
  return typeof value === "object" && value !== null;
}

/**
 * @param {unknown} value
 * @returns {number} The value when it is a finite, non-negative number, otherwise 0.
 */
function amount(value) {
  return typeof value === "number" && Number.isFinite(value) && value > 0 ? value : 0;
}

/**
 * Turns an answer of the native host into what the popup shows.
 *
 * @param {unknown} response Answer to `get_popup_state`, or null when the host did not answer.
 * @param {PopupView | null} previous View on screen.
 * @param {number} nowMs Time the answer arrived.
 * @returns {PopupView}
 */
export function popupView(response, previous, nowMs) {
  const state = isRecord(response) ? response.popupState : null;
  if (!isRecord(state)) return { kind: "disconnected" };
  if (state.app === "closed") return { kind: "closed" };
  const previousSession = previous?.kind === "open" ? previous.session : null;
  return { kind: "open", session: sessionView(state, previousSession, nowMs) };
}

/**
 * @param {Record<string, unknown>} state
 * @param {SessionView | null} previous
 * @param {number} nowMs
 * @returns {SessionView}
 */
function sessionView(state, previous, nowMs) {
  // The app has not published what follows the phase that just ended.
  if (state.app === "changing" && previous) return previous;
  const session = state.session;
  if (!isRecord(session) || !PHASES.includes(session.phase)) return { kind: "idle" };
  const phase = /** @type {Phase} */ (session.phase);
  const remainingMs = amount(session.remainingMs);
  const totalMs = amount(session.totalMs);
  if (session.paused === true) return { kind: "paused", phase, remainingMs, totalMs };
  const endsAtMs = nowMs + remainingMs;
  const steady = previous?.kind === "running"
    && previous.phase === phase
    && Math.abs(previous.endsAtMs - endsAtMs) < DEADLINE_TOLERANCE_MS;
  return { kind: "running", phase, endsAtMs: steady ? previous.endsAtMs : endsAtMs, totalMs };
}

/**
 * Time a session view has left.
 *
 * @param {SessionView} session
 * @param {number} nowMs
 * @returns {number} Milliseconds, never negative.
 */
export function remainingMsAt(session, nowMs) {
  if (session.kind === "paused") return session.remainingMs;
  if (session.kind === "running") return Math.max(0, session.endsAtMs - nowMs);
  return 0;
}

/**
 * Formats a countdown as `m:ss`, or `h:mm:ss` from one hour.
 *
 * @param {number} remainingMs
 * @returns {string}
 */
export function formatCountdown(remainingMs) {
  const seconds = Math.ceil(remainingMs / 1000);
  const hours = Math.floor(seconds / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  const pad = (/** @type {number} */ value) => String(value).padStart(2, "0");
  return hours > 0
    ? `${hours}:${pad(minutes)}:${pad(seconds % 60)}`
    : `${minutes}:${pad(seconds % 60)}`;
}

/**
 * Share of the phase that is left, for the ring.
 *
 * @param {number} remainingMs
 * @param {number} totalMs Full phase length, or 0 when it is unknown.
 * @returns {number} A value from 0 to 1.
 */
export function ringFraction(remainingMs, totalMs) {
  return totalMs > 0 ? Math.min(1, remainingMs / totalMs) : 0;
}
