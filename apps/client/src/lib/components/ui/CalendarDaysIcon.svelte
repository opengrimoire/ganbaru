<script lang="ts">
  /**
   * Calendar glyph with a day count printed in its page, drawn on the Lucide grid so it sits beside Lucide icons.
   * Two-digit counts use a slightly smaller numeral so they stay inside the frame.
   */
  let {
    days,
    size = 22,
    strokeWidth = 1.75,
    class: className = undefined,
  }: {
    days: number;
    size?: number;
    strokeWidth?: number;
    class?: string;
  } = $props();

  const label = $derived(String(days));
  const wide = $derived(label.length > 1);
</script>

<svg
  class={className}
  width={size}
  height={size}
  viewBox="0 0 24 24"
  fill="none"
  stroke="currentColor"
  stroke-width={strokeWidth}
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
  focusable="false"
>
  <rect x="3" y="4.5" width="18" height="17" rx="2.5" />
  <path d="M8 2.5v4M16 2.5v4M3 8.75h18" />
  <text
    x="12"
    y="15.6"
    fill="currentColor"
    stroke="none"
    text-anchor="middle"
    dominant-baseline="central"
    font-size={wide ? 9.25 : 10.5}
    font-weight="700"
    style="font-family: inherit; font-variant-numeric: tabular-nums;"
  >{label}</text>
</svg>
