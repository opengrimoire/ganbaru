<script lang="ts">
  import Bell from "@lucide/svelte/icons/bell";
  import NotificationsPanel from "$lib/components/notifications/NotificationsPanel.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { formatShortcut } from "$lib/keyboard-shortcuts";
  import { getNotifications } from "$lib/stores/notifications.svelte";
  import { getViewport } from "$lib/stores/viewport.svelte";
  import { cn } from "$lib/utils";
  import { anchoredPanelStyle } from "$lib/utils/anchored-panel";
  import { portal } from "$lib/utils/portal";
  import { TITLE_BAR_SHORTCUTS } from "$lib/windows/title-bar-shortcuts";

  /** The title bar's notifications button and the list it opens, which also opens from its shortcut while the button is hidden. */
  let {
    open = $bindable(),
    showButton,
    disabled,
    onOpened,
  }: {
    open: boolean;
    showButton: boolean;
    /** Whether the theme editor holds the window on its preview. */
    disabled: boolean;
    /** Called when the list opens, so the title bar can close its other surfaces. */
    onOpened: () => void;
  } = $props();

  const PANEL_MAX_HEIGHT = 480;
  /** Wider than the shared list width, since each row holds an avatar, a time, and a two-line title beside its detail. */
  const PANEL_WIDTH = 360;

  const { t } = getLocalization();
  const notifications = getNotifications();
  const viewport = getViewport();
  /** What the list hangs from: the button, or the empty spot it leaves while hidden. */
  let anchor = $state<HTMLElement>();

  const label = $derived(t("notifications.open", notifications.unread));
  const panelStyle = $derived.by(() => {
    const { layoutWidth, layoutHeight } = viewport;
    if (!open || !anchor) return "";
    return anchoredPanelStyle({
      triggerRect: anchor.getBoundingClientRect(),
      viewportWidth: layoutWidth,
      viewportHeight: layoutHeight,
      preferredWidth: PANEL_WIDTH,
      preferredMaxHeight: PANEL_MAX_HEIGHT,
      contentHeight: 0,
      horizontalAlign: "end",
    });
  });

  function toggle(): void {
    open = !open;
    if (open) onOpened();
  }
</script>

{#if showButton}
  <button
    bind:this={anchor}
    type="button"
    onclick={toggle}
    {disabled}
    class={cn(
      "relative flex size-7 items-center justify-center rounded-lg text-foreground/68 transition-colors dark:text-white/76",
      disabled ? "cursor-not-allowed opacity-40" : "hover:bg-sidebar-accent",
      open && "bg-sidebar-accent",
    )}
    title={disabled
      ? t("titleBar.theme.disabledWhileEditing")
      : t("titleBar.tab.withShortcut", label, formatShortcut(TITLE_BAR_SHORTCUTS.notifications))}
    aria-label={label}
    aria-haspopup="dialog"
    aria-expanded={open}
  >
    <Bell size={14} strokeWidth={1.5} aria-hidden="true" />
    {#if notifications.unread > 0}
      <span class="absolute top-1 right-1 size-1.5 rounded-full bg-primary" aria-hidden="true"></span>
    {/if}
  </button>
{:else}
  <span bind:this={anchor} class="block h-7 w-0" aria-hidden="true"></span>
{/if}

{#if open}
  <!-- Outside the title bar, which turns the wheel into tab changes and right clicks into its own menu. -->
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div use:portal class="fixed inset-0 z-40" onclick={() => { open = false; }}></div>
  <div
    use:portal
    role="dialog"
    aria-label={t("notifications.title")}
    class="surface-floating z-50 flex flex-col overflow-hidden"
    style={panelStyle}
  >
    <NotificationsPanel onClose={() => { open = false; }} />
  </div>
{/if}
