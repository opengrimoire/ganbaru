<script lang="ts">
  import Download from "@lucide/svelte/icons/download";
  import X from "@lucide/svelte/icons/x";
  import { fly } from "svelte/transition";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { mobileUpdatePromptContent } from "$lib/mobile/update-prompt";
  import { getMobileUpdateManager } from "$lib/stores/mobile-updates.svelte";

  /*
   * Offers a newer version above the bottom bar, once per version, and follows the install the person started. The
   * offer stays beside the Calendar's corner button and under every page; the install paints above them.
   */

  interface Props {
    /** Whether the screen has room for an offer. */
    offerFits: boolean;
    /** Whether Settings is open, whose About section shows the install itself. */
    settingsOpen: boolean;
    /** Whether a decision above the shell keeps the prompt out of reach. */
    inert: boolean;
  }

  let { offerFits, settingsOpen, inert }: Props = $props();

  const { t } = getLocalization();
  const updates = getMobileUpdateManager();
  const content = $derived(mobileUpdatePromptContent({
    promptVersion: updates.promptVersion,
    installPhase: updates.install.phase,
    offerFits,
    installShownElsewhere: settingsOpen && updates.installDetailsShown,
  }));
</script>

{#if content !== null}
  {@const offering = content === "offer"}
  <div
    class={["fixed left-1/2 -translate-x-1/2", offering ? "z-40 max-w-[calc(100vw-9.5rem)]" : "z-85 max-w-[calc(100vw-2rem)]"]}
    style="bottom: calc(var(--keyboard-inset) + var(--safe-area-bottom) + var(--mobile-bottom-chrome-h) + 0.5rem);"
    transition:fly={{ y: 8, duration: 160 }}
    {inert}
  >
    {#if offering && updates.promptVersion !== null}
      <div
        role="status"
        class="flex h-10 max-w-full items-center rounded-full border border-border bg-popover text-[0.866667rem] text-popover-foreground shadow-floating"
      >
        <button
          type="button"
          class="flex h-full min-w-0 items-center gap-2 rounded-l-full pr-1 pl-3.5 font-medium"
          onclick={() => void updates.installOffered()}
        >
          <Download size={15} strokeWidth={2} class="shrink-0" aria-hidden="true" />
          <span class="min-w-0 truncate">{t("updates.updateTo", updates.promptVersion)}</span>
        </button>
        <button
          type="button"
          class="flex h-full w-10 shrink-0 items-center justify-center rounded-r-full text-muted-foreground"
          aria-label={t("updates.dismissNotification")}
          onclick={() => updates.dismissPrompt()}
        >
          <X size={15} strokeWidth={2} aria-hidden="true" />
        </button>
      </div>
    {:else if updates.install.phase === "failed"}
      <div
        role="alert"
        class="surface-floating flex w-max max-w-full items-center gap-1 py-1 pr-1 pl-3.5 text-[0.866667rem] leading-5"
      >
        <span class="min-w-0 wrap-break-word py-1.5">{t(`mobile.settings.installFailed.${updates.install.code}`)}</span>
        <button
          type="button"
          class="h-10 shrink-0 rounded-md px-2.5 font-medium"
          onclick={() => void updates.installLatest()}
        >
          {t("common.retry")}
        </button>
        <button
          type="button"
          class="flex size-10 shrink-0 items-center justify-center rounded-md text-muted-foreground"
          aria-label={t("updates.dismissNotification")}
          onclick={() => updates.dismissPrompt()}
        >
          <X size={15} strokeWidth={2} aria-hidden="true" />
        </button>
      </div>
    {:else if updates.installProgress !== null}
      <div
        role="status"
        class="w-max max-w-full rounded-3xl border border-border bg-popover px-4 py-2 text-center text-[0.866667rem] leading-5 text-popover-foreground shadow-floating"
      >
        {updates.installProgress}
      </div>
    {/if}
  </div>
{/if}
