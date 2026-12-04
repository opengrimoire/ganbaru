<script lang="ts">
  import Link2Off from "@lucide/svelte/icons/link-2-off";
  import Star from "@lucide/svelte/icons/star";
  import Trash2 from "@lucide/svelte/icons/trash";
  import { buildAccessView } from "$lib/components/sharing/access-list";
  import { sameScope } from "$lib/components/sharing/scope-codes";
  import { requestPlace } from "$lib/components/sharing/sharing-flow";
  import { requestConfirmation } from "$lib/components/ui/confirmation.svelte";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { projectHasLockedSystemIdentity } from "$lib/projects/system-defaults";
  import type { Project } from "$lib/projects/types";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { getSharing } from "$lib/stores/sharing.svelte";

  /**
   * The actions on the whole project that take effect at once rather than through the settings draft: marking it a
   * favorite, which lists it first and is personal; stopping sharing, which its owner may do from the computer that
   * holds its sharing; and deleting it, which only its managers may do. Stop sharing reads the sharing the Members
   * section opened for this project, and shows its spinner and its error here.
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

  let confirmingDelete = $state(false);

  const starred = $derived(projects.isProjectStarred(project.id));
  const deletable = $derived(projectEditable && !projectHasLockedSystemIdentity(project));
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

  function confirmDelete(): void {
    confirmingDelete = false;
    if (!deletable) return;
    void projects.removeProject(project.id).catch((error: unknown) => {
      console.error("Failed to delete a project from its settings", error);
    });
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

<section class="flex flex-col gap-0.5" data-project-settings-actions>
  <div class="mb-1.5 h-px bg-border/70" aria-hidden="true"></div>
  <button
    type="button"
    class="menu-item"
    aria-pressed={starred}
    onclick={() => projects.setProjectStarred(project.id, !starred)}
  >
    <Star class={starred ? "fill-current text-primary" : undefined} />
    <span>{starred ? t("common.removeFromFavorites") : t("common.addToFavorites")}</span>
  </button>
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
  {#if deletable}
    <button type="button" class="menu-item menu-item-destructive" onclick={() => (confirmingDelete = true)}>
      <Trash2 />
      <span>{t("projects.sidebar.deleteProject")}</span>
    </button>
  {/if}
</section>

{#if confirmingDelete}
  <ConfirmDialog
    title={t("projects.sidebar.deleteProjectTitle", project.name)}
    message={t("projects.sidebar.deleteProjectMessage")}
    confirmLabel={t("projects.sidebar.deleteProjectConfirm")}
    cancelLabel={t("common.cancel")}
    onConfirm={confirmDelete}
    onCancel={() => (confirmingDelete = false)}
  />
{/if}
