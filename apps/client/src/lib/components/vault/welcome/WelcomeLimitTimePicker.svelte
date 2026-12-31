<script lang="ts">
  import Minus from "@lucide/svelte/icons/minus";
  import Plus from "@lucide/svelte/icons/plus";
  import {
    DISTRACTIONS_LIMIT_MINUTE_PRESETS,
    splitDistractionsLimitMinutes,
    stepDistractionsLimitMinutes,
    type DistractionsLimitPeriod,
  } from "$lib/distractions";
  import { getLocalization } from "$lib/i18n/translator.svelte";

  /**
   * A time of a limit set by touch: steps for hours and minutes, and for a daily time also common times as buttons. A
   * weekly time has no such buttons, so that raising it takes one press for each hour.
   */
  let {
    minutes,
    label,
    period = "day",
    optional = false,
    onChange,
  }: {
    /** The time, or `null` for none. */
    minutes: number | null;
    label: string;
    /** The span that the time covers, which bounds it. */
    period?: DistractionsLimitPeriod;
    /** Whether stepping down to zero leaves the limit without this time. */
    optional?: boolean;
    onChange: (minutes: number | null) => void;
  } = $props();

  const { t } = getLocalization();
  const parts = $derived(splitDistractionsLimitMinutes(minutes ?? 0));

  const STEP_BUTTON_CLASS =
    "flex size-11 shrink-0 items-center justify-center rounded-full border border-border text-foreground active:bg-accent disabled:opacity-40";
</script>

{#snippet stepper(unit: "hours" | "minutes", name: string)}
  {@const fewer = stepDistractionsLimitMinutes(minutes, unit, -1, period)}
  {@const more = stepDistractionsLimitMinutes(minutes, unit, 1, period)}
  {@const clears = optional && fewer === null && parts[unit] > 0 && parts[unit === "hours" ? "minutes" : "hours"] === 0}
  <div class="flex min-h-14 items-center gap-2">
    <span class="min-w-0 flex-1 truncate text-base text-foreground">{name}</span>
    <button
      type="button"
      class={STEP_BUTTON_CLASS}
      aria-label={t("vaultSetup.ownLimits.less", name)}
      disabled={fewer === null && !clears}
      onclick={() => { if (fewer !== null || clears) onChange(fewer); }}
    ><Minus size={18} strokeWidth={2} /></button>
    <span class="w-9 text-center text-lg font-medium tabular-nums text-foreground" aria-live="polite">{parts[unit]}</span>
    <button
      type="button"
      class={STEP_BUTTON_CLASS}
      aria-label={t("vaultSetup.ownLimits.more", name)}
      disabled={more === null}
      onclick={() => { if (more !== null) onChange(more); }}
    ><Plus size={18} strokeWidth={2} /></button>
  </div>
{/snippet}

<div role="group" aria-label={label} class="flex flex-col gap-2">
  {#if period === "day"}
    <div class="grid grid-cols-4 gap-2 max-[340px]:grid-cols-2">
      {#each DISTRACTIONS_LIMIT_MINUTE_PRESETS as preset (preset)}
        {@const time = splitDistractionsLimitMinutes(preset)}
        <button
          type="button"
          aria-pressed={preset === minutes}
          class={[
            "min-h-11 rounded-lg border px-1 text-sm leading-tight font-medium",
            preset === minutes ? "border-primary bg-primary/10 text-foreground" : "border-border text-muted-foreground active:bg-accent",
          ]}
          onclick={() => onChange(preset)}
        >{t("vaultSetup.ownLimits.time", time.hours, time.minutes)}</button>
      {/each}
    </div>
  {/if}
  {@render stepper("hours", t("vaultSetup.ownLimits.hours"))}
  {@render stepper("minutes", t("vaultSetup.ownLimits.minutes"))}
</div>
