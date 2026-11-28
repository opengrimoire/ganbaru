import { technicalErrorDetail } from "$lib/i18n/user-errors";

/**
 * Codes the Projects write guard puts at the start of a refusal, as `Projects refused (<code>): <diagnostic text>`.
 * The interface recognizes a refusal by its code and shows its own localized text; the diagnostic text is for logs only.
 */
export const PROJECTS_REFUSAL_CODES = [
  "not_permitted",
  "unresolved",
  "no_identity",
  "personal_value",
  "external_folder",
  "not_assignable",
] as const;

/** A refusal code of the Projects write guard. */
export type ProjectsRefusalCode = (typeof PROJECTS_REFUSAL_CODES)[number];

const REFUSAL_PATTERN = /Projects refused \(([a-z_]+)\):/;

/**
 * The guard refusal code a failure carries, or null when it is not a guard refusal.
 *
 * @param error Any thrown or rejected value.
 */
export function projectsRefusalCode(error: unknown): ProjectsRefusalCode | null {
  const code = technicalErrorDetail(error)?.match(REFUSAL_PATTERN)?.[1];
  return PROJECTS_REFUSAL_CODES.find((candidate) => candidate === code) ?? null;
}
