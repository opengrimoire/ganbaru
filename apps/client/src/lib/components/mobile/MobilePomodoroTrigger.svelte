<script lang="ts">
  import PomodoroProgressRing from "$lib/components/pomodoro/PomodoroProgressRing.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getPomodoro } from "$lib/stores/pomodoro.svelte";
  import { cn } from "$lib/utils";

  /**
   * The phone's Pomodoro ring in the Calendar toolbar, which shows the run's progress and opens the Pomodoro menu
   * below itself.
   */
  let {
    open,
    onToggle,
  }: {
    /** Whether the Pomodoro menu shows. */
    open: boolean;
    /** Opens or closes the menu, which places itself under `anchor`. */
    onToggle: (anchor: HTMLElement) => void;
  } = $props();

  const { t } = getLocalization();
  const pomodoro = getPomodoro();
  /** Matches the toolbar's icons, so the ring reads at their size. */
  const RING_SIZE = 19;

  const paused = $derived(pomodoro.isActive
    && pomodoro.phase === "focus"
    && !pomodoro.isRunning
    && !pomodoro.suspendedAway
    && !pomodoro.idlePaused);
</script>

<button
  type="button"
  class={cn(
    "mobile-chrome-button flex w-(--mobile-chrome-column) items-center justify-center text-foreground transition-colors hover:bg-accent",
    open && "bg-accent",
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
    size={RING_SIZE}
    trackClass="stroke-muted-foreground/35"
    progressClass="text-foreground/76 stroke-foreground/76"
  />
</button>
