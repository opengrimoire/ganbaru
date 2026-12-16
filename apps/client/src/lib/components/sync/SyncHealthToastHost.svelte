<script lang="ts">
  import { onMount } from "svelte";
  import ActionToast from "$lib/components/ui/ActionToast.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getSync } from "$lib/stores/sync.svelte";
  import {
    createSyncHealthToastController,
    SYNC_RECOVERED_TOAST_MS,
    SYNC_WARNING_TOAST_MS,
    syncHealth,
    type SyncHealthToast,
  } from "$lib/sync/health-toast";
  import { syncVersionHeadline } from "$lib/sync/status";

  /**
   * Tells the person, once each time the app opens or comes back, that this device or another one is out of sync,
   * and confirms when sync recovers. Each toast hides itself after a few seconds.
   */
  let { onOpenDetails }: { onOpenDetails: () => void } = $props();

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
        return t("sync.halted.paused");
      case "unreachable":
        return t("sync.halted.unreachable");
      case "updateNeeded":
        return syncVersionHeadline(t, sync.status) ?? t("sync.halted.unreachable");
    }
  }

  const controller = createSyncHealthToastController((toast) => {
    shown = { toast, message: message(toast) };
  });

  $effect(() => sync.subscribe());
  $effect(() => {
    controller.observe(syncHealth(sync.status, sync.loaded));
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

  function dismiss(id: number): void {
    if (shown?.toast.id === id) shown = null;
  }

  function openDetails(): void {
    shown = null;
    onOpenDetails();
  }
</script>

{#if shown !== null}
  {@const { toast } = shown}
  {#key toast.id}
    <ActionToast
      message={shown.message}
      class="py-1"
      actionLabel={toast.kind === "warning" ? t("sync.healthToast.details") : undefined}
      onAction={toast.kind === "warning" ? openDetails : undefined}
      durationMs={toast.kind === "warning" ? SYNC_WARNING_TOAST_MS : SYNC_RECOVERED_TOAST_MS}
      onDismiss={() => dismiss(toast.id)}
    />
  {/key}
{/if}
