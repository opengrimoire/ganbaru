<script lang="ts">
  import { untrack } from "svelte";
  import { revealFocusedTextEntry } from "$lib/mobile/keyboard";
  import { getViewport } from "$lib/stores/viewport.svelte";
  import { carryWelcomeTour, completeWelcomeTour, welcomeTourPending } from "$lib/vault/welcome-tour";
  import MobileFocusOnboarding from "./MobileFocusOnboarding.svelte";
  import MobileAddDeviceOnboarding from "./MobileAddDeviceOnboarding.svelte";
  import MobileWelcomeTour from "./MobileWelcomeTour.svelte";

  /**
   * The Android onboarding after the vault exists: the add device screen, the feature tour, then the access review, as one
   * screen so moving between them never reloads the app. Each stage shows only while it is pending. Adding a device comes first
   * so a phone that joins an existing vault does so before anything else in onboarding writes to the starter vault.
   * Its Back shows disabled, since the vault is already chosen.
   */
  let {
    vaultId,
    tourPending,
    accessPending,
    addDevicePending,
    onComplete,
  }: {
    vaultId: string;
    /** Whether the feature tour still has to show for this vault. */
    tourPending: boolean;
    /** Whether the access review still has to run. */
    accessPending: boolean;
    /** Whether the add device screen still has to show for this vault. */
    addDevicePending: boolean;
    onComplete: () => void | Promise<void>;
  } = $props();

  const viewport = getViewport();

  // The app shell, which keeps the caret above the keyboard everywhere else, is not mounted yet.
  $effect(() => {
    if (!viewport.keyboardOpen) return;
    revealFocusedTextEntry(document, viewport.visibleBottom);
  });

  type Stage = "addDevice" | "tour" | "access";

  /** The vault the tour belongs to, which a synced copy may replace while the add device screen shows. */
  let tourVaultId = $state(untrack(() => vaultId));
  let stage = $state<Stage>(untrack(() => (addDevicePending ? "addDevice" : tourPending ? "tour" : "access")));

  function localStorageOrUndefined(): Storage | undefined {
    try {
      return window.localStorage;
    } catch {
      return undefined;
    }
  }

  function finishAddDevice(activeVaultId: string): void {
    const storage = localStorageOrUndefined();
    carryWelcomeTour(storage, vaultId, activeVaultId);
    tourVaultId = activeVaultId;
    if (welcomeTourPending(storage, activeVaultId)) stage = "tour";
    else afterTour();
  }

  function finishTour(): void {
    completeWelcomeTour(localStorageOrUndefined(), tourVaultId);
    afterTour();
  }

  function afterTour(): void {
    if (accessPending) stage = "access";
    else void onComplete();
  }
</script>

{#if stage === "addDevice"}
  <MobileAddDeviceOnboarding
    {vaultId}
    bootstrapReplicaOnEnroll
    firstUse
    onComplete={finishAddDevice}
  />
{:else if stage === "tour"}
  <MobileWelcomeTour onComplete={finishTour} />
{:else}
  <MobileFocusOnboarding onComplete={() => void onComplete()} />
{/if}
