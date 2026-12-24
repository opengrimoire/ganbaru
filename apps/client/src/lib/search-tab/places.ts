import { searchPlaceKey, type SearchClientPlace, type SearchContentView } from "$lib/api/navigation-search";
import type { Project, ProjectGroup, ProjectViewType } from "$lib/projects/types";
import type { View } from "$lib/navigation";

/** A Chat channel as the search tab lists it. */
export interface SearchChannelSource {
  id: string;
  projectId: string;
  name: string;
}

/** An app area outside any project, such as Calendar, as the search tab lists it. */
export interface SearchAppSource {
  id: View;
  title: string;
}

/** A project view as the search tab lists it, with the name its sidebar shows. */
export interface SearchViewSource {
  id: string;
  projectId: string;
  viewType: ProjectViewType;
  title: string;
}

/** The client data the search tab indexes beside the Notes places the backend reads itself. */
export interface SearchPlaceSources {
  /** App areas outside any project, which search lists as places of their own. */
  apps: readonly SearchAppSource[];
  groups: readonly Pick<ProjectGroup, "id" | "name">[];
  projects: readonly Pick<Project, "id" | "name" | "groupId" | "status">[];
  /** Every project's views, each project's in sidebar order. */
  views: readonly SearchViewSource[];
  channels: readonly SearchChannelSource[];
}

function contentView(viewType: ProjectViewType): SearchContentView | null {
  return viewType === "notes" || viewType === "chat" ? viewType : null;
}

/**
 * Build the places the client hands the search index. App areas sit at the root. Every project is listed so search reaches hidden and archived
 * work too, dimmed below active projects. A project whose group is gone hangs from the root. A channel hangs from its
 * project's first Chat view, or from the project when it has none, and views or channels of a project that is not
 * listed are left out, like its notes.
 */
export function searchClientPlaces(sources: SearchPlaceSources): SearchClientPlace[] {
  const groupIds = new Set(sources.groups.map((group) => group.id));
  const projectIds = new Set(sources.projects.map((project) => project.id));
  const places: SearchClientPlace[] = sources.apps.map((app) => ({
    kind: "app", id: app.id, title: app.title, parent: null, hosts: null, dimmed: false,
  }));
  for (const group of sources.groups) {
    places.push({ kind: "group", id: group.id, title: group.name, parent: null, hosts: null, dimmed: false });
  }
  for (const project of sources.projects) {
    places.push({
      kind: "project",
      id: project.id,
      title: project.name,
      parent: project.groupId && groupIds.has(project.groupId) ? searchPlaceKey("group", project.groupId) : null,
      hosts: null,
      dimmed: project.status !== "active",
    });
  }
  const chatViews = new Map<string, string>();
  for (const view of sources.views) {
    if (!projectIds.has(view.projectId)) continue;
    const hosts = contentView(view.viewType);
    if (hosts === "chat" && !chatViews.has(view.projectId)) chatViews.set(view.projectId, view.id);
    places.push({
      kind: "view",
      id: view.id,
      title: view.title,
      parent: searchPlaceKey("project", view.projectId),
      hosts,
      dimmed: false,
    });
  }
  for (const channel of sources.channels) {
    if (!projectIds.has(channel.projectId)) continue;
    const chatView = chatViews.get(channel.projectId);
    places.push({
      kind: "channel",
      id: channel.id,
      title: `#${channel.name}`,
      parent: chatView ? searchPlaceKey("view", chatView) : searchPlaceKey("project", channel.projectId),
      hosts: null,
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
      && place.hosts === other.hosts
      && place.dimmed === other.dimmed;
  });
}
