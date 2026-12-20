import Book from "@lucide/svelte/icons/book";
import Calendar from "@lucide/svelte/icons/calendar";
import BriefcaseBusiness from "@lucide/svelte/icons/briefcase-business";
import FileText from "@lucide/svelte/icons/file-text";
import MessageSquare from "@lucide/svelte/icons/message-square";
import MessagesSquare from "@lucide/svelte/icons/messages-square";
import Search from "@lucide/svelte/icons/search";
import type { Translate } from "$lib/i18n/translator.svelte";
import type { View } from "$lib/navigation";
import type { EventColor } from "$lib/calendar/types";
import { WORKSPACE_TAB_GROUP_COLORS, type WorkspaceTab, type WorkspaceTabGroup } from "./model";

export type WorkspaceTabIcon = typeof Calendar;

const KIND_ICONS: Readonly<Record<View, WorkspaceTabIcon>> = {
  calendar: Calendar,
  projects: BriefcaseBusiness,
  notes: Book,
  chat: MessageSquare,
};

/** Icon shown for a tab kind in the strip, the search tab, and the mobile bar. */
export function workspaceTabKindIcon(kind: View): WorkspaceTabIcon {
  return KIND_ICONS[kind];
}

/**
 * Icon shown for one tab outside a project: the search icon for a new tab, the reply thread icon for a reply thread tab,
 * else the icon of its kind.
 */
export function workspaceTabIcon(tab: Pick<WorkspaceTab, "location">): WorkspaceTabIcon {
  if (!tab.location) return Search;
  return tab.location.item?.type === "chat-reply-thread" ? MessagesSquare : workspaceTabKindIcon(tab.location.kind);
}

/** The project whose icon a tab shows, which is any project the tab is inside, or null for the icon of its kind. */
export function workspaceTabIconProjectId(tab: Pick<WorkspaceTab, "location">): string | null {
  return !tab.location || tab.location.kind === "calendar" ? null : tab.location.projectId;
}

/**
 * Whether the phone's top bar starts with a context switcher for a tab. Notes and Chat always have one and a project view
 * has the project's, so its room is known before the view that supplies it loads.
 */
export function workspaceTabHasContextSwitcher(tab: Pick<WorkspaceTab, "location">): boolean {
  if (!tab.location || tab.location.kind === "calendar") return false;
  return tab.location.kind !== "projects" || tab.location.projectId !== null;
}

/** Icon of the phone's context switcher in Notes or Chat outside a project, the same before and after the view loads. */
export function contextSwitcherKindIcon(kind: View): WorkspaceTabIcon {
  return kind === "notes" ? FileText : workspaceTabKindIcon(kind);
}

/** Localized name of a tab kind. */
export function workspaceTabKindLabel(kind: View, t: Translate): string {
  if (kind === "calendar") return t("titleBar.tab.calendar");
  if (kind === "projects") return t("titleBar.tab.projects");
  if (kind === "notes") return t("titleBar.tab.notes");
  return t("titleBar.tab.chat");
}

/**
 * Label a tab shows beside its icon: the name of the place it landed on, else its kind, or "New tab" for a tab that has
 * not gone anywhere yet. The icon tells the project apart, like a favicon.
 */
export function workspaceTabLabel(tab: Pick<WorkspaceTab, "location" | "title">, t: Translate): string {
  if (!tab.location) return t("titleBar.tab.newTab");
  return tab.title ?? workspaceTabKindLabel(tab.location.kind, t);
}

/** Whether a tab shows a place of Notes or Chat, on its own or inside a project's view, or null when it shows neither. */
export function workspaceTabPlaceKind(tab: Pick<WorkspaceTab, "location">): "notes" | "chat" | null {
  const item = tab.location?.item;
  const place = item?.type === "project-view" ? item.place : item;
  if (place) return place.type === "notes-page" ? "notes" : "chat";
  const kind = tab.location?.kind;
  return kind === "notes" || kind === "chat" ? kind : null;
}

/** Whether a tab shows a Chat channel, on its own or inside a project's Chat view. */
function workspaceTabShowsChannel(tab: Pick<WorkspaceTab, "location">): boolean {
  const item = tab.location?.item;
  if (!item) return false;
  if (item.type === "project-view") return item.place?.type === "chat-channel";
  return item.type === "chat-channel";
}

/** Label of a tab in the phone's address field and tab cards, with a channel written as `#name` the way Chat names it. */
export function workspaceTabAddressLabel(tab: Pick<WorkspaceTab, "location" | "title">, t: Translate): string {
  const label = workspaceTabLabel(tab, t);
  return tab.title !== null && workspaceTabShowsChannel(tab) ? `#${label}` : label;
}

/** Project name a tab shows beside its label, or null for Calendar and tabs without a known project. */
export function workspaceTabProject(tab: Pick<WorkspaceTab, "location" | "projectTitle">): string | null {
  return !tab.location || tab.location.kind === "calendar" || !tab.location.projectId ? null : tab.projectTitle;
}

/** Full accessible name of a tab: its item or kind name followed by its project in parentheses when it has one. */
export function workspaceTabFullLabel(
  tab: Pick<WorkspaceTab, "location" | "title" | "projectTitle">,
  t: Translate,
): string {
  const label = workspaceTabLabel(tab, t);
  const project = workspaceTabProject(tab);
  return project ? t("titleBar.tab.withProject", label, project) : label;
}

/** Shortcut hint for a tab position, matching Alt+1 to Alt+8 and Alt+9 for the last tab. */
export function workspaceTabPositionShortcut(index: number, count: number): string | null {
  if (index < 8) return `Alt+${index + 1}`;
  return index === count - 1 ? "Alt+9" : null;
}

/** Names of the group colors, in the order of `WORKSPACE_TAB_GROUP_COLORS`. */
const GROUP_COLOR_NAMES = ["gray", "blue", "red", "yellow", "green", "pink", "purple", "cyan", "orange"] as const;

/** Localized name of a tab group color, or the generic color label for a slot outside the group colors. */
export function workspaceTabGroupColorLabel(color: EventColor, t: Translate): string {
  const name = GROUP_COLOR_NAMES[WORKSPACE_TAB_GROUP_COLORS.indexOf(color)];
  return name ? t(`titleBar.group.colors.${name}`) : t("titleBar.group.color");
}

/** Name a tab group shows, which falls back to a generic name while the group has none. */
export function workspaceTabGroupLabel(group: Pick<WorkspaceTabGroup, "title">, t: Translate): string {
  return group.title || t("titleBar.group.unnamed");
}
