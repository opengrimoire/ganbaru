/**
 * Names a person is shown and found by: the display name leads, and the full name they share follows only when it
 * adds to the names already shown.
 */

/** A person with the names their card shares. */
export interface NamedPerson {
  displayName: string;
  /** The full name the person shares, `null` when they share none. */
  fullName: string | null;
}

/**
 * The full name a row or card shows under the person's names, only when it adds to them.
 *
 * @param shownNames The names already shown, such as the lead name and the published name.
 * @param fullName The full name the person shares, or `null`.
 */
export function addedFullName(shownNames: readonly (string | null)[], fullName: string | null): string | null {
  const full = fullName?.trim();
  if (!full) return null;
  const folded = full.toLocaleLowerCase();
  return shownNames.some((name) => name?.trim().toLocaleLowerCase() === folded) ? null : full;
}

/**
 * The secondary line of a person row: their full name when it differs from the display name.
 *
 * @param person The person the row shows.
 */
export function personSecondaryName(person: NamedPerson): string | null {
  return addedFullName([person.displayName], person.fullName);
}

/**
 * Whether a search matches the person's display name or the full name they share.
 *
 * @param person The person to test.
 * @param query The search text; an empty search matches everyone.
 */
export function personMatchesQuery(person: NamedPerson, query: string): boolean {
  const needle = query.trim().toLocaleLowerCase();
  if (!needle) return true;
  return [person.displayName, person.fullName].some((name) => name?.toLocaleLowerCase().includes(needle) ?? false);
}
