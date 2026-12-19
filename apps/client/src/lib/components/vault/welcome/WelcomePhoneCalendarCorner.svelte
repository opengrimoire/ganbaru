<script lang="ts">
  import Plus from "@lucide/svelte/icons/plus";
  import {
    MOBILE_CALENDAR_CORNER_BUTTON_CLASS,
    MOBILE_CALENDAR_CORNER_GAP_PX,
    MOBILE_CALENDAR_CORNER_INSET_PX,
    MOBILE_POMODORO_RING_PROGRESS_CLASS,
    MOBILE_POMODORO_RING_SIZE,
    MOBILE_POMODORO_RING_TRACK_CLASS,
    MOBILE_POMODORO_SQUARE_OPEN_CLASS,
  } from "$lib/components/mobile/calendar-pomodoro";
  import PomodoroProgressRing from "$lib/components/pomodoro/PomodoroProgressRing.svelte";
  import { cn } from "$lib/utils";

  /**
   * The squares of a phone welcome scene's Calendar, the Focus ring above the create button, drawn in the bottom right
   * corner of the nearest positioned parent as the phone Calendar draws them. The ring is at rest unless the scene
   * gives it a running phase.
   */
  let {
    bottomInset = 0,
    active = false,
    remainingSeconds = 0,
    totalSeconds = 0,
    paused = false,
    pausedPulseAmount = null,
    open = false,
    ringCursor,
  }: {
    /** The height of what covers the parent's bottom edge in pixels, such as the bottom bar. */
    bottomInset?: number;
    /** Whether a Focus phase runs, and its time left and whole length. */
    active?: boolean;
    remainingSeconds?: number;
    totalSeconds?: number;
    /** Whether the phase is paused, and how far its pulse is. */
    paused?: boolean;
    pausedPulseAmount?: number | null;
    /** Whether the ring's menu shows. */
    open?: boolean;
    /** The touch name of the ring, when the scene taps it. */
    ringCursor?: string;
  } = $props();

  const CREATE_ICON_SIZE = 25;
  const CREATE_ICON_STROKE_WIDTH = 2;
</script>

<div
  class="pointer-events-none absolute z-49 flex flex-col items-center"
  style:right={`${MOBILE_CALENDAR_CORNER_INSET_PX}px`}
  style:bottom={`${bottomInset + MOBILE_CALENDAR_CORNER_INSET_PX}px`}
  style:gap={`${MOBILE_CALENDAR_CORNER_GAP_PX}px`}
>
  <span data-cursor={ringCursor} class={cn(MOBILE_CALENDAR_CORNER_BUTTON_CLASS, open && MOBILE_POMODORO_SQUARE_OPEN_CLASS)}>
    <PomodoroProgressRing
      {active}
      {remainingSeconds}
      {totalSeconds}
      {paused}
      {pausedPulseAmount}
      size={MOBILE_POMODORO_RING_SIZE}
      trackClass={MOBILE_POMODORO_RING_TRACK_CLASS}
      progressClass={MOBILE_POMODORO_RING_PROGRESS_CLASS}
    />
  </span>
  <span class={MOBILE_CALENDAR_CORNER_BUTTON_CLASS}>
    <Plus size={CREATE_ICON_SIZE} strokeWidth={CREATE_ICON_STROKE_WIDTH} aria-hidden="true" />
  </span>
</div>
