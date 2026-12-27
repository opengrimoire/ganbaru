import type { Component } from "svelte";
import { createLazyComponentLoader } from "$lib/lazy-component-loader";
import type { ProjectContentViewType, ProjectView } from "$lib/projects/types";

/** The room a list asks for, from which the frame sizes the panel before the list is laid out. */
export interface ProjectViewElementsRoom {
  rowCount: number;
  rowHeight: number;
  /** Total padding above and below the rows. */
  listPadding: number;
  /** Height of what stays outside the scrolling rows. */
  chromeHeight: number;
}

/** What `ProjectViewElementsPanel` gives the list it shows beside a view's row. */
export interface ProjectViewElementsListProps {
  view: ProjectView;
  /** Position and size of the panel. */
  frameStyle: string;
  /** The panel's surface, which the frame measures. */
  rootElement?: HTMLDivElement;
  /** Shows the view, whose store already holds the picked page or channel. */
  onPick: (view: ProjectView) => void;
  /** Closes the whole breadcrumb panel. */
  onClose: () => void;
  /** Starts a new channel; without it the channels carry no button for one. */
  onCreateChannel?: () => void;
  onRoomChange: (room: ProjectViewElementsRoom) => void;
  /** Reports that the surface changed size or was replaced. */
  onLayoutChange: () => void;
  onPointerEnter: () => void;
  onPointerLeave: (event: PointerEvent) => void;
}

export type ProjectViewElementsList = Component<ProjectViewElementsListProps, object, "rootElement">;

/** Keeps the Notes and Chat stores out of the headers of the other content views, which all host this panel. */
const loader = createLazyComponentLoader<ProjectContentViewType, ProjectViewElementsList>({
  notes: () => import("./ProjectViewNotesElements.svelte"),
  chat: () => import("./ProjectViewChatElements.svelte"),
});

/** Loads and caches the list of a content view. */
export const loadProjectViewElements = loader.load;

/** The list of a content view, or null until it has loaded. */
export const readProjectViewElements = loader.read;
