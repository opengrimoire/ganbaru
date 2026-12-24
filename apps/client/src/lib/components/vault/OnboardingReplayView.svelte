<script lang="ts">
  import { onMount, type Snippet } from "svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { activateIsolatingKeyboardLayer } from "$lib/modal-focus";
  import MobileOnboardingProgress from "$lib/components/mobile/MobileOnboardingProgress.svelte";
  import { WELCOME_TOUR_STEPS } from "$lib/vault/welcome-steps";
  import VaultWelcomeContent from "./VaultWelcomeContent.svelte";

  /**
   * Temporary entry to replay the onboarding tour during development: the welcome tour over the whole window, above the
   * app, which stays mounted underneath. The last screen's Continue and Escape call `onClose`. Nothing here writes
   * onboarding progress or permissions, but the profile screen edits the saved profile. Without `frame` it draws the
   * Android onboarding layout, with the segmented progress bar at the top instead of the step dots; `frame` wraps the
   * tour in a desktop window frame instead, which stays out of this component so the Android build never loads desktop
   * window code. Its layer sits above the app and below the dialogs and pickers that the screens open outside it.
   */
  let { onClose, frame }: { onClose: () => void; frame?: Snippet<[Snippet]> } = $props();

  const { t } = getLocalization();
  let root = $state<HTMLDivElement | null>(null);
  let step = $state(0);
  const replayCount = WELCOME_TOUR_STEPS.length;

  async function refreshNotesAuthor(): Promise<void> {
    const { getNotes } = await import("$lib/stores/notes.svelte");
    await getNotes().refreshLocalAuthor();
  }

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
  <VaultWelcomeContent stage="tour" replay onDisplayNameSaved={refreshNotesAuthor} last={{ label: t("vaultSetup.continue"), onClick: onClose }} />
{/snippet}

<div bind:this={root} tabindex="-1" role="presentation" data-floating-root class="fixed inset-0 z-78 outline-none">
  {#if frame}
    {@render frame(content)}
  {:else}
    <main
      class="flex h-dvh w-screen flex-col overflow-hidden bg-background pb-(--safe-area-bottom) pt-(--safe-area-top) text-foreground"
      style="padding-left: var(--safe-area-left); padding-right: var(--safe-area-right);"
    >
      <MobileOnboardingProgress stage="tour" screen={step} {replayCount}>
        <VaultWelcomeContent
          stage="tour"
          replay
          onDisplayNameSaved={refreshNotesAuthor}
          bind:step
          showStepDots={false}
          last={{ label: t("vaultSetup.continue"), onClick: onClose }}
        />
      </MobileOnboardingProgress>
    </main>
  {/if}
</div>
