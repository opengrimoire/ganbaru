<script lang="ts">
  /** Avatar of a person in a shared space: their first letter on a color derived from the hue the member directory carries. */
  let {
    name,
    hue,
    size = 26,
  }: {
    name: string;
    /** Hue in degrees, 0 to 359. */
    hue: number;
    size?: number;
  } = $props();

  const initial = $derived(Array.from(name.trim())[0]?.toLocaleUpperCase() ?? "");
</script>

<span
  class="share-avatar"
  style={`width:${size}px;height:${size}px;--share-avatar-hue:${hue};font-size:${Math.round(size * 0.46)}px`}
  aria-hidden="true"
>{initial}</span>

<style>
  .share-avatar {
    display: inline-grid;
    flex: 0 0 auto;
    place-items: center;
    overflow: hidden;
    border-radius: 22%;
    background: oklch(0.55 0.1 var(--share-avatar-hue));
    color: oklch(0.98 0.01 var(--share-avatar-hue));
    font-weight: 600;
    line-height: 1;
  }
</style>
