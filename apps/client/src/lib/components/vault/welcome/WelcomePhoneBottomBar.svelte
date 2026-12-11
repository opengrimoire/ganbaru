<script lang="ts" module>
  /** The items of the phone's bottom bar, in the order the phone shell draws them. */
  export const WELCOME_PHONE_BAR_ITEMS = ["calendar", "pomodoro", "projects", "quickNotes", "music", "sync", "settings"] as const;
  export type WelcomePhoneBarItem = (typeof WELCOME_PHONE_BAR_ITEMS)[number];
  /** The destinations a scene can show as the bar's selected item. */
  export type WelcomePhoneBarDestination = Extract<WelcomePhoneBarItem, "calendar" | "projects" | "quickNotes" | "music">;

  /** The bar's height in pixels, as `--mobile-bottom-nav-h` sizes the phone shell's bar. */
  export const WELCOME_PHONE_BOTTOM_BAR_H = 64;
  /** The Pomodoro ring's size and classes, as the phone shell's bar draws it, for a scene's running ring. */
  export const WELCOME_PHONE_RING_SIZE = 19;
  export const WELCOME_PHONE_RING_TRACK_CLASS = "stroke-muted-foreground/35";
  export const WELCOME_PHONE_RING_PROGRESS_CLASS = "text-foreground/76 stroke-foreground/76";
  /** The bar's inline padding in pixels, as its `px-1` draws it. */
  const BAR_INLINE_PADDING_PX = 4;

  /**
   * Where an item of the bar sits along a canvas of `canvasWidth`: its left edge and width, as the bar shares its width
   * evenly between its items.
   */
  export function welcomePhoneBarItemBox(item: WelcomePhoneBarItem, canvasWidth: number): { left: number; width: number } {
    const width = Math.max(0, canvasWidth - 2 * BAR_INLINE_PADDING_PX) / WELCOME_PHONE_BAR_ITEMS.length;
    return { left: BAR_INLINE_PADDING_PX + WELCOME_PHONE_BAR_ITEMS.indexOf(item) * width, width };
  }
</script>

<script lang="ts">
  import type { Component, Snippet } from "svelte";
  import Music from "@lucide/svelte/icons/eighth-notes";
  import RefreshCw from "@lucide/svelte/icons/refresh-cw";
  import Settings from "@lucide/svelte/icons/settings";
  import StickyNote from "@lucide/svelte/icons/sticky-note";
  import PomodoroProgressRing from "$lib/components/pomodoro/PomodoroProgressRing.svelte";
  import { cn } from "$lib/utils";
  import { workspaceTabKindIcon } from "$lib/workspace-tabs/presentation";

  /**
   * A phone welcome scene's bottom bar, drawn as the phone shell draws it: the Calendar, the Pomodoro ring, Projects,
   * Quick notes, Music, Sync, and Settings, with the place on screen marked. Each item carries its name in `cursors`
   * as its touch name, when the scene taps it.
   */
  let {
    current,
    pomodoroActive = false,
    pomodoroOpen = false,
    ring,
    cursors = {},
  }: {
    /** The section or page on screen, which the bar marks. */
    current: WelcomePhoneBarDestination;
    /** Whether Focus runs, which lights the Pomodoro item as the shell does. */
    pomodoroActive?: boolean;
    /** Whether the Pomodoro menu is open above the bar. */
    pomodoroOpen?: boolean;
    /** The running Focus ring, drawn in the Pomodoro item at the bar's icon size; an idle ring shows without it. */
    ring?: Snippet;
    /** The touch names of the items a scene taps. */
    cursors?: Partial<Record<WelcomePhoneBarItem, string>>;
  } = $props();

  /** The bar's item and indicator classes, icon size, and strokes, as the phone shell draws them. */
  const ITEM_CLASS = "flex h-full min-w-0 flex-1 items-center justify-center";
  const INDICATOR_CLASS = "relative grid size-10 place-items-center rounded-full";
  const ICON_SIZE = 19;
  const SELECTED_STROKE_WIDTH = 2;
  const STROKE_WIDTH = 1.7;

  const CalendarIcon = workspaceTabKindIcon("calendar");
  const ProjectsIcon = workspaceTabKindIcon("projects");
</script>

{#snippet destination(item: WelcomePhoneBarItem, Icon: Component<{ size?: number; strokeWidth?: number }>)}
  {@const selected = current === item && !pomodoroOpen}
  <span class={cn(ITEM_CLASS, selected ? "text-foreground" : "text-muted-foreground")}>
    <span data-cursor={cursors[item]} class={cn(INDICATOR_CLASS, selected && "bg-accent")}>
      <Icon size={ICON_SIZE} strokeWidth={selected ? SELECTED_STROKE_WIDTH : STROKE_WIDTH} />
    </span>
  </span>
{/snippet}

<div
  class="flex shrink-0 items-center border-t border-sidebar-border bg-(--cal-bg) px-1 text-foreground"
  style:height={`${WELCOME_PHONE_BOTTOM_BAR_H}px`}
>
  {@render destination("calendar", CalendarIcon)}
  <span class={cn(ITEM_CLASS, pomodoroOpen || pomodoroActive ? "text-foreground" : "text-muted-foreground")}>
    <span data-cursor={cursors.pomodoro} class={cn(INDICATOR_CLASS, pomodoroOpen && "bg-accent")}>
      {#if ring}
        {@render ring()}
      {:else}
        <PomodoroProgressRing
          active={false}
          remainingSeconds={0}
          totalSeconds={0}
          size={WELCOME_PHONE_RING_SIZE}
          trackClass={WELCOME_PHONE_RING_TRACK_CLASS}
          progressClass={WELCOME_PHONE_RING_PROGRESS_CLASS}
        />
      {/if}
    </span>
  </span>
  {@render destination("projects", ProjectsIcon)}
  {@render destination("quickNotes", StickyNote)}
  {@render destination("music", Music)}
  {@render destination("sync", RefreshCw)}
  {@render destination("settings", Settings)}
</div>
