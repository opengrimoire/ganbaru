<script lang="ts">
  import { FLOATING_WIDTH } from "$lib/components/ui/floating-width";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { mobileTopBarPanelGeometry } from "$lib/mobile/layout";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";

  type PomodoroMenuComponent = typeof import("$lib/components/pomodoro/PomodoroMenuContent.svelte").default;

  /** The phone's Pomodoro menu, which opens below the Calendar toolbar ring that opened it. */
  let {
    anchor,
    PomodoroMenuSurface,
    onClose,
  }: {
    /** The ring that opened the menu. */
    anchor: HTMLElement;
    PomodoroMenuSurface: PomodoroMenuComponent;
    onClose: () => void;
  } = $props();

  const { t } = getLocalization();
  let menuStyle = $state("");

  function rootPixelValue(property: string): number {
    const value = Number.parseFloat(getComputedStyle(document.documentElement).getPropertyValue(property));
    return Number.isFinite(value) ? Math.max(0, value) : 0;
  }

  function updatePosition(): void {
    const triggerRect = anchor.getBoundingClientRect();
    const visualViewport = window.visualViewport;
    const safeAreaLeft = rootPixelValue("--safe-area-left");
    const safeAreaRight = rootPixelValue("--safe-area-right");
    const safeAreaTop = rootPixelValue("--safe-area-top");
    const safeAreaBottom = rootPixelValue("--safe-area-bottom");
    const viewportHeight = visualViewport?.height ?? window.innerHeight;
    const geometry = mobileTopBarPanelGeometry({
      anchorLeft: triggerRect.left,
      anchorWidth: triggerRect.width,
      anchorBottom: triggerRect.bottom,
      desiredWidth: FLOATING_WIDTH.sm,
      desiredHeight: viewportHeight,
      viewportLeft: (visualViewport?.offsetLeft ?? 0) + safeAreaLeft,
      viewportWidth: Math.max(0, (visualViewport?.width ?? window.innerWidth) - safeAreaLeft - safeAreaRight),
      viewportTop: (visualViewport?.offsetTop ?? 0) + safeAreaTop,
      viewportHeight: Math.max(0, viewportHeight - safeAreaTop - safeAreaBottom),
    });
    menuStyle = [
      `left:${Math.round(geometry.left)}px`,
      `top:${Math.round(geometry.top)}px`,
      `width:${Math.round(geometry.width)}px`,
      `max-height:${Math.round(geometry.height)}px`,
    ].join(";");
  }

  $effect(() => {
    updatePosition();
    const visualViewport = window.visualViewport;
    window.addEventListener("resize", updatePosition);
    visualViewport?.addEventListener("resize", updatePosition);
    visualViewport?.addEventListener("scroll", updatePosition);
    return () => {
      window.removeEventListener("resize", updatePosition);
      visualViewport?.removeEventListener("resize", updatePosition);
      visualViewport?.removeEventListener("scroll", updatePosition);
    };
  });
</script>

<button
  type="button"
  class="fixed inset-0 z-75 h-full w-full bg-transparent"
  aria-label={t("common.close")}
  onclick={onClose}
></button>
<div
  role="menu"
  class="surface-floating fixed z-75 flex flex-col overflow-hidden"
  style={menuStyle}
  data-mobile-pomodoro-menu
>
  <div use:scrollEdgeFadeAction class="surface-floating-body min-h-0 overflow-y-auto">
    <PomodoroMenuSurface scheduledStart onDismiss={onClose} />
  </div>
</div>
