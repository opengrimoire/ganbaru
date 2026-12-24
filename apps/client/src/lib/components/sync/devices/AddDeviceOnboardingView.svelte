<script lang="ts">
  import type { PairingInvitation, PairingStatus } from "$lib/api/sync-devices";
  import TooltipHost from "$lib/components/ui/TooltipHost.svelte";
  import { welcomeProgress } from "$lib/vault/welcome-steps";
  import OnboardingWindowFrame from "$lib/components/vault/OnboardingWindowFrame.svelte";
  import AddDeviceOnboardingContent from "./AddDeviceOnboardingContent.svelte";

  let {
    vaultId,
    initialInvitation,
    initialStatus,
    onComplete,
  }: {
    vaultId: string;
    initialInvitation: PairingInvitation | null;
    initialStatus: PairingStatus;
    /** Leaves the add device screen with the vault active by then. */
    onComplete: (activeVaultId: string) => void | Promise<void>;
  } = $props();
</script>

<OnboardingWindowFrame class="app-shell">
  <AddDeviceOnboardingContent
    platform="desktop"
    {vaultId}
    {initialInvitation}
    {initialStatus}
    backLocked
    progress={welcomeProgress("addDevice")}
    {onComplete}
  />
  <TooltipHost />
</OnboardingWindowFrame>
