<script lang="ts">
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { UndeliveredApproval } from "$lib/stores/invitations.svelte";
  import { writeTextToClipboard } from "$lib/utils/clipboard";

  /**
   * An approval whose invitation could not reach the person. The invitation text stays here with Copy, so it can be
   * sent through any other channel, until the person dismisses it.
   */
  let { entry, onDismiss }: { entry: UndeliveredApproval; onDismiss: () => void } = $props();

  type CopyState = "idle" | "copied" | "failed";

  const { t } = getLocalization();
  let copy = $state<CopyState>("idle");
  let field = $state<HTMLTextAreaElement | null>(null);
  const name = $derived(entry.redeemerName ?? t("collaboration.inbox.approvals.unknownPerson"));

  async function copyText(): Promise<void> {
    try {
      await writeTextToClipboard(entry.text);
      copy = "copied";
    } catch (error) {
      console.warn("[invitations] copying the invitation failed:", error);
      copy = "failed";
      field?.select();
    }
  }
</script>

<li class="flex flex-col gap-2 px-1.5 py-2">
  <p class="text-panel" dir="auto">{t("collaboration.inbox.approvals.undelivered", name)}</p>
  <textarea bind:this={field} class="field min-h-16 font-mono text-panel-detail break-all" readonly value={entry.text} aria-label={entry.title} onfocus={(event) => event.currentTarget.select()}></textarea>
  {#if copy === "failed"}
    <Notice message={t("collaboration.inbox.approvals.copyFailed")} copy={false} />
  {/if}
  <div class="flex justify-end gap-1">
    <button type="button" class="contacts-row-action" onclick={onDismiss}>{t("collaboration.inbox.approvals.dismiss")}</button>
    <button type="button" class="contacts-row-action contacts-row-action-primary" onclick={() => void copyText()}>
      {copy === "copied" ? t("collaboration.inbox.approvals.copied") : t("collaboration.inbox.approvals.copy")}
    </button>
  </div>
</li>
