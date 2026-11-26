<script lang="ts">
  import { untrack } from "svelte";
  import Share2 from "@lucide/svelte/icons/share-2";
  import { loadScopeAccess, normalizeCollaborationError, type CollaborationErrorCode, type ScopeAccess } from "$lib/api/collaboration";
  import ShareDialog from "$lib/components/sharing/ShareDialog.svelte";
  import { offersShareEntry } from "$lib/components/sharing/sharing-flow";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import ProjectSettingsSectionHeading from "./ProjectSettingsSectionHeading.svelte";

  /**
   * The project's Share entry. The Share dialog owns who has access; this section only opens it, and stays hidden
   * where the project can't be shared from this device.
   */
  let {
    projectId,
    projectName,
  }: {
    projectId: string;
    projectName: string;
  } = $props();

  /** One read of the project's access, keyed by the project and a token so a late answer never lands on another project; a reload keeps showing the last answer. */
  type AccessRead =
    | { phase: "loading"; projectId: string; token: number; previous: ScopeAccess | null }
    | { phase: "loaded"; projectId: string; access: ScopeAccess }
    | { phase: "failed"; projectId: string; code: CollaborationErrorCode };

  const { t } = getLocalization();

  let read = $state<AccessRead | null>(null);
  let nextToken = 0;
  let dialogOpen = $state(false);
  let shareButton = $state<HTMLButtonElement | null>(null);

  function load(id: string): void {
    const token = ++nextToken;
    const previous = read?.phase === "loaded" && read.projectId === id ? read.access : null;
    read = { phase: "loading", projectId: id, token, previous };
    loadScopeAccess({ kind: "project", rootKey: id }).then(
      (access) => settle(id, token, { phase: "loaded", projectId: id, access }),
      (error: unknown) => settle(id, token, { phase: "failed", projectId: id, code: normalizeCollaborationError(error).code }),
    );
  }

  function settle(id: string, token: number, next: AccessRead): void {
    if (read?.phase !== "loading" || read.projectId !== id || read.token !== token) return;
    read = next;
  }

  function closeDialog(): void {
    dialogOpen = false;
    load(projectId);
  }

  $effect(() => {
    const id = projectId;
    untrack(() => load(id));
  });

  /** A desktop-only refusal means this device never shares, so the section hides instead of failing. */
  const failure = $derived(read?.phase === "failed" && read.code !== "desktop_only" ? read.code : null);
  const shown = $derived(read?.phase === "loaded" ? read.access : read?.phase === "loading" ? read.previous : null);
  const showEntry = $derived(shown !== null && offersShareEntry(shown));
</script>

{#if showEntry || failure !== null}
  <section class="flex flex-col gap-2">
    <div class="flex items-center justify-between gap-2">
      <ProjectSettingsSectionHeading label={t("projects.settings.members.heading")} />
      {#if showEntry}
        <button
          bind:this={shareButton}
          type="button"
          class="flex min-h-(--control-height) shrink-0 items-center gap-1.5 rounded-md px-1.5 text-[0.733333rem] text-muted-foreground hover:bg-accent hover:text-foreground"
          aria-haspopup="dialog"
          aria-expanded={dialogOpen}
          onclick={() => { dialogOpen = true; }}
        >
          <Share2 size={14} strokeWidth={1.75} />
          <span>{t("collaboration.share.title")}</span>
        </button>
      {/if}
    </div>
    {#if failure !== null}
      <Notice message={t(`collaboration.share.error.${failure}`)} onRetry={() => load(projectId)} retryLabel={t("collaboration.share.retry")} copy={false} />
    {/if}
  </section>
{/if}

{#if dialogOpen}
  <ShareDialog anchor={shareButton} target={{ scope: { kind: "project", rootKey: projectId }, title: projectName }} onClose={closeDialog} />
{/if}
