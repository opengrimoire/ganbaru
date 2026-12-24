<script lang="ts">
  import Link2Off from "@lucide/svelte/icons/link-2-off";
  import Trash2 from "@lucide/svelte/icons/trash";
  import { countProjectNotes } from "$lib/api/notes";
  import { buildAccessView } from "$lib/components/sharing/access-list";
  import { sameScope } from "$lib/components/sharing/scope-codes";
  import { requestPlace } from "$lib/components/sharing/sharing-flow";
  import { requestConfirmation } from "$lib/components/ui/confirmation.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { Project } from "$lib/projects/types";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { getSharing } from "$lib/stores/sharing.svelte";

  /**
   * The actions on the whole project that take effect at once rather than through the settings draft: stopping
   * sharing, which its owner may do from the computer that holds its sharing; and deleting it, which only its managers
   * may do. Stop sharing reads the sharing the Members section opened for this project, and shows its spinner and its
   * error here.
   */
  let {
    project,
    projectEditable,
  }: {
    project: Pick<Project, "id" | "name">;
    /** Whether the viewer manages the project, which deleting it requires. */
    projectEditable: boolean;
  } = $props();

  const projects = useProjects();
  const sharing = getSharing();
  const { t } = getLocalization();
  /** Sharing changes need a computer. */
  const desktopActions = __GANBARU_BUILD_PLATFORM__ !== "android";

  /** The project being deleted and how far that got, `null` when none is. */
  let deletion = $state<{ projectId: string; phase: "asking" | "deleting" | "failed" } | null>(null);
  const deletionPhase = $derived(deletion?.projectId === project.id ? deletion.phase : null);

  /** The sharing read open for this project, `null` while it shows another item or none. */
  const sharingHere = $derived.by(() => {
    const current = sharing.state;
    if (current.phase !== "ready" && current.phase !== "submitting") return null;
    return sameScope(current.target.scope, { kind: "project", rootKey: project.id }) ? current : null;
  });
  const canStop = $derived.by(() => {
    if (!desktopActions || sharingHere === null) return false;
    const view = buildAccessView(sharingHere.access);
    return view.canStopSharing && view.anchoredHere;
  });
  const stopping = $derived(sharingHere !== null && sharing.pending !== null && requestPlace(sharing.pending).kind === "stop");
  const stopFailure = $derived(sharingHere !== null && sharing.failure !== null && requestPlace(sharing.failure.request).kind === "stop" ? sharing.failure : null);

  /**
   * Asks before deleting, naming how many notes go with the project, then deletes it. A count that cannot be read
   * leaves the number out instead of blocking the deletion.
   */
  async function deleteProject(): Promise<void> {
    if (deletion !== null && deletion.phase !== "failed") return;
    const { id, name } = project;
    deletion = { projectId: id, phase: "asking" };
    const notes = await countProjectNotes(id).catch((error: unknown) => {
      console.error("Failed to count the notes of a project", error);
      return null;
    });
    const confirmed = await requestConfirmation({
      title: t("projects.sidebar.deleteProjectTitle", name),
      message: t("projects.sidebar.deleteProjectMessage", notes),
      confirmLabel: t("projects.sidebar.deleteProjectConfirm"),
      danger: true,
    });
    if (!confirmed || !projectEditable || project.id !== id) {
      deletion = null;
      return;
    }
    deletion = { projectId: id, phase: "deleting" };
    try {
      await projects.removeProject(id);
      deletion = null;
    } catch (error) {
      console.error("Failed to delete a project from its settings", error);
      deletion = { projectId: id, phase: "failed" };
    }
  }

  /** Asks before stopping, then stops only while the sharing read still belongs to this project. */
  async function stopSharing(): Promise<void> {
    const target = project.id;
    const confirmed = await requestConfirmation({
      title: t("collaboration.share.confirm.stop"),
      message: t("collaboration.share.confirm.stopMessageProject"),
      confirmLabel: t("collaboration.share.confirm.stopConfirm"),
      danger: true,
    });
    if (!confirmed || !canStop || project.id !== target) return;
    await sharing.submit({ kind: "stopSharing" });
  }
</script>

{#if canStop || stopFailure !== null || projectEditable}
<section class="flex flex-col gap-0.5" data-project-settings-actions>
  <div class="mb-1.5 h-px bg-border/70" aria-hidden="true"></div>
  {#if canStop}
    <button type="button" class="menu-item menu-item-destructive" disabled={sharing.blocked} aria-busy={stopping} data-project-members-stop onclick={() => void stopSharing()}>
      {#if stopping}<Loading layout="inline" delay={0} />{:else}<Link2Off />{/if}
      <span>{t("collaboration.share.stop.action")}</span>
    </button>
  {/if}
  {#if stopFailure !== null}
    <Notice
      message={t(`collaboration.share.error.${stopFailure.error.code}`)}
      onRetry={sharing.canRetry ? () => sharing.retry() : undefined}
      retryLabel={t("collaboration.share.retry")}
      onDismiss={() => sharing.dismissResult()}
      copy={false}
    />
  {/if}
  {#if projectEditable}
    <button type="button" class="menu-item menu-item-destructive" disabled={deletionPhase === "deleting"} aria-busy={deletionPhase === "deleting"} onclick={() => void deleteProject()}>
      {#if deletionPhase === "deleting"}<Loading layout="inline" delay={0} />{:else}<Trash2 />{/if}
      <span>{t("projects.sidebar.deleteProject")}</span>
    </button>
    {#if deletionPhase === "failed"}
      <Notice message={t("projects.sidebar.deleteProjectFailed")} onDismiss={() => (deletion = null)} copy={false} />
    {/if}
  {/if}
</section>
{/if}
