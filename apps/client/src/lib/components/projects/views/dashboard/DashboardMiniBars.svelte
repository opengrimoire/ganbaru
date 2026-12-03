<script lang="ts" module>
  /** One bar of a compact trend, with the text its tooltip reads. */
  export interface DashboardMiniBar {
    key: string;
    value: number;
    label: string;
  }
</script>

<script lang="ts">
  let { bars }: { bars: DashboardMiniBar[] } = $props();

  const peak = $derived(Math.max(1, ...bars.map((bar) => bar.value)));
</script>

<!-- The latest bar is the current period and carries full color; earlier ones recede. -->
<div class="flex h-8 w-24 shrink-0 items-end gap-0.5" role="list">
  {#each bars as bar, index (bar.key)}
    <div class="flex h-full min-w-0 flex-1 items-end" role="listitem" data-app-tooltip={bar.label} aria-label={bar.label}>
      <span
        class="block w-full rounded-t-sm {index === bars.length - 1 ? 'bg-primary' : 'bg-primary/35'}"
        style:height={bar.value === 0 ? "1px" : `max(2px, ${(bar.value / peak) * 100}%)`}
      ></span>
    </div>
  {/each}
</div>
