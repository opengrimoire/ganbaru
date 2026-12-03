<script lang="ts" module>
  /** One day of a sparkline, with what its tooltip reads. */
  export interface DashboardSparkPoint {
    date: string;
    value: number;
    label: string;
  }
</script>

<script lang="ts">
  import { untrack } from "svelte";
  import { getDashboardTooltip } from "./tooltip.svelte";

  let { points, valueLabel, format, label }: {
    points: DashboardSparkPoint[];
    format: (value: number) => string;
    /** Name of the value in the tooltip, such as "Open". */
    valueLabel: string;
    /** What the whole line shows, read by assistive technology. */
    label: string;
  } = $props();

  /** Room kept above and below the line so the hover dot stays whole. */
  const INSET = 4;

  const tooltip = getDashboardTooltip();
  const owner = Symbol("sparkline");

  let width = $state(0);
  let height = $state(0);
  let hover = $state<number | null>(null);
  let svg = $state<SVGSVGElement>();

  /** Scaled between the lowest and highest values so a small change still shows. */
  const scale = $derived.by(() => {
    const values = points.map((point) => point.value);
    const low = Math.min(...values);
    return { low, range: Math.max(Math.max(...values) - low, 1) };
  });
  const coordinates = $derived(points.map((point, index) => ({ x: xAt(index), y: yAt(point.value) })));
  const line = $derived(coordinates.map(({ x, y }, index) => `${index === 0 ? "M" : "L"}${x.toFixed(1)},${y.toFixed(1)}`).join(""));

  $effect(() => {
    const index = hover;
    const bounds = svg?.getBoundingClientRect();
    untrack(() => {
      const point = index === null ? null : points[index];
      const coordinate = index === null ? null : coordinates[index];
      if (!point || !coordinate || !bounds) {
        tooltip.hide(owner);
        return;
      }
      tooltip.show(
        owner,
        { x: bounds.left + coordinate.x, top: bounds.top + coordinate.y - INSET, bottom: bounds.top + coordinate.y + INSET },
        { title: point.label, rows: [{ label: valueLabel, value: format(point.value), color: "var(--muted-foreground)" }] },
      );
    });
  });

  $effect(() => () => tooltip.hide(owner));

  function xAt(index: number): number {
    return points.length < 2 ? width : (index / (points.length - 1)) * width;
  }

  function yAt(value: number): number {
    return height - INSET - ((value - scale.low) / scale.range) * (height - INSET * 2);
  }

  function onPointerMove(event: PointerEvent): void {
    if (!svg || points.length === 0) return;
    const x = event.clientX - svg.getBoundingClientRect().left;
    hover = Math.min(Math.max(Math.round((x / Math.max(width, 1)) * (points.length - 1)), 0), points.length - 1);
  }
</script>

<div class="h-12 min-w-16 flex-1" bind:clientWidth={width} bind:clientHeight={height} role="img" aria-label={label}>
  {#if points.length > 1 && width > 0 && height > 0}
    <svg bind:this={svg} class="size-full overflow-visible" onpointermove={onPointerMove} onpointerleave={() => (hover = null)} aria-hidden="true">
      <path d="{line}L{width},{height}L0,{height}Z" class="fill-muted-foreground/10"></path>
      <path d={line} class="fill-none stroke-muted-foreground" stroke-width="1.5" stroke-linejoin="round"></path>
      {#if hover !== null && coordinates[hover]}
        <line x1={coordinates[hover].x} x2={coordinates[hover].x} y1="0" y2={height} class="stroke-foreground/30" stroke-width="1"></line>
        <circle cx={coordinates[hover].x} cy={coordinates[hover].y} r="3.5" class="fill-muted-foreground stroke-card" stroke-width="2"></circle>
      {/if}
    </svg>
  {/if}
</div>
