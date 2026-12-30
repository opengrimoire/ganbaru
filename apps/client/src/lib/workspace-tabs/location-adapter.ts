import type { View } from "$lib/navigation";
import type { WorkspaceLocationAdapter } from "$lib/stores/workspace-tabs.svelte";
import {
  kindLocation,
  type ProjectContentPlace,
  type WorkspacePaneScope,
  type WorkspaceTabItem,
  type WorkspaceTabLocation,
} from "./model";

/** The Projects store surface a tab location reads and restores. */
export interface WorkspaceLocationProjects<TView extends { id: string }> {
  readonly selectedProjectId: string | null;
  readonly activeViewId: string | null;
  ensureLoaded(): Promise<void>;
  hasProject(projectId: string): boolean;
  projectName(projectId: string): string | null;
  /** Display name of a project view, or null when it is not loaded. */
  viewName(projectId: string, viewId: string): string | null;
  viewsForProject(projectId: string): readonly TView[];
  /** The kind a project's Notes or Chat view shows, or null for a task view or one not loaded. */
  contentView(projectId: string, viewId: string): View | null;
  /** Read what selecting a project needs, without selecting it. */
  prepareProject(projectId: string): Promise<void>;
  /** Select a project, at once when it was prepared. */
  selectProject(projectId: string): Promise<void>;
  selectView(view: TView): void;
}

/** The Notes main editor surface a tab location reads and restores. */
export interface WorkspaceLocationNotes {
  readonly selectedPageId: string | null;
  /** Show a page. `onSelected` runs in the step that selects it, which follows the read of a page shown in place of another. */
  selectPage(pageId: string, onSelected: () => void): Promise<void>;
  /** Title of a loaded page, or null when it is not loaded. */
  pageTitle(pageId: string): string | null;
}

/** The Chat store surface a tab location reads and restores. */
export interface WorkspaceLocationChat {
  readonly selectedChannelId: string | null;
  /** The reply thread the Chat view shows on its own, or null when it shows a channel. */
  readonly replyThreadTabId: string | null;
  /** Show a channel. `onSelected` runs in the step that selects it. */
  selectChannel(channelId: string, onSelected: () => void): Promise<void>;
  /** Show one reply thread of a channel on its own. `onSelected` runs in the step that selects the channel. */
  showReplyThreadTab(channelId: string, replyThreadId: string, onSelected: () => void): Promise<void>;
  /** Name of a loaded channel, or null when it is not loaded. */
  channelName(projectId: string, channelId: string): string | null;
  /** Title of a reply thread shown on its own, or null when its channel is not loaded. */
  replyThreadTitle(projectId: string, channelId: string, replyThreadId: string): string | null;
}

export interface WorkspaceLocationStores<TView extends { id: string }> {
  projects: WorkspaceLocationProjects<TView>;
  notes: WorkspaceLocationNotes;
  chat: WorkspaceLocationChat;
}

function readContentPlace<TView extends { id: string }>(
  view: View | null,
  stores: WorkspaceLocationStores<TView>,
): ProjectContentPlace | null {
  if (view === "notes") {
    const id = stores.notes.selectedPageId;
    return id ? { type: "notes-page", id } : null;
  }
  if (view === "chat") {
    const channelId = stores.chat.selectedChannelId;
    if (!channelId) return null;
    const replyThreadId = stores.chat.replyThreadTabId;
    return replyThreadId
      ? { type: "chat-reply-thread", id: replyThreadId, channelId }
      : { type: "chat-channel", id: channelId };
  }
  return null;
}

function readItem<TView extends { id: string }>(
  kind: View,
  projectId: string | null,
  stores: WorkspaceLocationStores<TView>,
): WorkspaceTabItem | null {
  if (kind === "projects") {
    const id = stores.projects.activeViewId;
    if (!id) return null;
    const place = projectId ? readContentPlace(stores.projects.contentView(projectId, id), stores) : null;
    return place ? { type: "project-view", id, place } : { type: "project-view", id };
  }
  return readContentPlace(kind, stores);
}

function placeTitle<TView extends { id: string }>(
  place: ProjectContentPlace,
  projectId: string | null,
  stores: WorkspaceLocationStores<TView>,
): string | null {
  if (place.type === "notes-page") return stores.notes.pageTitle(place.id);
  if (!projectId) return null;
  if (place.type === "chat-channel") return stores.chat.channelName(projectId, place.id);
  return stores.chat.replyThreadTitle(projectId, place.channelId, place.id);
}

function itemTitle<TView extends { id: string }>(
  location: WorkspaceTabLocation,
  stores: WorkspaceLocationStores<TView>,
): string | null {
  const { item, projectId } = location;
  if (!item) return null;
  if (item.type !== "project-view") return placeTitle(item, projectId, stores);
  if (!projectId) return null;
  return item.place ? placeTitle(item.place, projectId, stores) : stores.projects.viewName(projectId, item.id);
}

/**
 * Show a page, channel, or reply thread, unless its store already shows it.
 *
 * @param onSelected - Runs in the step in which the store selects the place.
 * @returns A promise that settles once the place has loaded or failed to.
 */
async function applyPlace<TView extends { id: string }>(
  place: ProjectContentPlace,
  stores: WorkspaceLocationStores<TView>,
  onSelected: () => void,
): Promise<void> {
  if (place.type === "notes-page") {
    if (stores.notes.selectedPageId !== place.id) await stores.notes.selectPage(place.id, onSelected);
  } else if (place.type === "chat-channel") {
    const { chat } = stores;
    if (chat.selectedChannelId === place.id && chat.replyThreadTabId === null) return;
    await chat.selectChannel(place.id, onSelected);
  } else {
    const { chat } = stores;
    if (chat.selectedChannelId === place.channelId && chat.replyThreadTabId === place.id) return;
    await chat.showReplyThreadTab(place.channelId, place.id, onSelected);
  }
}

/** The page, channel, or reply thread a location shows, or null when it shows none. */
function locationPlace({ projectId, item }: WorkspaceTabLocation): ProjectContentPlace | null {
  if (item?.type !== "project-view") return item;
  return projectId ? item.place ?? null : null;
}

/** The project view a location shows, or null when it names none or the project does not have it. */
function locationView<TView extends { id: string }>(
  { projectId, item }: WorkspaceTabLocation,
  stores: WorkspaceLocationStores<TView>,
): TView | null {
  if (!projectId || item?.type !== "project-view") return null;
  return stores.projects.viewsForProject(projectId).find((candidate) => candidate.id === item.id) ?? null;
}

/** Make `step` run once, however often it is asked for, with every caller given its one outcome. */
function once(step: () => Promise<void>): () => Promise<void> {
  let outcome: Promise<void> | null = null;
  return () => (outcome ??= step());
}

/**
 * Restore a location whose project is ready to show. The place is read while the stores keep what they show, and
 * the project and view follow in the step that selects it, so no store shows the place of one location under the
 * project or view of another. A location without a place, or whose place is already shown or cannot be read, still
 * gets its project and view.
 */
async function applyLocation<TView extends { id: string }>(
  location: WorkspaceTabLocation,
  stores: WorkspaceLocationStores<TView>,
  isCurrent: () => boolean,
  onShown: () => void,
): Promise<void> {
  const { projectId } = location;
  const showAround = once(async () => {
    if (!isCurrent()) return;
    const view = locationView(location, stores);
    if (view) stores.projects.selectView(view);
    if (projectId && stores.projects.selectedProjectId !== projectId) {
      await stores.projects.selectProject(projectId);
      if (!isCurrent()) return;
    }
    onShown();
  });
  const place = locationPlace(location);
  try {
    // A failure of the step is thrown by the wait for it below.
    if (place) await applyPlace(place, stores, () => { void showAround().catch(() => undefined); });
  } finally {
    await showAround();
  }
}

/**
 * Map tab locations onto the view stores. Reading tracks the stores' reactive selection, so the tab store
 * records where a tab is as the user navigates. Restoring skips projects and items that no longer exist,
 * leaving the stores where they are. A tab in the secondary pane scope reads and restores `secondary`, whose
 * members may be the primary stores for kinds that have one set per window.
 */
export function createWorkspaceLocationAdapter<TView extends { id: string }>(
  primary: WorkspaceLocationStores<TView>,
  secondary: WorkspaceLocationStores<TView> = primary,
): WorkspaceLocationAdapter {
  const scoped = (scope: WorkspacePaneScope) => (scope === "secondary" ? secondary : primary);
  return {
    read(kind, scope = "primary") {
      if (kind === "calendar") return kindLocation(kind);
      const stores = scoped(scope);
      const projectId = stores.projects.selectedProjectId;
      return { kind, projectId, item: readItem(kind, projectId, stores) };
    },
    itemTitle(location) {
      return itemTitle(location, primary);
    },
    viewTitle({ projectId, item }) {
      return projectId && item?.type === "project-view" ? primary.projects.viewName(projectId, item.id) : null;
    },
    projectName(projectId) {
      return primary.projects.projectName(projectId);
    },
    paneView(location) {
      const { kind, projectId, item } = location;
      if (kind !== "projects" || !projectId || item?.type !== "project-view") return kind;
      return primary.projects.contentView(projectId, item.id) ?? kind;
    },
    async apply(location, isCurrent, scope = "primary", onShown = () => undefined) {
      if (location.kind === "calendar") {
        onShown();
        return;
      }
      const stores = scoped(scope);
      const projectId = location.projectId;
      if (projectId && stores.projects.selectedProjectId !== projectId) {
        await stores.projects.ensureLoaded();
        if (!isCurrent() || !stores.projects.hasProject(projectId)) return;
        await stores.projects.prepareProject(projectId);
        if (!isCurrent()) return;
      }
      await applyLocation(location, stores, isCurrent, onShown);
    },
  };
}
