<script lang="ts">
  import { fly } from "svelte/transition";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { prefersReducedMotion } from "$lib/utils/smooth-swap";
  import GuideAppIcon from "./GuideAppIcon.svelte";
  import GuideLine from "./GuideLine.svelte";

  /**
   * The notification shade once notifications are allowed: the running timer in the last seconds of a focus, then the
   * alert that the focus ended above the same timer, which counts down the break.
   */
  let { phase, appLabel }: { phase: number; appLabel: string } = $props();

  /** The lengths of the two phases that the timer counts, and what is left of the focus when it appears, in seconds. */
  const FOCUS_SECONDS = 25 * 60;
  const BREAK_SECONDS = 5 * 60;
  const FOCUS_LEFT_SECONDS = 2;

  const { t } = getLocalization();
  const duration = prefersReducedMotion() ? 0 : 400;

  const onBreak = $derived(phase >= 2);
  const total = $derived(onBreak ? BREAK_SECONDS : FOCUS_SECONDS);
  let passed = $state(0);
  const left = $derived(Math.max(0, (onBreak ? BREAK_SECONDS : FOCUS_LEFT_SECONDS) - passed));

  $effect(() => {
    if (phase < 1) return;
    passed = 0;
    const timer = window.setInterval(() => (passed += 1), 1_000);
    return () => window.clearInterval(timer);
  });

  /** A countdown as Android's chronometer shows it, in minutes and seconds. */
  function countdown(seconds: number): string {
    return `${String(Math.floor(seconds / 60)).padStart(2, "0")}:${String(seconds % 60).padStart(2, "0")}`;
  }
</script>

{#snippet header(time: string | null)}
  <div class="flex items-center gap-1.5 text-[0.625rem] text-muted-foreground">
    <GuideAppIcon class="size-3.5" />
    <span class="min-w-0 truncate">{appLabel}</span>
    {#if time !== null}<span class="shrink-0 tabular-nums">{time}</span>{/if}
  </div>
{/snippet}

<div class="flex h-full flex-col gap-2 bg-foreground/4 px-2.5 pt-4">
  <div class="flex items-center justify-between px-1 pb-1">
    <GuideLine class="w-10" />
    <GuideLine class="w-8" />
  </div>
  {#if onBreak}
    <div class="flex flex-col gap-1.5 rounded-2xl bg-card px-3 py-2.5" in:fly|global={{ y: -16, duration }}>
      {@render header(null)}
      <span class="text-xs font-semibold leading-tight text-foreground">{t("pomodoroNotification.focusCompleteTitle")}</span>
      <span class="text-xs leading-tight text-muted-foreground">{t("pomodoroNotification.shortBreakTitle")}</span>
    </div>
  {/if}
  {#if phase >= 1}
    <div class="flex flex-col gap-1.5 rounded-2xl bg-card px-3 py-2.5" in:fly|global={{ y: -16, duration }}>
      {@render header(countdown(left))}
      <span class="text-xs font-semibold leading-tight text-foreground">
        {onBreak ? t("pomodoroNotification.shortBreakTitle") : t("pomodoroNotification.focusTitle")}
      </span>
      <span class="mt-1 block h-1 overflow-hidden rounded-full bg-foreground/10">
        <span class="block h-full rounded-full bg-primary" style:width={`${((total - left) / total) * 100}%`}></span>
      </span>
    </div>
  {/if}
</div>
