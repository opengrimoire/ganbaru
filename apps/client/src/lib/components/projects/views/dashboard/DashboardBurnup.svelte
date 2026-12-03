<script lang="ts">
  import { untrack } from "svelte";
  import { formatDateTime, formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import {
    dashboardAxisTicks,
    dashboardDateTicks,
    dashboardDaysFrom,
    type DashboardBurnupPoint,
    type DashboardForecast,
  } from "$lib/projects/dashboard";
  import {
    DASHBOARD_DATE_LABEL_SPACING,
    DASHBOARD_PLOT_PAD,
    DASHBOARD_Y_LABEL_GAP,
    dashboardDateLabelAnchor,
    measureLabelWidth,
  } from "./axis";
  import { getDashboardTooltip, type DashboardTooltipContent } from "./tooltip.svelte";

  let {
    points,
    forecast,
    summary,
  }: {
    /** Cumulative scope and done, oldest first, the last on today. */
    points: DashboardBurnupPoint[];
    forecast: DashboardForecast;
    /** What the chart shows, read by assistive technology. */
    summary: string;
  } = $props();

  const localization = getLocalization();
  const { t } = localization;
  const tooltip = getDashboardTooltip();
  const owner = Symbol("burnup");

  let width = $state(0);
  let height = $state(0);
  let hover = $state<number | null>(null);
  let svg = $state<SVGSVGElement>();
  let yLabels = $state<SVGGElement>();
  let labelWidth = $state(0);

  const start = $derived(points[0]?.date ?? "");
  const last = $derived(points.at(-1));
  const spanDays = $derived(points.length > 1 && last ? Math.max(dashboardDaysFrom(start, last.date), 1) : 1);
  /** Days of projection drawn past today: through the forecast end, but never more than a third of the span. */
  const projectionDays = $derived(forecast.kind === "date" ? Math.min(forecast.days, Math.ceil(spanDays / 3)) : 0);
  const projected = $derived.by(() => {
    if (forecast.kind !== "date" || !last || projectionDays === 0) return null;
    return {
      done: last.done + forecast.completedPerDay * projectionDays,
      scope: last.scope + forecast.createdPerDay * projectionDays,
    };
  });
  const domainDays = $derived(spanDays + projectionDays);
  const ticks = $derived(dashboardAxisTicks(Math.max(0, ...points.map((point) => point.scope), projected?.scope ?? 0)));
  const top = $derived(ticks.at(-1) ?? 1);
  const left = $derived(labelWidth + DASHBOARD_Y_LABEL_GAP);
  const plotWidth = $derived(Math.max(width - left - DASHBOARD_PLOT_PAD.right, 1));
  const plotHeight = $derived(Math.max(height - DASHBOARD_PLOT_PAD.top - DASHBOARD_PLOT_PAD.bottom, 1));
  const xs = $derived(points.map((point) => xAt(start ? dashboardDaysFrom(start, point.date) : 0)));
  const todayX = $derived(xs.at(-1) ?? left);
  const dateTicks = $derived(
    start && last
      ? dashboardDateTicks(start, shiftDate(last.date, projectionDays), last.date, plotWidth / DASHBOARD_DATE_LABEL_SPACING + 1)
      : [],
  );

  const doneLine = $derived(path(points.map((point, index) => [xs[index], yAt(point.done)])));
  const scopeLine = $derived(path(points.map((point, index) => [xs[index], yAt(point.scope)])));
  const doneArea = $derived(points.length > 1 ? `${doneLine}L${todayX},${yAt(0)}L${xs[0]},${yAt(0)}Z` : "");
  const openBand = $derived(
    points.length > 1
      ? `${scopeLine}${points
          .map((point, index) => [xs[index], yAt(point.done)] as const)
          .reverse()
          .map(([x, y]) => `L${x},${y}`)
          .join("")}Z`
      : "",
  );
  const projectionEndX = $derived(xAt(spanDays + projectionDays));
  const hovered = $derived(hover === null ? null : (points[hover] ?? null));

  $effect(() => {
    void ticks;
    void height;
    labelWidth = measureLabelWidth(yLabels);
  });

  $effect(() => {
    const index = hover;
    const point = hovered;
    const bounds = svg?.getBoundingClientRect();
    untrack(() => {
      if (index === null || !point || !bounds) {
        tooltip.hide(owner);
        return;
      }
      const anchor = { x: bounds.left + xs[index], top: bounds.top + yAt(point.scope), bottom: bounds.top + yAt(point.done) };
      tooltip.show(owner, anchor, tooltipContent(point));
    });
  });

  $effect(() => () => tooltip.hide(owner));

  function xAt(days: number): number {
    return left + (days / domainDays) * plotWidth;
  }

  function yAt(value: number): number {
    return DASHBOARD_PLOT_PAD.top + plotHeight - (value / top) * plotHeight;
  }

  function shiftDate(date: string, days: number): string {
    const shifted = new Date(`${date}T00:00:00Z`);
    shifted.setUTCDate(shifted.getUTCDate() + days);
    return shifted.toISOString().slice(0, 10);
  }

  function path(coordinates: Array<readonly [number, number]>): string {
    return coordinates.map(([x, y], index) => `${index === 0 ? "M" : "L"}${x.toFixed(1)},${y.toFixed(1)}`).join("");
  }

  function count(value: number): string {
    return formatNumber(localization.locale, value);
  }

  function dateLabel(date: string): string {
    return formatDateTime(localization.locale, new Date(`${date}T00:00:00Z`), { month: "short", day: "numeric", timeZone: "UTC" });
  }

  function pointText(point: DashboardBurnupPoint | undefined): string {
    if (!point) return "";
    return t("projects.dashboard.burnupPoint", dateLabel(point.date), count(point.done), count(point.scope - point.done));
  }

  function tooltipContent(point: DashboardBurnupPoint): DashboardTooltipContent {
    return {
      title: dateLabel(point.date),
      rows: [
        { label: t("projects.dashboard.done"), value: count(point.done), color: "var(--dashboard-done)" },
        { label: t("projects.dashboard.openWork"), value: count(point.scope - point.done), color: "color-mix(in oklab, var(--muted-foreground) 40%, transparent)" },
        { label: t("projects.dashboard.scope"), value: count(point.scope), color: "var(--muted-foreground)" },
      ],
    };
  }

  /** The point nearest a horizontal position in the chart. */
  function nearest(x: number): number {
    let best = 0;
    for (let index = 1; index < xs.length; index += 1) {
      if (Math.abs(xs[index] - x) < Math.abs(xs[best] - x)) best = index;
    }
    return best;
  }

  function onPointerMove(event: PointerEvent): void {
    if (points.length === 0 || !svg) return;
    hover = nearest(event.clientX - svg.getBoundingClientRect().left);
  }

  function onKeydown(event: KeyboardEvent): void {
    if (points.length === 0) return;
    const current = hover ?? points.length - 1;
    const next =
      event.key === "ArrowLeft" ? current - 1
      : event.key === "ArrowRight" ? current + 1
      : event.key === "Home" ? 0
      : event.key === "End" ? points.length - 1
      : null;
    if (next === null) return;
    event.preventDefault();
    hover = Math.min(Math.max(next, 0), points.length - 1);
  }
</script>

<div class="relative size-full min-h-0" bind:clientWidth={width} bind:clientHeight={height}>
  {#if width > 0 && height > 0 && points.length > 0}
    <svg
      bind:this={svg}
      class="absolute inset-0 size-full outline-none"
      role="slider"
      aria-label={summary}
      aria-valuemin={0}
      aria-valuemax={Math.max(points.length - 1, 0)}
      aria-valuenow={hover ?? points.length - 1}
      aria-valuetext={pointText(hovered ?? last)}
      tabindex="0"
      onpointermove={onPointerMove}
      onpointerleave={() => (hover = null)}
      onkeydown={onKeydown}
      onfocus={() => (hover = points.length - 1)}
      onblur={() => (hover = null)}
    >
      <g bind:this={yLabels}>
        {#each ticks as tick (tick)}
          <text x={left - DASHBOARD_Y_LABEL_GAP} y={yAt(tick)} dy="0.32em" text-anchor="end" class="fill-muted-foreground text-panel-detail tabular-nums">{count(tick)}</text>
        {/each}
      </g>
      {#each ticks as tick (tick)}
        <line x1={left} x2={width - DASHBOARD_PLOT_PAD.right} y1={yAt(tick)} y2={yAt(tick)} class="stroke-border" stroke-width="1"></line>
      {/each}

      <path d={openBand} class="fill-muted-foreground/10"></path>
      <path d={doneArea} class="fill-(--dashboard-done)/15"></path>
      <path d={scopeLine} class="fill-none stroke-muted-foreground" stroke-width="2" stroke-linejoin="round"></path>
      <path d={doneLine} class="fill-none stroke-(--dashboard-done)" stroke-width="2" stroke-linejoin="round"></path>

      {#if projected && last}
        <line x1={todayX} x2={todayX} y1={DASHBOARD_PLOT_PAD.top} y2={yAt(0)} class="stroke-border" stroke-width="1"></line>
        <line x1={todayX} y1={yAt(last.scope)} x2={projectionEndX} y2={yAt(projected.scope)} class="stroke-muted-foreground" stroke-width="2" stroke-dasharray="4 4"></line>
        <line x1={todayX} y1={yAt(last.done)} x2={projectionEndX} y2={yAt(projected.done)} class="stroke-(--dashboard-done)" stroke-width="2" stroke-dasharray="4 4"></line>
      {/if}

      {#each dateTicks as date (date)}
        {@const x = xAt(dashboardDaysFrom(start, date))}
        <text {x} y={height - 6} text-anchor={dashboardDateLabelAnchor(x, width)} class="fill-muted-foreground text-panel-detail">{dateLabel(date)}</text>
      {/each}

      {#if hovered && hover !== null}
        <line x1={xs[hover]} x2={xs[hover]} y1={DASHBOARD_PLOT_PAD.top} y2={yAt(0)} class="stroke-foreground/30" stroke-width="1"></line>
        <circle cx={xs[hover]} cy={yAt(hovered.scope)} r="4" class="fill-muted-foreground stroke-card" stroke-width="2"></circle>
        <circle cx={xs[hover]} cy={yAt(hovered.done)} r="4" class="fill-(--dashboard-done) stroke-card" stroke-width="2"></circle>
      {/if}
    </svg>
  {/if}
</div>
