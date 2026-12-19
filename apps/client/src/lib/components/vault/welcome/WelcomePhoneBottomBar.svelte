<script lang="ts" module>
  /** The items of the phone's bottom bar, in the order the phone shell draws them. */
  export const WELCOME_PHONE_BAR_ITEMS = ["calendar", "projects", "quickNotes", "music", "notifications", "settings"] as const;
  export type WelcomePhoneBarItem = (typeof WELCOME_PHONE_BAR_ITEMS)[number];
  /** The destinations a scene can show as the bar's selected item. */
  export type WelcomePhoneBarDestination = Extract<WelcomePhoneBarItem, "calendar" | "projects" | "quickNotes" | "music">;

  /** The bar's height in pixels, as `--mobile-bottom-nav-h` sizes the phone shell's bar. */
  export const WELCOME_PHONE_BOTTOM_BAR_H = 64;
</script>

<script lang="ts">
  import type { Component } from "svelte";
  import Bell from "@lucide/svelte/icons/bell";
  import Music from "@lucide/svelte/icons/eighth-notes";
  import Settings from "@lucide/svelte/icons/settings";
  import StickyNote from "@lucide/svelte/icons/sticky-note";
  import { cn } from "$lib/utils";
  import { workspaceTabKindIcon } from "$lib/workspace-tabs/presentation";

  /**
   * A phone welcome scene's bottom bar, drawn as the phone shell draws it: the Calendar, Projects, Quick notes, Music,
   * Notifications, and Settings, with the place on screen marked. Each item carries its name in `cursors` as its touch
   * name, when the scene taps it.
   */
  let {
    current,
    cursors = {},
  }: {
    /** The section or page on screen, which the bar marks. */
    current: WelcomePhoneBarDestination;
    /** The touch names of the items a scene taps. */
    cursors?: Partial<Record<WelcomePhoneBarItem, string>>;
  } = $props();

  /** The bar's item and indicator classes, icon size, and strokes, as the phone shell draws them. */
  const ITEM_CLASS = "flex h-full w-12 min-w-0 items-center justify-center";
  const INDICATOR_CLASS = "relative grid size-10 place-items-center rounded-full";
  const ICON_SIZE = 19;
  const SELECTED_STROKE_WIDTH = 2;
  const STROKE_WIDTH = 1.7;

  const CalendarIcon = workspaceTabKindIcon("calendar");
  const ProjectsIcon = workspaceTabKindIcon("projects");
</script>

{#snippet destination(item: WelcomePhoneBarItem, Icon: Component<{ size?: number; strokeWidth?: number }>)}
  {@const selected = current === item}
  <span class={cn(ITEM_CLASS, selected ? "text-foreground" : "text-muted-foreground")}>
    <span data-cursor={cursors[item]} class={cn(INDICATOR_CLASS, selected && "bg-accent")}>
      <Icon size={ICON_SIZE} strokeWidth={selected ? SELECTED_STROKE_WIDTH : STROKE_WIDTH} />
    </span>
  </span>
{/snippet}

<div
  class="flex shrink-0 items-center justify-evenly border-t-[0.5px] border-sidebar-border bg-(--cal-bg) text-foreground"
  style:height={`${WELCOME_PHONE_BOTTOM_BAR_H}px`}
>
  {@render destination("calendar", CalendarIcon)}
  {@render destination("projects", ProjectsIcon)}
  {@render destination("quickNotes", StickyNote)}
  {@render destination("music", Music)}
  {@render destination("notifications", Bell)}
  {@render destination("settings", Settings)}
</div>
