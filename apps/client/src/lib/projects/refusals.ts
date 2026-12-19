import { LocalizedError, technicalErrorDetail } from "$lib/i18n/user-errors";
import { translate, type TranslationKey } from "$lib/i18n/translator.svelte";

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
  "not_own_agent",
] as const;

/** A refusal code of the Projects write guard. */
export type ProjectsRefusalCode = (typeof PROJECTS_REFUSAL_CODES)[number];

const REFUSAL_PATTERN = /Projects refused \(([a-z_]+)\):/;

/** Upper bound on nested `cause` links followed while looking for a refusal. */
const MAX_CAUSE_DEPTH = 4;

/**
 * Messages for the refusals a person can act on whatever they tried. Codes mapped to null keep the caller's message
 * for the failed action, or a surface's own text (`not_assignable` has the task people picker's).
 */
export const PROJECTS_REFUSAL_MESSAGE_KEYS: Readonly<Record<ProjectsRefusalCode, TranslationKey | null>> = {
  not_permitted: "projects.access.refusals.notPermitted",
  unresolved: null,
  no_identity: null,
  personal_value: "projects.access.refusals.personalValue",
  external_folder: "projects.access.refusals.externalFolder",
  not_assignable: null,
  not_own_agent: null,
};

/**
 * The guard refusal code a failure carries, in itself or its cause chain, or null when it is not a guard refusal.
 *
 * @param error Any thrown or rejected value.
 */
export function projectsRefusalCode(error: unknown): ProjectsRefusalCode | null {
  let current: unknown = error;
  for (let depth = 0; depth <= MAX_CAUSE_DEPTH; depth += 1) {
    const code = technicalErrorDetail(current)?.match(REFUSAL_PATTERN)?.[1];
    const known = PROJECTS_REFUSAL_CODES.find((candidate) => candidate === code);
    if (known !== undefined) return known;
    if (!(current instanceof Error)) return null;
    current = current.cause;
  }
  return null;
}

/**
 * The failure a Projects command rejected with, as a `LocalizedError` with the original as its cause when it is a
 * refusal with its own message, so every surface that shows a failure explains it. Anything else passes unchanged.
 *
 * @param error Any thrown or rejected value.
 */
export function localizedProjectsRefusal(error: unknown): unknown {
  if (error instanceof LocalizedError) return error;
  const code = projectsRefusalCode(error);
  const key = code === null ? null : PROJECTS_REFUSAL_MESSAGE_KEYS[code];
  return key === null ? error : new LocalizedError(translate(key), { cause: error });
}

/**
 * Runs a Projects command and rejects with its refusal localized.
 *
 * @param run The command call.
 */
export async function withLocalizedProjectsRefusal<T>(run: () => Promise<T>): Promise<T> {
  try {
    return await run();
  } catch (error) {
    throw localizedProjectsRefusal(error);
  }
}
