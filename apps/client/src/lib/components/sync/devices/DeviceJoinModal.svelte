<script lang="ts" module>
  /** Where adding a device stands in onboarding once the other device answered. */
  export type DeviceJoinStage =
    | { kind: "connecting" }
    | { kind: "copying" }
    | { kind: "failed"; error: string }
    | { kind: "added" };
</script>

<script lang="ts">
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import type { EnrolledDevice } from "$lib/api/sync-devices";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import DeviceTitle from "./DeviceTitle.svelte";
  import PairingModal from "./PairingModal.svelte";

  /**
   * The onboarding modal that follows an answered join until the user continues: it waits while the devices connect
   * and this device copies the synced vault, offers a retry when the copy fails, and confirms the new device.
   */
  let {
    stage,
    deviceKind,
    deviceLabel,
    onRetry,
    onContinue,
  }: {
    stage: DeviceJoinStage;
    deviceKind: EnrolledDevice["kind"];
    deviceLabel: string;
    onRetry: () => void;
    onContinue: () => void;
  } = $props();

  const { t } = getLocalization();
  let continueButton = $state<HTMLButtonElement | null>(null);
  let continued = $state(false);

  $effect(() => {
    if (stage.kind === "added") continueButton?.focus();
  });

  function continueOnboarding(): void {
    if (continued) return;
    continued = true;
    onContinue();
  }
</script>

<PairingModal labelledBy="device-join-title" initialFocus={() => continueButton}>
  {#if stage.kind === "added"}
    <CircleCheck size={40} strokeWidth={1.6} class="text-primary" aria-hidden="true" />
    <div class="space-y-1" role="status">
      <h2 id="device-join-title" class="text-base font-semibold text-foreground" dir="auto">{t("syncDevices.addedTitle", deviceLabel)}</h2>
      <p class="text-[0.8rem] leading-5 text-muted-foreground">{t("syncDevices.addedDescription")}</p>
    </div>
    <button
      type="button"
      bind:this={continueButton}
      class="inline-flex min-h-9 items-center justify-center gap-1.5 rounded-md bg-primary px-3 text-[0.8rem] font-medium text-primary-foreground hover:bg-primary/90 disabled:pointer-events-none disabled:opacity-55"
      disabled={continued}
      onclick={continueOnboarding}
    >
      {#if continued}<LoaderCircle size={14} class="animate-spin" aria-hidden="true" />{/if}
      {t("syncDevices.continue")}
    </button>
  {:else}
    <DeviceTitle id="device-join-title" kind={deviceKind} label={deviceLabel} />
    {#if stage.kind === "failed"}
      <Notice
        class="w-full justify-center text-[0.8rem] leading-5"
        message={stage.error}
        retryLabel={t("syncDevices.retry")}
        {onRetry}
      />
    {:else}
      <p role="status" class="flex items-center gap-2 text-[0.8rem] text-muted-foreground">
        <LoaderCircle size={16} strokeWidth={1.8} class="animate-spin" aria-hidden="true" />
        {stage.kind === "copying" ? t("syncDevices.workingCopy") : t("syncDevices.connectingAction")}
      </p>
    {/if}
  {/if}
</PairingModal>
