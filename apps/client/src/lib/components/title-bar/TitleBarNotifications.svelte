<script lang="ts">
  import Bell from "@lucide/svelte/icons/bell";
  import NotificationsPanel from "$lib/components/notifications/NotificationsPanel.svelte";
  import { FLOATING_WIDTH } from "$lib/components/ui/floating-width";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getNotifications } from "$lib/stores/notifications.svelte";
  import { getViewport } from "$lib/stores/viewport.svelte";
  import { cn } from "$lib/utils";
  import { anchoredPanelStyle } from "$lib/utils/anchored-panel";

  /** The title bar's notifications button and the list it opens. */
  let {
    open = $bindable(),
    disabled,
    onOpened,
  }: {
    open: boolean;
    /** Whether the theme editor holds the window on its preview. */
    disabled: boolean;
    /** Called when the list opens, so the title bar can close its other surfaces. */
    onOpened: () => void;
  } = $props();

  const PANEL_MAX_HEIGHT = 480;

  const { t } = getLocalization();
  const notifications = getNotifications();
  const viewport = getViewport();
  let button = $state<HTMLButtonElement>();

  const label = $derived(t("notifications.open", notifications.unread));
  const panelStyle = $derived.by(() => {
    const { layoutWidth, layoutHeight } = viewport;
    if (!open || !button) return "";
    return anchoredPanelStyle({
      triggerRect: button.getBoundingClientRect(),
      viewportWidth: layoutWidth,
      viewportHeight: layoutHeight,
      preferredWidth: FLOATING_WIDTH.lg,
      preferredMaxHeight: PANEL_MAX_HEIGHT,
      contentHeight: 0,
      horizontalAlign: "end",
    });
  });

  /** Keeps the wheel on the list, since the title bar around it turns wheel movement into tab changes. */
  function keepWheel(event: WheelEvent): void {
    event.stopPropagation();
  }

  function toggle(): void {
    open = !open;
    if (open) onOpened();
  }
</script>

<button
  bind:this={button}
  type="button"
  onclick={toggle}
  {disabled}
  class={cn(
    "relative flex size-7 items-center justify-center rounded-lg text-foreground/68 transition-colors dark:text-white/76",
    disabled ? "cursor-not-allowed opacity-40" : "hover:bg-sidebar-accent",
    open && "bg-sidebar-accent",
  )}
  title={disabled ? t("titleBar.theme.disabledWhileEditing") : label}
  aria-label={label}
  aria-haspopup="dialog"
  aria-expanded={open}
>
  <Bell size={14} strokeWidth={1.5} aria-hidden="true" />
  {#if notifications.unread > 0}
    <span class="absolute top-1 right-1 size-1.5 rounded-full bg-primary" aria-hidden="true"></span>
  {/if}
</button>

{#if open}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="fixed inset-0 z-40" onwheel={keepWheel} onclick={() => { open = false; }}></div>
  <div
    role="dialog"
    aria-label={t("notifications.title")}
    class="surface-floating z-50 flex flex-col overflow-hidden"
    style={panelStyle}
    onwheel={keepWheel}
  >
    <NotificationsPanel onClose={() => { open = false; }} />
  </div>
{/if}
