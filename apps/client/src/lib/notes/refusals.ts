import { technicalErrorDetail } from "$lib/i18n/user-errors";

/**
 * Codes the Notes write guard puts at the start of a refusal, as `Notes refused (<code>): <diagnostic text>`. The
 * interface recognizes a refusal by its code and shows its own localized text; the diagnostic text is for logs only.
 */
export const NOTES_REFUSAL_CODES = [
  "not_permitted",
  "unresolved",
  "no_identity",
  "across_spaces",
  "shared_subpages",
  "not_nameable",
] as const;

/** A refusal code of the Notes write guard. */
export type NotesRefusalCode = (typeof NOTES_REFUSAL_CODES)[number];

const REFUSAL_PATTERN = /Notes refused \(([a-z_]+)\):/;

/**
 * The guard refusal code a failure carries, or null when it is not a guard refusal.
 *
 * @param error Any thrown or rejected value.
 */
export function notesRefusalCode(error: unknown): NotesRefusalCode | null {
  const code = technicalErrorDetail(error)?.match(REFUSAL_PATTERN)?.[1];
  return NOTES_REFUSAL_CODES.find((candidate) => candidate === code) ?? null;
}

/**
 * Whether a retry could change the outcome. A refusal over access or over the spaces a row would cross stays until
 * something else changes; a space not yet confirmed or an identity not yet ready may clear on its own.
 */
export function notesFailureRetryable(error: unknown): boolean {
  const code = notesRefusalCode(error);
  return code === null || code === "unresolved" || code === "no_identity";
}
