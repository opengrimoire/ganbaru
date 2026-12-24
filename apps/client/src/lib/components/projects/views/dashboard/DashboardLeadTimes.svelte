<script lang="ts" module>
  /** One completed task placed by when it was completed and how long it took. */
  export interface DashboardLeadTimeDot {
    taskId: string;
    title: string;
    completedDate: string;
    days: number;
  }
</script>

<script lang="ts">
  import { untrack } from "svelte";
  import { formatDateTime, formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { dashboardAxisTicks, dashboardDateTicks, dashboardDaysFrom } from "$lib/projects/dashboard";
  import {
    DASHBOARD_DATE_LABEL_SPACING,
    DASHBOARD_PLOT_PAD,
    DASHBOARD_Y_LABEL_GAP,
    dashboardDateLabelAnchor,
    measureLabelWidth,
  } from "./axis";
  import { getDashboardTooltip } from "./tooltip.svelte";

  let {
    dots,
    start,
    today,
    median,
    typical,
    summary,
    formatDays,
    onOpen,
  }: {
    dots: DashboardLeadTimeDot[];
    /** First date of the horizontal axis. */
    start: string;
    today: string;
    median: number | null;
    /** Days within which 85% of the tasks were done. */
    typical: number | null;
    summary: string;
    formatDays: (days: number) => string;
    onOpen: (taskId: string) => void;
  } = $props();

  const localization = getLocalization();
  const { t } = localization;
  const tooltip = getDashboardTooltip();
  const owner = Symbol("lead-times");

  /** Distance from a dot within which the pointer picks it. */
  const HIT_RADIUS = 14;

  let width = $state(0);
  let height = $state(0);
  let hover = $state<number | null>(null);
  let svg = $state<SVGSVGElement>();
  let yLabels = $state<SVGGElement>();
  let labelWidth = $state(0);

  const spanDays = $derived(Math.max(dashboardDaysFrom(start, today), 1));
  const ticks = $derived(dashboardAxisTicks(Math.max(0, ...dots.map((dot) => dot.days))));
  const top = $derived(ticks.at(-1) ?? 1);
  const left = $derived(labelWidth + DASHBOARD_Y_LABEL_GAP);
  const plotWidth = $derived(Math.max(width - left - DASHBOARD_PLOT_PAD.right, 1));
  const plotHeight = $derived(Math.max(height - DASHBOARD_PLOT_PAD.top - DASHBOARD_PLOT_PAD.bottom, 1));
  const dateTicks = $derived(dashboardDateTicks(start, today, today, plotWidth / DASHBOARD_DATE_LABEL_SPACING + 1));
  /** Dots in date order, so arrow keys walk through them in time. */
  const placed = $derived(
    [...dots]
      .sort((first, second) => first.completedDate.localeCompare(second.completedDate))
      .map((dot) => ({ dot, x: xAt(dot.completedDate), y: yAt(dot.days) })),
  );
  const hovered = $derived(hover === null ? null : (placed[hover] ?? null));

  $effect(() => {
    void ticks;
    void height;
    labelWidth = measureLabelWidth(yLabels);
  });

  $effect(() => {
    const entry = hovered;
    const bounds = svg?.getBoundingClientRect();
    untrack(() => {
      if (!entry || !bounds) {
        tooltip.hide(owner);
        return;
      }
      tooltip.show(
        owner,
        { x: bounds.left + entry.x, top: bounds.top + entry.y - 5, bottom: bounds.top + entry.y + 5 },
        {
          title: entry.dot.title,
          rows: [
            { label: t("projects.dashboard.timeToDone"), value: formatDays(entry.dot.days), color: "var(--dashboard-done)" },
            { label: t("projects.dashboard.done"), value: dateLabel(entry.dot.completedDate) },
          ],
        },
      );
    });
  });

  $effect(() => () => tooltip.hide(owner));

  function xAt(date: string): number {
    return left + (Math.max(dashboardDaysFrom(start, date), 0) / spanDays) * plotWidth;
  }

  function yAt(days: number): number {
    return DASHBOARD_PLOT_PAD.top + plotHeight - (days / top) * plotHeight;
  }

  function dateLabel(date: string): string {
    return formatDateTime(localization.locale, new Date(`${date}T00:00:00Z`), { month: "short", day: "numeric", timeZone: "UTC" });
  }

  function pointLabel(dot: DashboardLeadTimeDot | undefined): string {
    if (!dot) return "";
    return t("projects.dashboard.leadTimePoint", dot.title, formatDays(dot.days), dateLabel(dot.completedDate));
  }

  /** The dot under the pointer, preferring the nearest within a generous radius. */
  function dotAt(x: number, y: number): number | null {
    let best: number | null = null;
    let bestDistance = HIT_RADIUS;
    placed.forEach((entry, index) => {
      const distance = Math.hypot(entry.x - x, entry.y - y);
      if (distance <= bestDistance) {
        best = index;
        bestDistance = distance;
      }
    });
    return best;
  }

  function pointerPosition(event: PointerEvent | MouseEvent): { x: number; y: number } {
    const bounds = (event.currentTarget as SVGSVGElement).getBoundingClientRect();
    return { x: event.clientX - bounds.left, y: event.clientY - bounds.top };
  }

  function onPointerMove(event: PointerEvent): void {
    const { x, y } = pointerPosition(event);
    hover = dotAt(x, y);
  }

  function onClick(event: MouseEvent): void {
    const { x, y } = pointerPosition(event);
    const index = dotAt(x, y);
    if (index !== null) onOpen(placed[index].dot.taskId);
  }

  function onKeydown(event: KeyboardEvent): void {
    if (placed.length === 0) return;
    if (event.key === "Enter" && hovered) {
      event.preventDefault();
      onOpen(hovered.dot.taskId);
      return;
    }
    const current = hover ?? placed.length - 1;
    const next = event.key === "ArrowLeft" ? current - 1 : event.key === "ArrowRight" ? current + 1 : null;
    if (next === null) return;
    event.preventDefault();
    hover = Math.min(Math.max(next, 0), placed.length - 1);
  }
</script>

<div class="relative size-full min-h-0" bind:clientWidth={width} bind:clientHeight={height}>
  {#if width > 0 && height > 0}
    <svg
      bind:this={svg}
      class="absolute inset-0 size-full outline-none {hovered ? 'cursor-pointer' : ''}"
      role="slider"
      aria-label={summary}
      aria-valuemin={0}
      aria-valuemax={Math.max(placed.length - 1, 0)}
      aria-valuenow={hover ?? Math.max(placed.length - 1, 0)}
      aria-valuetext={pointLabel((hovered ?? placed.at(-1))?.dot)}
      tabindex="0"
      onpointermove={onPointerMove}
      onpointerleave={() => (hover = null)}
      onclick={onClick}
      onkeydown={onKeydown}
      onfocus={() => (hover = placed.length > 0 ? placed.length - 1 : null)}
      onblur={() => (hover = null)}
    >
      <g bind:this={yLabels}>
        {#each ticks as tick (tick)}
          <text x={left - DASHBOARD_Y_LABEL_GAP} y={yAt(tick)} dy="0.32em" text-anchor="end" class="fill-muted-foreground text-panel-detail tabular-nums">{formatNumber(localization.locale, tick)}</text>
        {/each}
      </g>
      {#each ticks as tick (tick)}
        <line x1={left} x2={width - DASHBOARD_PLOT_PAD.right} y1={yAt(tick)} y2={yAt(tick)} class="stroke-border" stroke-width="1"></line>
      {/each}

      {#if median !== null}
        <line x1={left} x2={width - DASHBOARD_PLOT_PAD.right} y1={yAt(median)} y2={yAt(median)} class="stroke-foreground/50" stroke-width="1"></line>
      {/if}
      {#if typical !== null && typical !== median}
        <line x1={left} x2={width - DASHBOARD_PLOT_PAD.right} y1={yAt(typical)} y2={yAt(typical)} class="stroke-foreground/50" stroke-width="1" stroke-dasharray="4 3"></line>
      {/if}

      {#each placed as entry, index (entry.dot.taskId)}
        <circle
          cx={entry.x}
          cy={entry.y}
          r={index === hover ? 5 : 4}
          class="stroke-card {index === hover ? 'fill-(--dashboard-done)' : 'fill-(--dashboard-done)/65'}"
          stroke-width="2"
        ></circle>
      {/each}

      {#each dateTicks as date (date)}
        {@const x = xAt(date)}
        <text {x} y={height - 6} text-anchor={dashboardDateLabelAnchor(x, width)} class="fill-muted-foreground text-panel-detail">{dateLabel(date)}</text>
      {/each}
    </svg>
  {/if}
</div>
