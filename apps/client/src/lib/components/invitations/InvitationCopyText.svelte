<script lang="ts">
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { writeTextToClipboard } from "$lib/utils/clipboard";

  /**
   * An issued invitation that has not reached the person yet: one line saying it is sent once they are reachable, and
   * the invitation text with Copy, so it can also go through any other channel. The row stays until the invitation
   * arrives.
   */
  let { text, message, label }: { text: string; message: string; label: string } = $props();

  type CopyState = "idle" | "copied" | "failed";

  const { t } = getLocalization();
  let copy = $state<CopyState>("idle");
  let field = $state<HTMLTextAreaElement | null>(null);

  async function copyText(): Promise<void> {
    try {
      await writeTextToClipboard(text);
      copy = "copied";
    } catch (error) {
      console.warn("[invitations] copying the invitation failed:", error);
      copy = "failed";
      field?.select();
    }
  }
</script>

<div class="flex flex-col gap-2">
  <p class="text-panel-detail text-muted-foreground" dir="auto">{message}</p>
  <textarea bind:this={field} class="field min-h-16 font-mono text-panel-detail break-all" readonly value={text} aria-label={label} onfocus={(event) => event.currentTarget.select()}></textarea>
  {#if copy === "failed"}
    <Notice message={t("collaboration.inbox.approvals.copyFailed")} copy={false} />
  {/if}
  <div class="flex justify-end">
    <button type="button" class="contacts-row-action contacts-row-action-primary" onclick={() => void copyText()}>
      {copy === "copied" ? t("collaboration.inbox.approvals.copied") : t("collaboration.inbox.approvals.copy")}
    </button>
  </div>
</div>
