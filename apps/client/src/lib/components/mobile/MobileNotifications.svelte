<script lang="ts">
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import RefreshCwOff from "@lucide/svelte/icons/refresh-cw-off";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import type { SyncTriggerSummary } from "$lib/components/sync/devices/SyncDevicesControl.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { cn } from "$lib/utils";

  type NotificationsPanelComponent = typeof import("$lib/components/notifications/NotificationsPanel.svelte").default;

  /**
   * The phone's notifications page, with the sync button at the end of its header, so the page that lists what
   * waits for the person also shows at a glance whether this device syncs.
   */
  let {
    NotificationsPanelSurface,
    syncSummary,
    syncOpen,
    onOpenSync,
    onClose,
  }: {
    NotificationsPanelSurface: NotificationsPanelComponent;
    /** What the sync button shows, or undefined until the sync control reports it. */
    syncSummary: SyncTriggerSummary | undefined;
    /** Whether the sync panel is open, which the button marks. */
    syncOpen: boolean;
    /** Opens the sync panel below `anchor`. */
    onOpenSync: (anchor: HTMLElement) => void;
    onClose: () => void;
  } = $props();

  const { t } = getLocalization();
  const SyncIcon = $derived(syncSummary?.offline ? RefreshCwOff : RefreshCw);
</script>

{#snippet syncButton()}
  <button
    type="button"
    class={cn(
      "relative flex min-h-12 min-w-12 shrink-0 items-center justify-center rounded-xl transition-colors active:bg-accent",
      syncOpen ? "bg-accent text-foreground" : syncSummary?.offline ? "text-muted-foreground" : "text-foreground",
    )}
    aria-label={syncSummary?.label ?? t("syncDevices.heading")}
    aria-haspopup="dialog"
    aria-expanded={syncOpen}
    onclick={(event) => onOpenSync(event.currentTarget)}
    data-mobile-sync-trigger
  >
    <SyncIcon size={20} strokeWidth={syncOpen ? 2 : 1.7} aria-hidden="true" />
    {#if syncSummary?.warning}
      <TriangleAlert
        size={11}
        strokeWidth={2.4}
        class="pointer-events-none absolute right-2.5 bottom-2.5 rounded-full text-muted-foreground"
        style="background-color: var(--cal-bg);"
        aria-hidden="true"
      />
    {/if}
  </button>
{/snippet}

<section class="flex h-full w-full flex-col overflow-hidden text-foreground" aria-label={t("notifications.title")} data-mobile-notifications>
  <NotificationsPanelSurface mobileLayout headerEnd={syncButton} {onClose} />
</section>
