<script lang="ts">
  /**
   * The last tile of an avatar row that counts the people it leaves out, drawn like an avatar showing initials so it
   * reads as one more person slot.
   */
  let {
    label,
    size = 36,
  }: {
    /** Localized count text, such as "+3". */
    label: string;
    size?: number;
  } = $props();
</script>

<span
  class="avatar-count-tile"
  style:width={`${size}px`}
  style:height={`${size}px`}
  style:--avatar-count-font-size={`${Math.max(9, Math.round(size * (label.length > 3 ? 0.28 : 0.34)))}px`}
  aria-hidden="true"
>{label}</span>

<style>
  .avatar-count-tile {
    display: inline-grid;
    flex: 0 0 auto;
    place-items: center;
    overflow: hidden;
    border: 1px solid color-mix(in srgb, var(--border) 72%, transparent);
    border-radius: var(--chat-participant-avatar-radius, 22%);
    background: color-mix(in srgb, var(--foreground) 10%, var(--card));
    color: var(--foreground);
    font-size: var(--avatar-count-font-size);
    font-weight: 700;
    line-height: 1;
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }
</style>
