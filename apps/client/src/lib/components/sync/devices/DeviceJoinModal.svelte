<script lang="ts">
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import type { EnrolledDevice } from "$lib/api/sync-devices";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { DeviceJoinStage } from "$lib/sync/add-device-workflow";
  import DeviceTitle from "./DeviceTitle.svelte";
  import PairingModal from "./PairingModal.svelte";

  /**
   * How long the other device may take before the user can stop waiting. It is longer than the 45 seconds a device
   * retries a dropped copy by itself, so the choices do not suggest a problem while it can still recover.
   */
  const LONG_WAIT_MS = 60_000;

  /**
   * The onboarding modal that follows an answered join until the user continues: it waits while the devices connect
   * and this device copies the synced vault, offers a retry when the copy fails, and confirms the new device. A wait for the
   * other device's copy that takes long can be left, since the copy goes on without this screen, or answered with a new code.
   */
  let {
    stage,
    deviceKind,
    deviceLabel,
    onRetry,
    onNewCode,
    onContinue,
  }: {
    stage: DeviceJoinStage;
    deviceKind: EnrolledDevice["kind"];
    deviceLabel: string;
    onRetry: () => void;
    onNewCode: () => void;
    onContinue: () => void;
  } = $props();

  const { t } = getLocalization();
  const quietButtonClass =
    "inline-flex min-h-9 items-center justify-center rounded-md border border-border px-3 text-[0.8rem] font-medium hover:bg-accent disabled:pointer-events-none disabled:opacity-55";
  let continueButton = $state<HTMLButtonElement | null>(null);
  let continued = $state(false);

  /** The kind alone, since every status read makes a new stage. */
  const stageKind = $derived(stage.kind);
  let longWait = $state(false);

  $effect(() => {
    if (stageKind === "added") continueButton?.focus();
  });

  $effect(() => {
    if (stageKind !== "waiting") return;
    const timer = setTimeout(() => { longWait = true; }, LONG_WAIT_MS);
    return () => {
      clearTimeout(timer);
      longWait = false;
    };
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
        {stage.kind === "copying"
          ? t("syncDevices.workingCopy")
          : stage.kind === "waiting"
            ? t("syncDevices.waitingCopy")
            : t("syncDevices.connectingAction")}
      </p>
      {#if longWait}
        <div class="flex flex-wrap justify-center gap-2">
          <button type="button" class={quietButtonClass} disabled={continued} onclick={onNewCode}>
            {t("syncDevices.newCode")}
          </button>
          <button type="button" class={quietButtonClass} disabled={continued} onclick={continueOnboarding}>
            {t("syncDevices.continueWithoutWaiting")}
          </button>
        </div>
      {/if}
    {/if}
  {/if}
</PairingModal>
