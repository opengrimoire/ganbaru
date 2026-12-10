import type { SearchResult } from "$lib/api/navigation-search";
import { isView } from "$lib/navigation";
import { kindLocation } from "$lib/workspace-tabs/model";
import { hostedPlaceLocation, resolvePlaceOpen, type PlaceOpen, type PlaceOpenContext } from "$lib/workspace-tabs/place-open";

/** What the search tab knows about projects and kinds when it resolves a pick. */
export type SearchPickContext = PlaceOpenContext;

/** The id a place key names, or null for a key of another kind. */
function keyId(key: string, kind: string): string | null {
  return key.startsWith(`${kind}:`) ? key.slice(kind.length + 1) || null : null;
}

/**
 * Decide what picking a search result does. An app area such as Calendar opens on its own, a project view opens in its
 * project, a page or channel opens like `resolvePlaceOpen` inside its project's Notes or Chat view, and a database
 * opens the page it sits on. Returns null for places that are not destinations and when this window cannot show the
 * result.
 */
export function resolveSearchPick(result: SearchResult, context: SearchPickContext): PlaceOpen | null {
  switch (result.kind) {
    case "app":
      return isView(result.id) && context.kinds.includes(result.id)
        ? { type: "open", location: kindLocation(result.id) }
        : null;
    case "view":
      return result.projectId ? { type: "open", location: hostedPlaceLocation(result.projectId, result.id, null) } : null;
    case "page":
      return resolvePlaceOpen("notes", result.projectId, { type: "notes-page", id: result.id }, context);
    case "database": {
      const pageId = keyId(result.route.at(-1)?.key ?? "", "page");
      return pageId ? resolvePlaceOpen("notes", result.projectId, { type: "notes-page", id: pageId }, context) : null;
    }
    case "channel":
      return resolvePlaceOpen("chat", result.projectId, { type: "chat-channel", id: result.id }, context);
    case "group":
    case "project":
    case "folder":
      return null;
  }
}
