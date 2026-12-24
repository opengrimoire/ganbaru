<script lang="ts">
  import Notice from "$lib/components/ui/Notice.svelte";
  import TooltipHost from "$lib/components/ui/TooltipHost.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { formatWelcomeOpenError } from "$lib/vault/welcome-open-error";
  import OnboardingWindowFrame from "./OnboardingWindowFrame.svelte";
  import VaultWelcomeContent from "./VaultWelcomeContent.svelte";

  /**
   * The desktop feature tour, once the vault is open and the add device screen is done. It starts on the first feature
   * with Back disabled, since adding a device is already settled, and `onComplete` opens the app. A failure to open shows
   * above Continue, which retries it.
   */
  let { onComplete }: { onComplete: () => void | Promise<void> } = $props();

  type Opening = { phase: "idle" } | { phase: "opening" } | { phase: "failed"; cause: unknown };

  const { t } = getLocalization();
  let opening = $state.raw<Opening>({ phase: "idle" });

  async function finish(): Promise<void> {
    if (opening.phase === "opening") return;
    opening = { phase: "opening" };
    try {
      await onComplete();
    } catch (error) {
      console.error("Could not continue after the welcome tour:", error);
      opening = { phase: "failed", cause: error };
    }
  }

  /** Notes loads its author name while the workspace is prepared behind this tour, so a name saved here must reach it. */
  async function refreshNotesAuthor(): Promise<void> {
    const { getNotes } = await import("$lib/stores/notes.svelte");
    await getNotes().refreshLocalAuthor();
  }
</script>

{#snippet openFailure()}
  {#if opening.phase === "failed"}
    {@const message = formatWelcomeOpenError(opening.cause, t)}
    <Notice {message} copy={`${message} ${String(opening.cause)}`} />
  {/if}
{/snippet}

<OnboardingWindowFrame class="app-shell">
  <VaultWelcomeContent
    stage="tour"
    onDisplayNameSaved={refreshNotesAuthor}
    last={{
      label: opening.phase === "failed" ? t("common.retry") : t("vaultSetup.continue"),
      onClick: () => void finish(),
      busy: opening.phase === "opening",
      disabled: opening.phase === "opening",
      arrow: opening.phase !== "failed",
    }}
    lastBackDisabled={opening.phase === "opening"}
    lastSecondary={openFailure}
  />
  <TooltipHost />
</OnboardingWindowFrame>
