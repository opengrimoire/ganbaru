<script lang="ts">
  import Check from "@lucide/svelte/icons/check";
  import Copy from "@lucide/svelte/icons/copy";
  import { onDestroy } from "svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { writeTextToClipboard } from "$lib/utils/clipboard";
  import { maskCode } from "$lib/utils/masked-code";

  /** A long code to hand over by copying it. It shows only its ends, enough to compare with what was pasted. */
  let { text }: { text: string } = $props();

  const COPY_FEEDBACK_MS = 2_000;
  const { t } = getLocalization();
  let copyState = $state<"idle" | "copied" | "failed">("idle");
  let feedbackTimer: number | undefined;

  async function copyCode(): Promise<void> {
    window.clearTimeout(feedbackTimer);
    try {
      await writeTextToClipboard(text);
    } catch (cause: unknown) {
      console.warn("the code could not be copied", cause);
      copyState = "failed";
      return;
    }
    copyState = "copied";
    feedbackTimer = window.setTimeout(() => { copyState = "idle"; }, COPY_FEEDBACK_MS);
  }

  onDestroy(() => window.clearTimeout(feedbackTimer));
</script>

<div class="flex h-9 w-full items-center gap-2 rounded-md bg-muted ps-3 pe-1">
  <code dir="ltr" class="min-w-0 flex-1 truncate font-mono text-[0.8rem] text-foreground">{maskCode(text)}</code>
  <button
    type="button"
    class="inline-flex h-(--control-height) shrink-0 items-center gap-1.5 rounded-sm px-2 text-[0.8rem] font-medium text-foreground hover:bg-background"
    onclick={() => void copyCode()}
  >
    {#if copyState === "copied"}<Check size={14} aria-hidden="true" />{:else}<Copy size={14} aria-hidden="true" />{/if}
    {copyState === "copied" ? t("syncDevices.codeCopied") : t("syncDevices.copyCode")}
  </button>
</div>
{#if copyState === "failed"}
  <p role="alert" class="text-center text-[0.8rem] leading-5 text-destructive">{t("syncDevices.copyCodeFailed")}</p>
{/if}
