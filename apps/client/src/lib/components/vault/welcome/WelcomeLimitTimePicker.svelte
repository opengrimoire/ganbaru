<script lang="ts">
  import Minus from "@lucide/svelte/icons/minus";
  import Plus from "@lucide/svelte/icons/plus";
  import {
    DISTRACTIONS_LIMIT_MINUTE_PRESETS,
    splitDistractionsLimitMinutes,
    stepDistractionsLimitMinutes,
  } from "$lib/distractions";
  import { getLocalization } from "$lib/i18n/translator.svelte";

  /** A daily time set by touch: common times as buttons, and steps for any other one. */
  let {
    minutes,
    label,
    onChange,
  }: {
    /** The daily time, or `null` for none. */
    minutes: number | null;
    label: string;
    onChange: (minutes: number) => void;
  } = $props();

  const { t } = getLocalization();
  const parts = $derived(splitDistractionsLimitMinutes(minutes ?? 0));

  const STEP_BUTTON_CLASS =
    "flex size-11 shrink-0 items-center justify-center rounded-full border border-border text-foreground active:bg-accent disabled:opacity-40";
</script>

{#snippet stepper(unit: "hours" | "minutes", name: string)}
  {@const fewer = stepDistractionsLimitMinutes(minutes, unit, -1)}
  {@const more = stepDistractionsLimitMinutes(minutes, unit, 1)}
  <div class="flex min-h-14 items-center gap-2">
    <span class="min-w-0 flex-1 truncate text-base text-foreground">{name}</span>
    <button
      type="button"
      class={STEP_BUTTON_CLASS}
      aria-label={t("vaultSetup.ownLimits.less", name)}
      disabled={fewer === null}
      onclick={() => { if (fewer !== null) onChange(fewer); }}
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
  {@render stepper("hours", t("vaultSetup.ownLimits.hours"))}
  {@render stepper("minutes", t("vaultSetup.ownLimits.minutes"))}
</div>
