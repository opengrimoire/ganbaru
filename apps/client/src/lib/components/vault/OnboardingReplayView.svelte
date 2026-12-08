<script lang="ts">
  import { onMount, type Snippet } from "svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { activateIsolatingKeyboardLayer } from "$lib/modal-focus";
  import VaultWelcomeContent from "./VaultWelcomeContent.svelte";

  /**
   * Temporary entry to replay the onboarding tour during development: the welcome tour's animated feature scenes over
   * the whole window, above the app, which stays mounted underneath. The last screen's Continue and Escape call
   * `onClose`; nothing here writes onboarding progress, permissions, preferences, or vault data. Without `frame` it
   * draws the Android onboarding layout; `frame` wraps the tour in a desktop window frame instead, which stays out of
   * this component so the Android build never loads desktop window code.
   */
  let { onClose, frame }: { onClose: () => void; frame?: Snippet<[Snippet]> } = $props();

  const { t } = getLocalization();
  let root = $state<HTMLDivElement | null>(null);

  onMount(() => {
    root?.focus();
    return activateIsolatingKeyboardLayer((event) => {
      if (event.key !== "Escape" || event.defaultPrevented) return false;
      event.preventDefault();
      onClose();
      return true;
    });
  });
</script>

{#snippet content()}
  <VaultWelcomeContent stage="tour" replay last={{ label: t("vaultSetup.continue"), onClick: onClose }} />
{/snippet}

<div bind:this={root} tabindex="-1" role="presentation" class="fixed inset-0 z-130 outline-none">
  {#if frame}
    {@render frame(content)}
  {:else}
    <main
      class="mobile-viewport-height flex w-screen flex-col overflow-hidden bg-background pb-(--safe-area-bottom) pt-(--safe-area-top) text-foreground"
      style="padding-left: var(--safe-area-left); padding-right: var(--safe-area-right);"
    >
      {@render content()}
    </main>
  {/if}
</div>
