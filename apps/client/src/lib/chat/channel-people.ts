import type { ScopeMember } from "$lib/api/collaboration";

/** The role tiers a channel's People section groups people by, highest first. */
export const PERSON_TIERS = ["owner", "administrator", "member"] as const;
export type PersonTier = (typeof PERSON_TIERS)[number];

/** A person the People section orders. */
export interface TieredPerson {
  tier: PersonTier;
  /** The name the row shows, compared in the reader's locale. */
  name: string;
  /** Whether the person is the reader, who leads their own tier. */
  isSelf: boolean;
  /** Breaks ties between people with the same name, so the order is stable. */
  personKey: string;
}

/**
 * The tier of a project member: the owner, then people with full access as administrators, then everyone else as
 * members.
 */
export function projectMemberTier(member: Pick<ScopeMember, "source" | "level">): PersonTier {
  if (member.source === "owner" || member.level === "owner") return "owner";
  return member.level === "full_access" ? "administrator" : "member";
}

/**
 * Orders `people` by tier, highest first, and by name within a tier, with the reader first in their own tier.
 *
 * @param compareNames Orders names in the reader's locale.
 */
export function peopleInTierOrder<Person extends TieredPerson>(
  people: readonly Person[],
  compareNames: (left: string, right: string) => number,
): Person[] {
  return [...people].sort((left, right) => PERSON_TIERS.indexOf(left.tier) - PERSON_TIERS.indexOf(right.tier)
    || Number(right.isSelf) - Number(left.isSelf)
    || compareNames(left.name, right.name)
    || (left.personKey < right.personKey ? -1 : left.personKey > right.personKey ? 1 : 0));
}

/** The most rows a member section shows before it summarizes the rest. */
export const MEMBER_SECTION_LIMIT = 5;

/**
 * How a member section shows its rows: all of them, or the first rows followed by a summary row that names the next
 * row and counts every row not shown on its own, that one included.
 */
export type MemberSectionSplit<Row> =
  | { kind: "all"; rows: Row[] }
  | { kind: "summarized"; shown: Row[]; next: Row; hiddenCount: number };

/**
 * Splits `rows` for a member section: up to {@link MEMBER_SECTION_LIMIT} rows show in full, and a longer list shows
 * one row fewer than the limit, then a summary row in the limit's place.
 */
export function splitMemberSection<Row>(rows: readonly Row[]): MemberSectionSplit<Row> {
  if (rows.length <= MEMBER_SECTION_LIMIT) return { kind: "all", rows: [...rows] };
  const shownCount = MEMBER_SECTION_LIMIT - 1;
  const next = rows[shownCount];
  if (next === undefined) return { kind: "all", rows: [...rows] };
  return { kind: "summarized", shown: rows.slice(0, shownCount), next, hiddenCount: rows.length - shownCount };
}
