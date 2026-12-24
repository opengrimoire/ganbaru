import { ensureDbUrl } from "$lib/api/db";
import { getProjects } from "$lib/stores/projects.svelte";
import { getNotes } from "$lib/stores/notes.svelte";
import { getChat } from "$lib/stores/chat.svelte";
import { mark as perfMark } from "$lib/stores/perf-log.svelte";
import { activeVaultIdentity } from "$lib/vault/active-vault";

let preparation: Promise<void> | null = null;
/** The vault whose workspace a preparation finished for, or `null` before one has. */
let preparedVaultId: string | null = null;

/**
 * Prepare the core workspace during onboarding and startup, sharing concurrent startup requests. Once a preparation
 * succeeds, later calls for the same active vault resolve at once, so the bootstrap and the shell it mounts prepare it
 * once; a failed preparation runs again on the next call.
 *
 * Each step records a once-only `boot.workspace-*` mark so the diagnostics panel
 * shows which part of preparation delays the post-onboarding loading screen.
 */
export function prepareDesktopWorkspace(): Promise<void> {
  const vaultId = activeVaultIdentity();
  if (vaultId !== null && vaultId === preparedVaultId) return Promise.resolve();
  if (preparation) return preparation;
  preparation = (async () => {
    perfMark("boot.workspace-start");
    await ensureDbUrl();
    perfMark("boot.workspace-database-ready");
    const projects = getProjects();
    await projects.ensureLoaded();
    perfMark("boot.workspace-projects-ready");
    await Promise.all([
      getNotes().ensureLoaded().then(() => perfMark("boot.workspace-notes-ready")),
      getChat().prewarmForProject(projects.selectedProjectId)
        .then(() => perfMark("boot.workspace-chat-ready")),
    ]);
    perfMark("boot.workspace-ready");
    preparedVaultId = vaultId;
  })().finally(() => { preparation = null; });
  return preparation;
}
