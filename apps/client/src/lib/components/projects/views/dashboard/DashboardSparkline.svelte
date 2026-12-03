<script lang="ts">
  let { values, label }: { values: number[]; label: string } = $props();

  const WIDTH = 80;
  const HEIGHT = 32;

  /** Line through the values, scaled between their lowest and highest so a small change still shows. */
  const line = $derived.by(() => {
    if (values.length < 2) return "";
    const low = Math.min(...values);
    const range = Math.max(Math.max(...values) - low, 1);
    return values
      .map((value, index) => {
        const x = (index / (values.length - 1)) * WIDTH;
        const y = HEIGHT - 2 - ((value - low) / range) * (HEIGHT - 4);
        return `${index === 0 ? "M" : "L"}${x.toFixed(1)},${y.toFixed(1)}`;
      })
      .join("");
  });
</script>

<div class="h-8 w-20 shrink-0" data-app-tooltip={label} role="img" aria-label={label}>
  {#if line}
    <svg class="size-full overflow-visible" viewBox="0 0 {WIDTH} {HEIGHT}" preserveAspectRatio="none" aria-hidden="true">
      <path d="{line}L{WIDTH},{HEIGHT}L0,{HEIGHT}Z" class="fill-muted-foreground/10"></path>
      <path d={line} class="fill-none stroke-muted-foreground" stroke-width="1.5" vector-effect="non-scaling-stroke" stroke-linejoin="round"></path>
    </svg>
  {/if}
</div>
