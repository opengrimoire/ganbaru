<script lang="ts" module>
  /** Where the phone's bottom bar can take the person: the Calendar and Projects sections, or a tool page. */
  export type MobileBarDestination = "calendar" | "projects" | "quickNotes" | "music" | "settings";
</script>

<script lang="ts">
  import type { Component } from "svelte";
  import Bell from "@lucide/svelte/icons/bell";
  import Music from "@lucide/svelte/icons/eighth-notes";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import RefreshCwOff from "@lucide/svelte/icons/refresh-cw-off";
  import Settings from "@lucide/svelte/icons/settings";
  import StickyNote from "@lucide/svelte/icons/sticky-note";
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { cn } from "$lib/utils";
  import { workspaceTabKindIcon } from "$lib/workspace-tabs/presentation";
  import type { SyncTriggerSummary } from "$lib/components/sync/devices/SyncDevicesControl.svelte";

  type SyncDevicesControlComponent = typeof import("$lib/components/sync/devices/SyncDevicesControl.svelte").default;

  /**
   * The phone's icon bar along the bottom edge: the Calendar and Projects sections, the Quick notes, Music,
   * and Settings pages, and the Sync and notifications panels that open above it.
   */
  let {
    current,
    visible,
    SyncDevicesControlSurface,
    pagesDisabled,
    musicVisible,
    unreadNotifications,
    notificationsOpen,
    onSelect,
    onPrepare,
    onToggleNotifications,
    onSyncOpened,
  }: {
    /** The destination on screen, which the bar marks. */
    current: MobileBarDestination;
    /** Whether the bar shows; the keyboard hides it while its panels stay mounted. */
    visible: boolean;
    SyncDevicesControlSurface: SyncDevicesControlComponent;
    /** Whether the Quick notes and Music pages and the notifications wait for the database. */
    pagesDisabled: boolean;
    musicVisible: boolean;
    /** How many notifications are unread. */
    unreadNotifications: number;
    notificationsOpen: boolean;
    onSelect: (destination: MobileBarDestination) => void;
    /** Called when a finger lands on a destination or the notifications button, before the tap ends. */
    onPrepare?: (destination: MobileBarDestination | "notifications") => void;
    /** Opens the notifications list above `anchor`, or closes it. */
    onToggleNotifications: (anchor: HTMLElement) => void;
    /** Called when the Sync panel opens, so other panels can close. */
    onSyncOpened: () => void;
  } = $props();

  const { t } = getLocalization();
  const itemClass = "group flex h-full min-w-0 flex-1 items-center justify-center transition-colors disabled:opacity-40";
  /** A round mark behind each icon, filled while its destination or panel shows. */
  const indicatorClass = "relative grid size-10 place-items-center rounded-full transition-colors";
  /** Matches the top bar's icons, so both bars read at one size. */
  const ICON_SIZE = 19;

  let syncButton = $state<HTMLButtonElement | null>(null);
  let syncControl = $state<{ openFrom(anchor: HTMLElement, side: "below" | "above"): void } | null>(null);
  let syncSummary = $state<SyncTriggerSummary | undefined>();
  let syncOpen = $state(false);

  const CalendarIcon = workspaceTabKindIcon("calendar");
  const ProjectsIcon = workspaceTabKindIcon("projects");
  const SyncIcon = $derived(syncSummary?.offline ? RefreshCwOff : RefreshCw);

  function openSync(): void {
    if (syncButton) syncControl?.openFrom(syncButton, "above");
  }
</script>

<!-- An open panel takes the mark from the destination behind it, since it is what the person sees. -->
{#snippet destination(target: MobileBarDestination, label: string, Icon: Component<{ size?: number; strokeWidth?: number }>, disabled = false)}
  {@const selected = current === target && !syncOpen && !notificationsOpen}
  <button
    type="button"
    class={cn(itemClass, selected ? "text-foreground" : "text-muted-foreground")}
    aria-label={label}
    aria-current={current === target ? "page" : undefined}
    {disabled}
    onpointerdown={() => onPrepare?.(target)}
    onclick={() => onSelect(target)}
    data-mobile-bar-item={target}
  >
    <span
      class={cn(indicatorClass, selected ? "bg-accent" : "group-active:bg-accent/60")}
      data-mobile-navigation-indicator={selected || undefined}
    >
      <Icon size={ICON_SIZE} strokeWidth={selected ? 2 : 1.7} />
    </span>
  </button>
{/snippet}

<nav
  aria-label={t("mobile.primaryNavigation")}
  class={cn("mobile-primary-navigation h-(--mobile-bottom-nav-h) shrink-0 items-center border-t border-sidebar-border px-1 text-foreground", visible ? "flex" : "hidden")}
  style="background-color: var(--cal-bg);"
>
  {@render destination("calendar", t("titleBar.tab.calendar"), CalendarIcon)}
  {@render destination("projects", t("titleBar.tab.projects"), ProjectsIcon)}
  {@render destination("quickNotes", t("titleBar.control.quickNotes"), StickyNote, pagesDisabled)}
  {#if musicVisible}
    {@render destination("music", t("titleBar.control.music"), Music, pagesDisabled)}
  {/if}
  <button
    bind:this={syncButton}
    type="button"
    class={cn(itemClass, syncOpen ? "text-foreground" : "text-muted-foreground")}
    aria-label={syncSummary && syncSummary.offline ? `${t("syncDevices.heading")}, ${syncSummary.label}` : t("syncDevices.heading")}
    aria-haspopup="dialog"
    aria-expanded={syncOpen}
    onclick={openSync}
    data-mobile-sync-trigger
  >
    <span class={cn(indicatorClass, syncOpen ? "bg-accent" : "group-active:bg-accent/60")}>
      <SyncIcon size={ICON_SIZE} strokeWidth={syncOpen ? 2 : 1.7} aria-hidden="true" />
      {#if syncSummary?.warning}
        <TriangleAlert
          size={11}
          strokeWidth={2.4}
          class="pointer-events-none absolute right-[calc(50%-0.875rem)] bottom-0.5 rounded-full text-muted-foreground"
          style="background-color: var(--cal-bg);"
          aria-hidden="true"
        />
      {/if}
    </span>
  </button>
  <button
    type="button"
    class={cn(itemClass, notificationsOpen ? "text-foreground" : "text-muted-foreground")}
    aria-label={t("notifications.open", unreadNotifications)}
    aria-haspopup="dialog"
    aria-expanded={notificationsOpen}
    disabled={pagesDisabled}
    onpointerdown={() => onPrepare?.("notifications")}
    onclick={(event) => onToggleNotifications(event.currentTarget)}
    data-mobile-notifications-trigger
  >
    <span class={cn(indicatorClass, notificationsOpen ? "bg-accent" : "group-active:bg-accent/60")}>
      <Bell size={ICON_SIZE} strokeWidth={notificationsOpen ? 2 : 1.7} aria-hidden="true" />
      {#if unreadNotifications > 0}
        <span class="absolute top-2 right-2 size-2 rounded-full bg-primary" aria-hidden="true"></span>
      {/if}
    </span>
  </button>
  {@render destination("settings", t("titleBar.control.settings"), Settings)}
</nav>

<!-- The Sync panel stays mounted while the keyboard hides the bar, and its layer paints above the pages. -->
<div class="relative z-75">
  <SyncDevicesControlSurface
    bind:this={syncControl}
    bind:summary={syncSummary}
    bind:open={syncOpen}
    platform="android"
    presentation="mobile"
    showTrigger={false}
    onOpened={onSyncOpened}
  />
</div>
