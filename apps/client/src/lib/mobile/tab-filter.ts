import type { NamedItem } from "$lib/api/navigation-search";
import type { Translate } from "$lib/i18n/translator.svelte";
import type { WorkspaceTab, WorkspaceTabGroup } from "$lib/workspace-tabs/model";
import {
  workspaceTabAddressLabel,
  workspaceTabKindLabel,
  workspaceTabPlaceKind,
  workspaceTabProject,
} from "$lib/workspace-tabs/presentation";

/** Where the tab switcher's filter stands. The last matches stay while the next ones are on their way. */
export type TabFilter =
  | { type: "off" }
  | { type: "matched"; ids: readonly string[] }
  | { type: "failed"; error: unknown };

/**
 * The names the tab switcher's filter matches: each tab's label, with its tab group, its project, and Notes or Chat as
 * its route, so a tab is found by what holds it as in the main search. `groups` carry the names the switcher shows, which
 * an unnamed group has too.
 */
export function tabFilterItems(
  tabs: readonly Pick<WorkspaceTab, "id" | "location" | "title" | "projectTitle" | "groupId">[],
  groups: readonly Pick<WorkspaceTabGroup, "id" | "title">[],
  t: Translate,
): NamedItem[] {
  const groupTitles = new Map(groups.map((group) => [group.id, group.title]));
  return tabs.map((tab) => {
    const kind = workspaceTabPlaceKind(tab);
    const route = [
      tab.groupId === null ? null : groupTitles.get(tab.groupId),
      workspaceTabProject(tab),
      kind === null ? null : workspaceTabKindLabel(kind, t),
    ];
    return { id: tab.id, title: workspaceTabAddressLabel(tab, t), route: route.filter((name): name is string => Boolean(name)) };
  });
}
