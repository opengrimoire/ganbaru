import { searchPlaceKey, type SearchClientPlace } from "$lib/api/navigation-search";
import type { View } from "$lib/navigation";
import type { Project, ProjectGroup } from "$lib/projects/types";

/** A Chat channel as the search tab lists it. */
export interface SearchChannelSource {
  id: string;
  projectId: string;
  name: string;
}

/** The client data the search tab indexes beside the Notes places the backend reads itself. */
export interface SearchPlaceSources {
  kinds: readonly View[];
  kindTitle: (kind: View) => string;
  groups: readonly Pick<ProjectGroup, "id" | "name">[];
  projects: readonly Pick<Project, "id" | "name" | "groupId" | "status">[];
  channels: readonly SearchChannelSource[];
}

/**
 * Build the places the client hands the search index. Every project is listed so search reaches hidden and archived
 * work too, dimmed below active projects. A project whose group is gone hangs from the root, and a channel of a project
 * that is not listed is left out, like its notes.
 */
export function searchClientPlaces(sources: SearchPlaceSources): SearchClientPlace[] {
  const groupIds = new Set(sources.groups.map((group) => group.id));
  const projectIds = new Set(sources.projects.map((project) => project.id));
  const places: SearchClientPlace[] = sources.kinds.map((kind) => ({
    kind: "kind",
    id: kind,
    title: sources.kindTitle(kind),
    parent: null,
    dimmed: false,
  }));
  for (const group of sources.groups) {
    places.push({ kind: "group", id: group.id, title: group.name, parent: null, dimmed: false });
  }
  for (const project of sources.projects) {
    places.push({
      kind: "project",
      id: project.id,
      title: project.name,
      parent: project.groupId && groupIds.has(project.groupId) ? searchPlaceKey("group", project.groupId) : null,
      dimmed: project.status !== "active",
    });
  }
  for (const channel of sources.channels) {
    if (!projectIds.has(channel.projectId)) continue;
    places.push({
      kind: "channel",
      id: channel.id,
      title: channel.name,
      parent: searchPlaceKey("project", channel.projectId),
      dimmed: false,
    });
  }
  return places;
}

/** Return whether two place lists hand the index the same places, so an unchanged list is not sent again. */
export function sameSearchClientPlaces(a: readonly SearchClientPlace[], b: readonly SearchClientPlace[]): boolean {
  if (a.length !== b.length) return false;
  return a.every((place, index) => {
    const other = b[index];
    return other !== undefined
      && place.kind === other.kind
      && place.id === other.id
      && place.title === other.title
      && place.parent === other.parent
      && place.dimmed === other.dimmed;
  });
}
