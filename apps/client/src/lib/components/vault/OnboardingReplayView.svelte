<script lang="ts">
  import { onMount } from "svelte";
  import MobileOnboardingProgress from "$lib/components/mobile/MobileOnboardingProgress.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { activateIsolatingKeyboardLayer } from "$lib/modal-focus";
  import { welcomeReplaySteps } from "$lib/vault/welcome-steps";
  import OnboardingWindowFrame from "./OnboardingWindowFrame.svelte";
  import VaultWelcomeContent from "./VaultWelcomeContent.svelte";

  /**
   * Temporary entry to replay the onboarding tour during development: the welcome tour's animated feature scenes over
   * the whole window, above the app, which stays mounted underneath. The last screen's Continue, Escape, and the
   * desktop close button call `onClose`; nothing here writes onboarding progress, permissions, preferences, or vault
   * data. `mobile` draws the Android onboarding layout instead of the desktop window frame, with its progress bar at the
   * top.
   */
  let { mobile = false, onClose }: { mobile?: boolean; onClose: () => void } = $props();

  const { t } = getLocalization();
  let root = $state<HTMLDivElement | null>(null);
  let step = $state(0);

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

{#snippet content(showStepDots: boolean)}
  <VaultWelcomeContent stage="tour" replay bind:step {showStepDots} last={{ label: t("vaultSetup.continue"), onClick: onClose }} />
{/snippet}

<div bind:this={root} tabindex="-1" role="presentation" class="fixed inset-0 z-130 outline-none">
  {#if mobile}
    <main
      class="mobile-viewport-height flex w-screen flex-col overflow-hidden bg-background pb-(--safe-area-bottom) pt-(--safe-area-top) text-foreground"
      style="padding-left: var(--safe-area-left); padding-right: var(--safe-area-right);"
    >
      <MobileOnboardingProgress stage="tour" screen={step} replayCount={welcomeReplaySteps().length}>
        {@render content(false)}
      </MobileOnboardingProgress>
    </main>
  {:else}
    <OnboardingWindowFrame class="app-shell" {onClose}>
      {@render content(true)}
    </OnboardingWindowFrame>
  {/if}
</div>
