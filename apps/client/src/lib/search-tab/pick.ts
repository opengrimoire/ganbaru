import type { SearchResult } from "$lib/api/navigation-search";
import { isView, type View } from "$lib/navigation";
import { resolvePlaceOpen, type PlaceOpen, type PlaceOpenContext } from "$lib/workspace-tabs/place-open";

/** What picking a search result does: open an app kind such as Calendar, or open a place. */
export type SearchPick = { type: "kind"; kind: View } | PlaceOpen;

/** What the search tab knows about projects and kinds when it resolves a pick. */
export type SearchPickContext = PlaceOpenContext;

/**
 * Decide what picking a search result does. A page or channel opens like `resolvePlaceOpen`, inside its project's
 * Notes or Chat view. Returns null for groups and folders, which the search tab searches inside instead, and when this
 * window cannot show the result.
 */
export function resolveSearchPick(result: SearchResult, context: SearchPickContext): SearchPick | null {
  switch (result.kind) {
    case "kind":
      return isView(result.id) && context.kinds.includes(result.id) ? { type: "kind", kind: result.id } : null;
    case "group":
    case "folder":
      return null;
    case "project":
      return { type: "open", location: { kind: "projects", projectId: result.id, item: null } };
    case "page":
      return resolvePlaceOpen("notes", result.projectId, { type: "notes-page", id: result.id }, context);
    case "channel":
      return resolvePlaceOpen("chat", result.projectId, { type: "chat-channel", id: result.id }, context);
  }
}
