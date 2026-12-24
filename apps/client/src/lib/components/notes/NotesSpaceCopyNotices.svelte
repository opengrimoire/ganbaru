<script lang="ts">
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { formatList } from "$lib/i18n/formatters";
  import type { NotesSpaceCopy, NotesSpaceCopyRefusal } from "$lib/notes/navigation/space-copy";
  import { getNotesSpaceCopy, notesSpaceCopyDoneMessage } from "$lib/stores/notes/space-copy.svelte";

  /**
   * Shows the copy across spaces flow where the person moved the page: progress while the copy and the Trash step run,
   * a failure with a retry only when a retry can change it, a refusal, and where the copy landed. Notices of a flow
   * started in another project wait until that project is open again.
   */
  let { projectId }: { projectId: string | null } = $props();

  const localization = getLocalization();
  const t = localization.t;
  const spaceCopy = getNotesSpaceCopy();
  const flow = $derived(spaceCopy.flow);

  function flowProjectId(copy: NotesSpaceCopy): string | null | undefined {
    if (copy.phase === "idle" || copy.phase === "checking") return undefined;
    return copy.phase === "refused" ? copy.projectId : copy.subject.projectId;
  }

  const shown = $derived(flowProjectId(flow) === projectId);
  const busyOffer = $derived("busyOffer" in flow && flow.busyOffer);

  function refusalMessage(title: string, refusal: NotesSpaceCopyRefusal): string {
    switch (refusal.reason) {
      case "notPermitted":
        return t("notes.spaceCopyRefusedNotPermitted", title);
      case "blockAcrossSpaces":
        return t("notes.spaceCopyRefusedBlock");
      case "checkFailed":
        return refusal.failure.message;
      case "sharedSubpages": {
        const titles = refusal.subpageTitles.map((subpage) => subpage?.trim() || t("notes.untitled"));
        return t("notes.spaceCopyRefusedSharedSubpages", title, formatList(localization.locale, titles), titles.length);
      }
    }
  }
</script>

{#if busyOffer}
  <Notice
    class="shrink-0 px-3 py-2 text-[0.8rem]"
    tone="warning"
    role="status"
    message={t("notes.spaceCopyBusy")}
    copy={false}
    onDismiss={spaceCopy.dismissBusyOffer}
  />
{/if}
{#if shown}
  {#if flow.phase === "copying" || flow.phase === "trashing"}
    <div class="shrink-0 px-3 py-2 text-[0.8rem]">
      <Loading
        layout="inline"
        showLabel
        label={flow.phase === "copying"
          ? t("notes.spaceCopyCopying", flow.subject.title)
          : t("notes.spaceCopyTrashing", flow.subject.title)}
      />
    </div>
  {:else if flow.phase === "copyFailed" || flow.phase === "trashFailed"}
    <Notice
      class="shrink-0 px-3 py-2 text-[0.8rem]"
      message={flow.failure.message}
      copy={flow.failure.detail}
      onRetry={flow.retryable ? spaceCopy.retry : undefined}
      onDismiss={spaceCopy.dismiss}
    />
  {:else if flow.phase === "refused"}
    <Notice
      class="shrink-0 px-3 py-2 text-[0.8rem]"
      message={refusalMessage(flow.title, flow.refusal)}
      copy={flow.refusal.reason === "checkFailed" ? flow.refusal.failure.detail : false}
      onDismiss={spaceCopy.dismiss}
    />
  {:else if flow.phase === "copied"}
    <Notice
      class="shrink-0 px-3 py-2 text-[0.8rem]"
      icon={CircleCheck}
      role="status"
      message={notesSpaceCopyDoneMessage(flow.subject)}
      copy={false}
      onDismiss={spaceCopy.dismiss}
    />
  {/if}
{/if}
