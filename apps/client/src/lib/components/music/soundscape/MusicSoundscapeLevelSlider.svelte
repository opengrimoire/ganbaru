<script lang="ts">
  /**
   * Soundscape level slider. A centered slider fills from its midpoint, for levels relative to the Music volume, and
   * marks its value with a thumb because nothing is filled at 0%; otherwise it fills from the start, for a sound's
   * share of its preset.
   */
  let {
    id,
    label,
    value,
    min,
    max,
    step = 5,
    centered = false,
    disabled = false,
    valueText,
    describedBy,
    onchange,
  }: {
    id: string;
    label: string;
    value: number;
    min: number;
    max: number;
    step?: number;
    centered?: boolean;
    disabled?: boolean;
    valueText: string;
    describedBy?: string;
    onchange: (value: number) => void;
  } = $props();
  const position = $derived(max > min ? ((Math.min(max, Math.max(min, value)) - min) / (max - min)) * 100 : 0);
  const start = $derived(centered ? Math.min(50, position) : 0);
  const end = $derived(centered ? Math.max(50, position) : position);
</script>

<input
  {id}
  type="range"
  {min}
  {max}
  {step}
  {value}
  {disabled}
  aria-label={label}
  aria-valuetext={valueText}
  aria-describedby={describedBy}
  class={["sound-slider min-w-8 flex-1 disabled:opacity-40", centered && "centered-level"]}
  style={`--sound-slider-start: ${start}%; --sound-slider-end: ${end}%;`}
  oninput={(event) => onchange(Number(event.currentTarget.value))}
/>

<style>
  .centered-level::-webkit-slider-thumb {
    width: var(--sound-slider-hit-height);
    height: var(--sound-slider-hit-height);
    margin-top: calc((var(--sound-slider-track-height) - var(--sound-slider-hit-height)) / 2);
    border: 0;
    border-radius: 999px;
    background: var(--sound-slider-fill-color);
  }

  .centered-level::-moz-range-thumb {
    width: var(--sound-slider-hit-height);
    height: var(--sound-slider-hit-height);
    border: 0;
    border-radius: 999px;
    background: var(--sound-slider-fill-color);
  }
</style>
