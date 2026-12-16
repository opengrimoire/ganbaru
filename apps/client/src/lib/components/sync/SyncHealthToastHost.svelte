<script lang="ts">
  import Check from "@lucide/svelte/icons/check";
  import RefreshCwOff from "@lucide/svelte/icons/refresh-cw-off";
  import X from "@lucide/svelte/icons/x";
  import { onMount } from "svelte";
  import { fly } from "svelte/transition";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getSync } from "$lib/stores/sync.svelte";
  import {
    createSyncHealthToastController,
    SYNC_RECOVERED_TOAST_MS,
    SYNC_WARNING_TOAST_MS,
    syncHealth,
    syncUnreachableDevices,
    type SyncHealthToast,
  } from "$lib/sync/health-toast";
  import { syncDeviceGivenName } from "$lib/sync/status";
  import { NOTIFICATIONS_PREVIEW } from "$lib/notifications/preview";

  /*
   * Tells the person, once each time the app opens or comes back, that this device or another one is out of sync,
   * and confirms when sync recovers. The toast is one short line above the bottom bar that hides itself after a few
   * seconds, and a tap anywhere on it closes it sooner. It paints above every page, Settings included.
   */

  const { t } = getLocalization();
  const sync = getSync();

  /** The toast on screen with its message, fixed when it shows so a later status does not rewrite it. */
  let shown = $state<{ toast: SyncHealthToast; message: string } | null>(null);

  function message(toast: SyncHealthToast): string {
    if (toast.kind === "recovered") {
      return toast.problem === "paused" ? t("sync.healthToast.resumed") : t("sync.healthToast.recovered");
    }
    switch (toast.problem) {
      case "paused":
        return t("sync.healthToast.paused");
      case "unreachable":
        return t("sync.healthToast.unreachable");
      case "deviceUnreachable": {
        const devices = syncUnreachableDevices(sync.status);
        if (devices.length !== 1) return t("sync.healthToast.devicesUnreachable", devices.length);
        return t("sync.healthToast.deviceUnreachable", syncDeviceGivenName(devices[0]) ?? t("sync.authority.unnamedDevice"));
      }
      case "updateNeeded":
        return sync.status.versions.thisDevice.length > 0
          ? t("sync.healthToast.updateThisDevice")
          : t("sync.healthToast.updateOtherDevice");
    }
  }

  const controller = createSyncHealthToastController((toast) => {
    shown = { toast, message: message(toast) };
  });

  $effect(() => sync.subscribe());
  $effect(() => {
    controller.observe(syncHealth(sync.status, sync.loaded));
  });

  $effect(() => {
    if (shown === null) return;
    const id = shown.toast.id;
    const timer = setTimeout(
      () => dismiss(id),
      NOTIFICATIONS_PREVIEW ? PREVIEW_STEP_MS : shown.toast.kind === "warning" ? SYNC_WARNING_TOAST_MS : SYNC_RECOVERED_TOAST_MS,
    );
    return () => clearTimeout(timer);
  });

  onMount(() => {
    const followVisibility = (): void => {
      if (document.visibilityState === "visible") controller.foreground();
      else controller.background();
    };
    followVisibility();
    document.addEventListener("visibilitychange", followVisibility);
    return () => {
      document.removeEventListener("visibilitychange", followVisibility);
      controller.dispose();
    };
  });


  /** Temporary design preview: every toast message in turn, each shown long enough to read. */
  const PREVIEW_STEP_MS = 3_500;

  function previewToasts(): { toast: SyncHealthToast; message: string }[] {
    let id = 10_000;
    const warning = (problem: SyncHealthToast["problem"], text: string) => ({
      toast: { id: id++, kind: "warning" as const, problem },
      message: text,
    });
    const recovered = (problem: SyncHealthToast["problem"], text: string) => ({
      toast: { id: id++, kind: "recovered" as const, problem },
      message: text,
    });
    return [
      warning("paused", t("sync.healthToast.paused")),
      warning("unreachable", t("sync.healthToast.unreachable")),
      warning("deviceUnreachable", t("sync.healthToast.deviceUnreachable", "Laptop")),
      warning("deviceUnreachable", t("sync.healthToast.deviceUnreachable", "A device with a rather long given name")),
      warning("deviceUnreachable", t("sync.healthToast.devicesUnreachable", 3)),
      warning("updateNeeded", t("sync.healthToast.updateThisDevice")),
      warning("updateNeeded", t("sync.healthToast.updateOtherDevice")),
      recovered("unreachable", t("sync.healthToast.recovered")),
      recovered("paused", t("sync.healthToast.resumed")),
    ];
  }

  onMount(() => {
    if (!NOTIFICATIONS_PREVIEW) return;
    const steps = previewToasts();
    const timers = steps.map((step, index) => setTimeout(() => {
      shown = step;
    }, 1_500 + index * PREVIEW_STEP_MS));
    return () => timers.forEach(clearTimeout);
  });
  function dismiss(id: number): void {
    if (shown?.toast.id === id) shown = null;
  }
</script>

{#if shown !== null}
  {@const { toast } = shown}
  {#key toast.id}
    <div
      role="status"
      aria-live="polite"
      class="fixed left-1/2 z-85 max-w-[calc(100vw-2rem)] -translate-x-1/2"
      style="bottom: calc(var(--keyboard-inset) + var(--safe-area-bottom) + var(--mobile-bottom-chrome-h) + 0.5rem);"
      transition:fly={{ y: 8, duration: 160 }}
      data-sync-health-toast={toast.kind}
    >
      <button
        type="button"
        class="flex max-w-full items-center gap-2 rounded-full border border-border bg-popover py-1.5 pr-2 pl-3 text-[0.8rem] text-popover-foreground shadow-floating"
        aria-label={`${shown.message}, ${t("common.dismissNotification")}`}
        onclick={() => dismiss(toast.id)}
      >
        {#if toast.kind === "warning"}
          <RefreshCwOff size={14} strokeWidth={2} class="shrink-0 text-muted-foreground" aria-hidden="true" />
        {:else}
          <Check size={14} strokeWidth={2.2} class="shrink-0 text-action-confirm-signal" aria-hidden="true" />
        {/if}
        <span class="min-w-0 truncate">{shown.message}</span>
        <X size={13} strokeWidth={2} class="shrink-0 text-muted-foreground" aria-hidden="true" />
      </button>
    </div>
  {/key}
{/if}
