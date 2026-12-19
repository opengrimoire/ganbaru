<script lang="ts" module>
  /** Where the phone's bottom bar can take the person: the Calendar and Projects sections, or a page. */
  export type MobileBarDestination = "calendar" | "projects" | "quickNotes" | "music" | "notifications" | "settings";
</script>

<script lang="ts">
  import type { Component } from "svelte";
  import Bell from "@lucide/svelte/icons/bell";
  import Music from "@lucide/svelte/icons/eighth-notes";
  import Settings from "@lucide/svelte/icons/settings";
  import StickyNote from "@lucide/svelte/icons/sticky-note";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { cn } from "$lib/utils";
  import { workspaceTabKindIcon } from "$lib/workspace-tabs/presentation";

  /**
   * The phone's icon bar along the bottom edge: the Calendar and Projects sections and the Quick notes, Music,
   * notifications, and Settings pages.
   */
  let {
    current,
    visible,
    pagesDisabled,
    musicVisible,
    unreadNotifications,
    onSelect,
    onPrepare,
  }: {
    /** The destination on screen, which the bar marks. */
    current: MobileBarDestination;
    /** Whether the bar shows; the keyboard hides it. */
    visible: boolean;
    /** Whether the Quick notes, Music, and notifications pages wait for the database. */
    pagesDisabled: boolean;
    musicVisible: boolean;
    /** How many notifications are unread, which the bell marks with a dot. */
    unreadNotifications: number;
    onSelect: (destination: MobileBarDestination) => void;
    /** Called when a finger lands on a destination, before the tap ends. */
    onPrepare?: (destination: MobileBarDestination) => void;
  } = $props();

  const { t } = getLocalization();
  /** Each item is as wide as a touch target, and the bar spreads them evenly, so the edges get the same space as the gaps. */
  const itemClass = "group flex h-full w-12 min-w-0 items-center justify-center transition-colors disabled:opacity-40";
  /** A round mark behind each icon, filled while its destination shows. */
  const indicatorClass = "relative grid size-10 place-items-center rounded-full transition-colors";
  /** Matches the top bar's icons, so both bars read at one size. */
  const ICON_SIZE = 19;

  const CalendarIcon = workspaceTabKindIcon("calendar");
  const ProjectsIcon = workspaceTabKindIcon("projects");
</script>

{#snippet destination(
  target: MobileBarDestination,
  label: string,
  Icon: Component<{ size?: number; strokeWidth?: number }>,
  disabled = false,
  marked = false,
)}
  {@const selected = current === target}
  <button
    type="button"
    class={cn(itemClass, selected ? "text-foreground" : "text-muted-foreground")}
    aria-label={label}
    aria-current={selected ? "page" : undefined}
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
      {#if marked}
        <span class="absolute top-2 right-2 size-2 rounded-full bg-primary" aria-hidden="true"></span>
      {/if}
    </span>
  </button>
{/snippet}

<nav
  aria-label={t("mobile.primaryNavigation")}
  class={cn("mobile-primary-navigation h-(--mobile-bottom-nav-h) shrink-0 items-center justify-evenly border-t-[0.5px] border-sidebar-border text-foreground", visible ? "flex" : "hidden")}
  style="background-color: var(--cal-bg);"
>
  {@render destination("calendar", t("titleBar.tab.calendar"), CalendarIcon)}
  {@render destination("projects", t("titleBar.tab.projects"), ProjectsIcon)}
  {@render destination("quickNotes", t("titleBar.control.quickNotes"), StickyNote, pagesDisabled)}
  {#if musicVisible}
    {@render destination("music", t("titleBar.control.music"), Music, pagesDisabled)}
  {/if}
  {@render destination("notifications", t("notifications.open", unreadNotifications), Bell, pagesDisabled, unreadNotifications > 0)}
  {@render destination("settings", t("titleBar.control.settings"), Settings)}
</nav>
