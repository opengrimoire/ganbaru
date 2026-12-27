const MAX_TEXT_LENGTH = 500;
const COVER_ID = /^[0-9a-f]{40}$/;

/**
 * Bounds text read from a page.
 *
 * @param {unknown} value Page text.
 * @returns {string | null} The trimmed text, or null when there is none.
 */
export function pageText(value) {
  if (typeof value !== "string") return null;
  const text = value.trim().slice(0, MAX_TEXT_LENGTH);
  return text || null;
}

/**
 * @param {unknown} value Position or length read from a page.
 * @returns {number | null} Whole milliseconds, or null for anything else.
 */
export function pageMilliseconds(value) {
  return Number.isSafeInteger(value) && value >= 0 ? value : null;
}

/**
 * @param {unknown} value Cover ID read from a page.
 * @returns {string | null} The ID, or null for anything else.
 */
export function pageCoverId(value) {
  return typeof value === "string" && COVER_ID.test(value) ? value : null;
}
