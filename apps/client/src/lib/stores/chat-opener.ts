import type { ChatNotificationTarget } from "$lib/chat/notifications/delivery";
import type { WorkspacePaneScope } from "$lib/workspace-tabs/model";
import { getChatStore, type ChatStore } from "./chat.svelte";
import { ensureContentView } from "./place-opener";
import { getNotificationsLauncher } from "./notifications-launcher.svelte";
import { getProjects, getProjectsStore } from "./projects.svelte";
import { getWorkspaceTabs } from "./workspace-tabs.svelte";

/**
 * Show a project's Chat inside the project's own Chat view, adding that view when the project lacks one and the
 * person may add it, so the tab stays on the project. `select` first changes the Chat stores
 * of the pane the view shows in, which may be the other side of a split. A project without a Chat view here shows
 * its Chat on its own.
 */
export async function showProjectChat(
  projectId: string,
  select: (store: ChatStore, scope: WorkspacePaneScope) => Promise<void>,
): Promise<void> {
  const tabs = getWorkspaceTabs();
  const viewId = await ensureContentView(projectId, "chat");
  const view = viewId ? getProjects().viewsForProject(projectId).find((entry) => entry.id === viewId) : undefined;
  const scope = tabs.navigationScope();
  const store = getChatStore(scope);
  await store.ensureLoaded();
  await select(store, scope);
  if (!view) {
    tabs.navigateIn("chat", scope);
    return;
  }
  const pane = getProjectsStore(scope);
  await pane.selectProject(projectId);
  pane.selectView(view);
  tabs.navigateIn("projects", scope);
}

/**
 * Opens the reply thread or message a Chat notification names, in its project's Chat view, or the notifications list
 * for a summary of several events.
 */
export async function openChatNotification(target: ChatNotificationTarget): Promise<void> {
  if (target.kind === "notifications") {
    getNotificationsLauncher().open();
    return;
  }
  const select = async (store: ChatStore): Promise<void> => {
    if (target.kind === "assignment") await store.openReviewItem(target);
    if (target.kind === "message") await store.openMessagePlace(target);
  };
  const projectId = target.projectId;
  if (projectId) {
    await showProjectChat(projectId, select);
    return;
  }
  const tabs = getWorkspaceTabs();
  const scope = tabs.navigationScope();
  const store = getChatStore(scope);
  await store.ensureLoaded();
  await select(store);
  tabs.navigateIn("chat", scope);
}
