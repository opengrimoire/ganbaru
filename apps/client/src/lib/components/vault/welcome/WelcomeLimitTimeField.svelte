<script lang="ts">
  import { joinDistractionsLimitMinutes, splitDistractionsLimitMinutes } from "$lib/distractions";
  import { getLocalization } from "$lib/i18n/translator.svelte";

  /**
   * Hours and minutes typed on a computer. A value applies when its input is left or Enter is pressed, and a time that
   * is not possible returns to the last one.
   */
  let {
    minutes,
    label,
    optional = false,
    onChange,
  }: {
    /** The daily time, or `null` for none. */
    minutes: number | null;
    label: string;
    /** Whether zero hours and minutes mean no daily time instead of an impossible one. */
    optional?: boolean;
    onChange: (minutes: number | null) => void;
  } = $props();

  const { t } = getLocalization();
  let hoursInput = $state<HTMLInputElement | null>(null);
  let minutesInput = $state<HTMLInputElement | null>(null);

  const parts = $derived(splitDistractionsLimitMinutes(minutes ?? 0));

  const INPUT_CLASS = "w-6 min-w-0 border-0 bg-transparent p-0 text-right text-foreground outline-none";

  /** The whole number an input holds; an empty input is zero and anything else is `null`. */
  function typedNumber(input: HTMLInputElement): number | null {
    const text = input.value.trim();
    if (text === "") return 0;
    return /^\d+$/.test(text) ? Number(text) : null;
  }

  function apply(): void {
    if (!hoursInput || !minutesInput) return;
    const hours = typedNumber(hoursInput);
    const rest = typedNumber(minutesInput);
    const total = hours === null || rest === null ? null : joinDistractionsLimitMinutes(hours, rest);
    const cleared = optional && hours === 0 && rest === 0;
    const next = total ?? (cleared ? null : minutes);
    const shown = splitDistractionsLimitMinutes(next ?? 0);
    hoursInput.value = String(shown.hours);
    minutesInput.value = String(shown.minutes);
    if (next !== minutes) onChange(next);
  }
</script>

{#snippet part(kind: "hours" | "minutes")}
  <input
    bind:this={() => null, (input) => { if (kind === "hours") hoursInput = input; else minutesInput = input; }}
    value={parts[kind]}
    type="text"
    inputmode="numeric"
    maxlength={kind === "hours" ? 2 : 3}
    autocomplete="off"
    aria-label={t(kind === "hours" ? "vaultSetup.ownLimits.hours" : "vaultSetup.ownLimits.minutes")}
    class={INPUT_CLASS}
    onfocus={(event) => event.currentTarget.select()}
    onchange={apply}
  />
{/snippet}

<div role="group" aria-label={label} class="field flex shrink-0 items-center gap-1 text-[0.866667rem] tabular-nums text-muted-foreground">
  {@render part("hours")}
  <span aria-hidden="true">h</span>
  {@render part("minutes")}
  <span aria-hidden="true">min</span>
</div>
