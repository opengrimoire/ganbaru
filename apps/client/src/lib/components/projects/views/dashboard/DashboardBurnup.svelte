<script lang="ts">
  import { formatDateTime, formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import {
    dashboardAxisTicks,
    dashboardDaysFrom,
    type DashboardBurnupPoint,
    type DashboardForecast,
  } from "$lib/projects/dashboard";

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

  const PAD = { top: 10, right: 14, bottom: 22, left: 34 };
  const TOOLTIP_HALF_WIDTH = 76;

  let width = $state(0);
  let height = $state(0);
  let hover = $state<number | null>(null);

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
  const plotWidth = $derived(Math.max(width - PAD.left - PAD.right, 1));
  const plotHeight = $derived(Math.max(height - PAD.top - PAD.bottom, 1));
  const xs = $derived(points.map((point) => xAt(start ? dashboardDaysFrom(start, point.date) : 0)));
  const todayX = $derived(xs.at(-1) ?? PAD.left);

  const doneLine = $derived(path(points.map((point, index) => [xs[index], yAt(point.done)])));
  const scopeLine = $derived(path(points.map((point, index) => [xs[index], yAt(point.scope)])));
  const doneArea = $derived(
    points.length > 1 ? `${doneLine}L${todayX},${yAt(0)}L${xs[0]},${yAt(0)}Z` : "",
  );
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

  const hovered = $derived(hover === null ? null : points[hover] ?? null);
  const tooltipLeft = $derived(
    hover === null ? 0 : Math.min(Math.max(xs[hover], TOOLTIP_HALF_WIDTH), Math.max(width - TOOLTIP_HALF_WIDTH, TOOLTIP_HALF_WIDTH)),
  );

  function xAt(days: number): number {
    return PAD.left + (days / domainDays) * plotWidth;
  }

  function yAt(value: number): number {
    return PAD.top + plotHeight - (value / top) * plotHeight;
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

  /** The point nearest a horizontal position in the chart. */
  function nearest(x: number): number {
    let best = 0;
    for (let index = 1; index < xs.length; index += 1) {
      if (Math.abs(xs[index] - x) < Math.abs(xs[best] - x)) best = index;
    }
    return best;
  }

  function onPointerMove(event: PointerEvent): void {
    if (points.length === 0) return;
    const bounds = (event.currentTarget as SVGSVGElement).getBoundingClientRect();
    hover = nearest(event.clientX - bounds.left);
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
      {#each ticks as tick (tick)}
        <line x1={PAD.left} x2={width - PAD.right} y1={yAt(tick)} y2={yAt(tick)} class="stroke-border" stroke-width="1"></line>
        <text x={PAD.left - 6} y={yAt(tick)} dy="0.32em" text-anchor="end" class="fill-muted-foreground text-panel-detail tabular-nums">{count(tick)}</text>
      {/each}

      <path d={openBand} class="fill-muted-foreground/10"></path>
      <path d={doneArea} class="fill-(--dashboard-done)/15"></path>
      <path d={scopeLine} class="fill-none stroke-muted-foreground" stroke-width="2" stroke-linejoin="round"></path>
      <path d={doneLine} class="fill-none stroke-(--dashboard-done)" stroke-width="2" stroke-linejoin="round"></path>

      {#if projected && last}
        <line x1={todayX} x2={todayX} y1={PAD.top} y2={yAt(0)} class="stroke-border" stroke-width="1"></line>
        <line x1={todayX} y1={yAt(last.scope)} x2={projectionEndX} y2={yAt(projected.scope)} class="stroke-muted-foreground" stroke-width="2" stroke-dasharray="4 4"></line>
        <line x1={todayX} y1={yAt(last.done)} x2={projectionEndX} y2={yAt(projected.done)} class="stroke-(--dashboard-done)" stroke-width="2" stroke-dasharray="4 4"></line>
      {/if}

      <text x={PAD.left} y={height - 6} class="fill-muted-foreground text-panel-detail">{dateLabel(start)}</text>
      <text x={todayX} y={height - 6} text-anchor={projected ? "middle" : "end"} class="fill-muted-foreground text-panel-detail">{t("format.relativeDaysToday")}</text>
      {#if projected && forecast.kind === "date" && projectionDays === forecast.days}
        <text x={projectionEndX} y={height - 6} text-anchor="end" class="fill-muted-foreground text-panel-detail">{dateLabel(forecast.date)}</text>
      {/if}

      {#if hovered && hover !== null}
        <line x1={xs[hover]} x2={xs[hover]} y1={PAD.top} y2={yAt(0)} class="stroke-foreground/30" stroke-width="1"></line>
        <circle cx={xs[hover]} cy={yAt(hovered.scope)} r="4" class="fill-muted-foreground stroke-card" stroke-width="2"></circle>
        <circle cx={xs[hover]} cy={yAt(hovered.done)} r="4" class="fill-(--dashboard-done) stroke-card" stroke-width="2"></circle>
      {/if}
    </svg>

    {#if hovered}
      <div
        class="surface-floating pointer-events-none absolute top-0 z-10 -translate-x-1/2 px-2.5 py-1.5 text-panel-detail"
        style:left="{tooltipLeft}px"
        aria-hidden="true"
      >
        <p class="font-medium">{dateLabel(hovered.date)}</p>
        <p class="flex items-center gap-1.5"><span class="size-2 rounded-sm bg-(--dashboard-done)"></span>{t("projects.dashboard.done")}<span class="ml-auto pl-3 tabular-nums">{count(hovered.done)}</span></p>
        <p class="flex items-center gap-1.5"><span class="size-2 rounded-sm bg-muted-foreground/40"></span>{t("projects.dashboard.openWork")}<span class="ml-auto pl-3 tabular-nums">{count(hovered.scope - hovered.done)}</span></p>
        <p class="flex items-center gap-1.5"><span class="size-2 rounded-sm bg-muted-foreground"></span>{t("projects.dashboard.scope")}<span class="ml-auto pl-3 tabular-nums">{count(hovered.scope)}</span></p>
      </div>
    {/if}
  {/if}
</div>
