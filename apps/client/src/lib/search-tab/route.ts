import type { SearchResult } from "$lib/api/navigation-search";
import { highlightSegments, type HighlightSegment } from "./draft";

/** What stands between two places of a route. */
const ROUTE_SEPARATOR = " / ";

/**
 * A result's whole route as text parts, outermost place first and the result itself last, with the words the search
 * matched in the places that hold it marked. The result's own name is left unmarked, because its title shows the match.
 * A place that nothing holds, such as Calendar, has no route.
 */
export function searchRouteSegments(result: Pick<SearchResult, "title" | "route">): HighlightSegment[] {
  if (result.route.length === 0) return [];
  const segments = result.route.flatMap((place) => [
    ...highlightSegments(place.title, place.highlights),
    { text: ROUTE_SEPARATOR, match: false },
  ]);
  return [...segments, { text: result.title, match: false }];
}

/** A result's whole route as plain text, or empty for a place that nothing holds. */
export function searchRouteLabel(result: Pick<SearchResult, "title" | "route">): string {
  return searchRouteSegments(result).map((segment) => segment.text).join("");
}
