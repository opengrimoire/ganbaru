<script lang="ts">
  import { onMount } from "svelte";
  import PomodoroProgressRing from "$lib/components/pomodoro/PomodoroProgressRing.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { focusSessionButtonLabel } from "$lib/pomodoro/session-text";
  import type { focusSessionPaused } from "$lib/pomodoro/session-view";
  import type { getFocusSession } from "$lib/stores/focus-session.svelte";
  import { getPomodoro } from "$lib/stores/pomodoro.svelte";
  import { cn } from "$lib/utils";
  import {
    MOBILE_POMODORO_RING_PROGRESS_CLASS,
    MOBILE_POMODORO_RING_SIZE,
    MOBILE_POMODORO_RING_TRACK_CLASS,
    MOBILE_CALENDAR_CORNER_BUTTON_CLASS,
    MOBILE_POMODORO_SQUARE_OPEN_CLASS,
  } from "./calendar-pomodoro";

  /** The session of any device with the functions that describe it, which load after the first screen. */
  interface LoadedSession {
    session: ReturnType<typeof getFocusSession>;
    label: typeof focusSessionButtonLabel;
    paused: typeof focusSessionPaused;
  }

  /**
   * The phone's Pomodoro square above the Calendar's create button, which shows the progress of the session as a ring
   * and opens the Pomodoro menu at its left.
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
  let loaded = $state.raw<LoadedSession | null>(null);
  /** The run of this device until the session of any device loads, so the first screen already draws its ring. */
  const ring = $derived.by(() => {
    if (loaded === null) {
      return {
        active: pomodoro.isActive,
        remainingSeconds: pomodoro.remainingSeconds,
        totalSeconds: pomodoro.totalSecondsForPhase,
        paused: false,
        pausedPulseAmount: 0,
        label: t("titleBar.control.pomodoro"),
      };
    }
    const view = loaded.session.view;
    return {
      active: view.kind === "session",
      remainingSeconds: view.kind === "session" ? view.remainingSeconds : 0,
      totalSeconds: view.kind === "session" ? view.totalSeconds : 0,
      paused: loaded.paused(view),
      pausedPulseAmount: loaded.session.pausedPulseAmount,
      label: loaded.label(t, view),
    };
  });

  onMount(() => {
    let stopped = false;
    let stopFollowing: (() => void) | undefined;
    // The Android startup bundle holds this button, so the session of other devices loads on demand.
    Promise.all([
      import("$lib/stores/focus-session.svelte"),
      import("$lib/pomodoro/session-text"),
      import("$lib/pomodoro/session-view"),
    ])
      .then(([store, text, sessionView]) => {
        if (stopped) return;
        const session = store.getFocusSession();
        stopFollowing = session.follow();
        loaded = { session, label: text.focusSessionButtonLabel, paused: sessionView.focusSessionPaused };
      })
      .catch((error: unknown) => console.warn("Failed to load the Focus session of other devices:", error));
    return () => {
      stopped = true;
      stopFollowing?.();
    };
  });
</script>

<button
  type="button"
  class={cn(
    MOBILE_CALENDAR_CORNER_BUTTON_CLASS,
    open && MOBILE_POMODORO_SQUARE_OPEN_CLASS,
  )}
  aria-label={ring.label}
  aria-haspopup="menu"
  aria-expanded={open}
  onclick={(event) => onToggle(event.currentTarget)}
  data-mobile-pomodoro-trigger
>
  <PomodoroProgressRing
    active={ring.active}
    remainingSeconds={ring.remainingSeconds}
    totalSeconds={ring.totalSeconds}
    paused={ring.paused}
    pausedPulseAmount={ring.pausedPulseAmount}
    size={MOBILE_POMODORO_RING_SIZE}
    trackClass={MOBILE_POMODORO_RING_TRACK_CLASS}
    progressClass={MOBILE_POMODORO_RING_PROGRESS_CLASS}
  />
</button>
