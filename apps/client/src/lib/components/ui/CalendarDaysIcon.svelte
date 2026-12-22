<script lang="ts">
  /**
   * Calendar glyph with a day count printed in its page, drawn on the Lucide grid so it sits beside Lucide icons. It has
   * no header line, which leaves the numeral room to read at toolbar size. Two-digit counts use a slightly smaller
   * numeral so they stay inside the frame.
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
  <rect x="2.5" y="3.75" width="19" height="18" rx="3" />
  <path d="M8 1.75v4M16 1.75v4" />
  <text
    x="12"
    y="13.6"
    fill="currentColor"
    stroke="none"
    text-anchor="middle"
    dominant-baseline="central"
    font-size={wide ? 11 : 13}
    font-weight="600"
    style="font-family: inherit; font-variant-numeric: tabular-nums;"
  >{label}</text>
</svg>
