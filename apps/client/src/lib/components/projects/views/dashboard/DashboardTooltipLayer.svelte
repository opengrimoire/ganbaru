<script lang="ts">
  import type { DashboardTooltip } from "./tooltip.svelte";

  let { tooltip, root }: { tooltip: DashboardTooltip; root: HTMLElement | undefined } = $props();

  /** Space kept between the tooltip and the mark, and between the tooltip and the dashboard edges. */
  const GAP = 8;

  let width = $state(0);
  let height = $state(0);

  /** Centered over the mark, above it when there is room and below it otherwise, kept inside the dashboard. */
  const position = $derived.by(() => {
    const shown = tooltip.shown;
    if (!shown || !root || width === 0 || height === 0) return null;
    const bounds = root.getBoundingClientRect();
    const left = Math.min(Math.max(shown.anchor.x - bounds.left - width / 2, GAP), Math.max(bounds.width - width - GAP, GAP));
    const above = shown.anchor.top - bounds.top - height - GAP;
    const top = above >= GAP ? above : shown.anchor.bottom - bounds.top + GAP;
    return { left, top };
  });
</script>

{#if tooltip.shown}
  <div
    class="surface-floating pointer-events-none absolute top-0 left-0 z-20 max-w-60 px-2.5 py-1.5 text-panel-detail"
    class:invisible={!position}
    style:translate={position ? `${position.left}px ${position.top}px` : undefined}
    bind:clientWidth={width}
    bind:clientHeight={height}
    aria-hidden="true"
  >
    <p class="truncate font-medium">{tooltip.shown.content.title}</p>
    {#each tooltip.shown.content.rows as row, index (index)}
      <p class="flex items-center gap-1.5">
        {#if row.color}<span class="size-2 shrink-0 rounded-sm" style:background-color={row.color}></span>{/if}
        <span class="min-w-0 truncate text-muted-foreground">{row.label}</span>
        <span class="ml-auto shrink-0 pl-3 tabular-nums">{row.value}</span>
      </p>
    {/each}
  </div>
{/if}
