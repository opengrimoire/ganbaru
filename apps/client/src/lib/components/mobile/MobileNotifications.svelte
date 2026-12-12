<script lang="ts">
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { FLOATING_WIDTH } from "$lib/components/ui/floating-width";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { mobileBottomBarPanelGeometry } from "$lib/mobile/layout";
  import { safeViewportRect } from "$lib/utils/keep-in-viewport";

  type NotificationsPanelComponent = typeof import("$lib/components/notifications/NotificationsPanel.svelte").default;

  /** The phone's notifications list, which opens above its button in the bottom bar. */
  let {
    anchor,
    NotificationsPanelSurface,
    failure,
    onRetry,
    onClose,
  }: {
    /** The button that opened the list. */
    anchor: HTMLElement;
    /** The list, or null until its code loads. */
    NotificationsPanelSurface: NotificationsPanelComponent | null;
    /** Why the list could not load, or null. */
    failure: string | null;
    onRetry: () => Promise<void> | undefined;
    onClose: () => void;
  } = $props();

  const { t } = getLocalization();
  const panelStyle = $derived.by(() => {
    const viewport = safeViewportRect();
    const trigger = anchor.getBoundingClientRect();
    const geometry = mobileBottomBarPanelGeometry({
      anchorLeft: trigger.left,
      anchorWidth: trigger.width,
      anchorTop: trigger.top,
      desiredWidth: FLOATING_WIDTH.lg,
      desiredHeight: viewport.height,
      viewportLeft: viewport.left,
      viewportWidth: viewport.width,
      viewportTop: viewport.top,
      viewportHeight: viewport.height,
    });
    // The panel grows upward from its bottom edge, so a short list still rests on its button.
    return [
      `left:${Math.round(geometry.left)}px`,
      `top:${Math.round(geometry.bottom)}px`,
      "transform:translateY(-100%)",
      `width:${Math.round(geometry.width)}px`,
      `max-height:${Math.round(geometry.height)}px`,
    ].join(";");
  });
</script>

<button
  type="button"
  class="fixed inset-0 z-75 h-full w-full bg-transparent"
  aria-label={t("common.close")}
  onclick={onClose}
></button>
<div
  role="dialog"
  aria-label={t("notifications.title")}
  class="surface-floating fixed z-75 flex flex-col overflow-hidden"
  style={panelStyle}
  data-mobile-notifications
>
  {#if NotificationsPanelSurface}
    <NotificationsPanelSurface {onClose} />
  {:else}
    <div class="surface-floating-body text-panel">
      {#if failure !== null}
        <Notice
          class="px-2 py-1.5 text-panel-detail"
          message={t("common.viewLoadFailed", t("notifications.title"))}
          copy={failure}
          {onRetry}
        />
      {:else}
        <!-- As tall as the heading and one row, so the panel keeps its height. -->
        <Loading layout="rows" rows={2} />
      {/if}
    </div>
  {/if}
</div>
