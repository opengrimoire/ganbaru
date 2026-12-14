<script lang="ts">
  /**
   * Soundscape level slider. A centered slider fills from its midpoint, for levels relative to the Music volume;
   * otherwise it fills from the start, for a sound's share of its preset.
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
  class="sound-slider min-w-8 flex-1 disabled:opacity-40"
  style={`--sound-slider-start: ${start}%; --sound-slider-end: ${end}%;`}
  oninput={(event) => onchange(Number(event.currentTarget.value))}
/>
