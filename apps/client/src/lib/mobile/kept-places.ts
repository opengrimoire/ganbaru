/** The bottom bar places whose views the phone keeps mounted and hidden after leaving them. */
export type MobileKeptPlaceName = "calendar" | "projects" | "notes" | "chat";

/** A place's mounted view and the props it was last shown with, which a hidden view keeps. */
export interface MobilePlaceEntry {
  place: MobileKeptPlaceName;
  /** Whether the view shows inside a project tab, as Notes and Chat do when opened from a project. */
  inProject: boolean;
}

const KEPT_PLACE_NAMES: ReadonlySet<string> = new Set<MobileKeptPlaceName>(["calendar", "projects", "notes", "chat"]);

/** Whether a shown surface is one of the places the phone keeps mounted. */
export function isMobileKeptPlace(surface: string): surface is MobileKeptPlaceName {
  return KEPT_PLACE_NAMES.has(surface);
}

/**
 * Decides which place views stay mounted after the shown place changes: the shown one first, then the places left
 * most recently, one instance per place (the first listed wins), up to `keptLimit` hidden ones.
 * @param previous The mounted places before the change, the shown or most recent first.
 * @param shown The place on screen now, or null when no kept place is on screen.
 * @param keptLimit The most hidden places to keep; 0 keeps none.
 * @returns The mounted places, the shown one first.
 */
export function nextMobilePlaces(
  previous: readonly MobilePlaceEntry[],
  shown: MobilePlaceEntry | null,
  keptLimit: number,
): MobilePlaceEntry[] {
  const max = Math.max(0, Math.floor(keptLimit));
  const seen = new Set<MobileKeptPlaceName>(shown ? [shown.place] : []);
  const kept: MobilePlaceEntry[] = [];
  for (const entry of previous) {
    if (kept.length >= max) break;
    if (seen.has(entry.place)) continue;
    seen.add(entry.place);
    kept.push(entry);
  }
  return shown ? [shown, ...kept] : kept;
}

/**
 * How many hidden instances the phone keeps of each bottom bar place. One per place makes every return through the bar
 * instant, while a phone has far less memory than a desktop and Android ends a background app that holds too much, so
 * a place never keeps a second instance, such as Notes of another project.
 * Places mount under their name, so 1 is the most this can be; 0 keeps none.
 */
export const MOBILE_KEPT_INSTANCES_PER_PLACE: 0 | 1 = 1;

/** How many places the phone keeps mounted and hidden: every bottom bar place but the shown one, each up to its instances. */
export const MOBILE_KEPT_PLACE_LIMIT: number = (KEPT_PLACE_NAMES.size - 1) * MOBILE_KEPT_INSTANCES_PER_PLACE;
