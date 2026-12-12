<script lang="ts">
  import { untrack } from "svelte";
  import {
    releaseStarterVault,
    type PairingInvitation,
    type PairingStatus,
  } from "$lib/api/sync-devices";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { cn } from "$lib/utils";
  import { completeAddDeviceOnboarding } from "$lib/sync/add-device-onboarding";
  import { getActiveVaultInfo } from "$lib/vault/state";
  import { FIT_SCROLLER_ATTRIBUTE } from "$lib/utils/fit-to-scroller";
  import { WELCOME_COLUMN_CLASS, WELCOME_TOP_PADDING_CLASS } from "$lib/vault/welcome-layout";
  import OnboardingNav, {
    type OnboardingNavNotice,
    type OnboardingNavPrimary,
    type OnboardingNavProgress,
  } from "$lib/components/vault/OnboardingNav.svelte";
  import SyncDevicesPanel from "./SyncDevicesPanel.svelte";

  /**
   * The add device screen of first use, with the shared onboarding navigation at its bottom: its primary action skips
   * the step until a device joins. With `backLocked`, Back shows disabled, for first use, where the screens
   * before it cannot be chosen again. With `progress`, the navigation shows the screen's place among the first-use
   * screens. `onComplete` receives the vault active once the screen is left, which a synced or server copy may have
   * replaced.
   */
  let {
    platform,
    vaultId,
    initialInvitation = null,
    initialStatus = null,
    bootstrapReplicaOnEnroll = false,
    backLocked = false,
    progress,
    onComplete,
  }: {
    platform: "desktop" | "android";
    vaultId: string;
    initialInvitation?: PairingInvitation | null;
    initialStatus?: PairingStatus | null;
    bootstrapReplicaOnEnroll?: boolean;
    backLocked?: boolean;
    progress?: OnboardingNavProgress;
    onComplete: (activeVaultId: string) => void | Promise<void>;
  } = $props();

  const { t } = getLocalization();
  let status = $state<PairingStatus | null>(untrack(() => initialStatus));
  let completing = $state(false);
  let navHeight = $state(0);
  /**
   * Whether skipping the step first asks the user to acknowledge that the vault lives only on this device.
   * Android keeps the vault in app storage, which uninstalling removes; a desktop vault is a folder the user keeps.
   */
  const confirmsSkip = $derived(platform === "android");
  let skipNoticeRequested = $state(false);
  const enrolled = $derived(status?.enrolled === true);
  const skipNotice = $derived<OnboardingNavNotice | null>(
    skipNoticeRequested && !enrolled && !completing
      ? {
        message: t("syncDevices.skipNotice"),
        acknowledgeLabel: t("syncDevices.skipNoticeAcknowledge"),
        onAcknowledge: () => void leave(false),
        onDismiss: () => { skipNoticeRequested = false; },
      }
      : null,
  );
  const readyToContinue = $derived(
    status?.enrolled === true
      && (platform === "desktop"
        || status.replicaReady
        || !bootstrapReplicaOnEnroll),
  );
  /**
   * Skips the step until a device joins; once this device is enrolled, continues as soon as this device holds its copy of the
   * vault, waiting while the copy arrives.
   */
  const primary = $derived<OnboardingNavPrimary>(
    !enrolled
      ? { label: t("syncDevices.skipForNow"), onClick: skipForNow, busy: completing }
      : { label: t("syncDevices.continue"), onClick: () => void leave(true), busy: completing || !readyToContinue },
  );

  function safeStorage(): Storage | undefined {
    try {
      return window.localStorage;
    } catch {
      return undefined;
    }
  }

  /**
   * The vault that is active now, which differs from `vaultId` once a synced or server copy
   * replaced the vault onboarding started with.
   */
  async function activeVaultId(): Promise<string | null> {
    try {
      return (await getActiveVaultInfo())?.vaultId ?? null;
    } catch (error) {
      console.warn("the active vault could not be read after onboarding", error);
      return null;
    }
  }

  function skipForNow(): void {
    if (confirmsSkip) skipNoticeRequested = true;
    else void leave(false);
  }

  async function leave(persistCompletion: boolean): Promise<void> {
    if (completing) return;
    completing = true;
    try {
      if (!persistCompletion) await releaseStarterVault();
      const activeId = persistCompletion ? await activeVaultId() : null;
      await onComplete(activeId ?? vaultId);
      const storage = safeStorage();
      if (storage) {
        completeAddDeviceOnboarding(storage, vaultId);
        if (activeId && activeId !== vaultId) completeAddDeviceOnboarding(storage, activeId);
      }
    } catch (error) {
      completing = false;
      console.error("Failed to leave add device onboarding:", error);
    }
  }
</script>

<div class="@container flex h-full flex-col" style:--onboarding-nav-height="{navHeight}px" data-add-device-onboarding={platform}>
  <!-- The content hangs from the top, so the source choices in the title stay put while the panel below changes height. The title starts
       where every welcome screen has it; a phone keeps the narrower column its steps and camera need. The soft keyboard covers
       the lower part, and the area gains the room to scroll the code field above it. -->
  <section class="onboarding-scroller min-h-0 flex-1 overflow-x-hidden overflow-y-auto" {...{ [FIT_SCROLLER_ATTRIBUTE]: "" }}>
    <div class={platform === "desktop"
      ? cn(WELCOME_COLUMN_CLASS, WELCOME_TOP_PADDING_CLASS, "flex flex-col gap-3 pb-6")
      : cn("mx-auto flex w-full max-w-md flex-col gap-3 px-4 pb-6 min-[560px]:px-8", WELCOME_TOP_PADDING_CLASS)}>
      <SyncDevicesPanel
        {platform}
        {initialInvitation}
        {initialStatus}
        {bootstrapReplicaOnEnroll}
        presentation="onboarding"
        onStatusChange={(next) => { status = next; }}
        onActivated={() => void leave(true)}
        onContinue={() => void leave(true)}
      />
    </div>
  </section>

  <OnboardingNav bind:height={navHeight} {primary} {backLocked} {progress} primaryNotice={skipNotice} />
</div>
