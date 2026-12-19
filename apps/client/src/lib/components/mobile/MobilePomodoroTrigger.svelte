<script lang="ts">
  import PomodoroProgressRing from "$lib/components/pomodoro/PomodoroProgressRing.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getPomodoro } from "$lib/stores/pomodoro.svelte";
  import { cn } from "$lib/utils";
  import {
    MOBILE_POMODORO_RING_PROGRESS_CLASS,
    MOBILE_POMODORO_RING_SIZE,
    MOBILE_POMODORO_RING_TRACK_CLASS,
    MOBILE_CALENDAR_CORNER_BUTTON_CLASS,
    MOBILE_POMODORO_SQUARE_OPEN_CLASS,
  } from "./calendar-pomodoro";

  /**
   * The phone's Pomodoro square above the Calendar's create button, which shows the run's progress as a ring and opens
   * the Pomodoro menu at its left.
   */
  let {
    open,
    onToggle,
  }: {
    /** Whether the Pomodoro menu shows. */
    open: boolean;
    /** Opens or closes the menu, which places itself beside `anchor`. */
    onToggle: (anchor: HTMLElement) => void;
  } = $props();

  const { t } = getLocalization();
  const pomodoro = getPomodoro();

  const paused = $derived(pomodoro.isActive
    && pomodoro.phase === "focus"
    && !pomodoro.isRunning
    && !pomodoro.suspendedAway
    && !pomodoro.idlePaused);
</script>

<button
  type="button"
  class={cn(
    MOBILE_CALENDAR_CORNER_BUTTON_CLASS,
    open && MOBILE_POMODORO_SQUARE_OPEN_CLASS,
  )}
  aria-label={pomodoro.isActive ? t("titleBar.pomodoro.remaining", pomodoro.formattedTime) : t("titleBar.control.pomodoro")}
  aria-haspopup="menu"
  aria-expanded={open}
  onclick={(event) => onToggle(event.currentTarget)}
  data-mobile-pomodoro-trigger
>
  <PomodoroProgressRing
    active={pomodoro.isActive}
    remainingSeconds={pomodoro.remainingSeconds}
    totalSeconds={pomodoro.totalSecondsForPhase}
    {paused}
    pausedPulseAmount={pomodoro.pausedPulseAmount}
    size={MOBILE_POMODORO_RING_SIZE}
    trackClass={MOBILE_POMODORO_RING_TRACK_CLASS}
    progressClass={MOBILE_POMODORO_RING_PROGRESS_CLASS}
  />
</button>
