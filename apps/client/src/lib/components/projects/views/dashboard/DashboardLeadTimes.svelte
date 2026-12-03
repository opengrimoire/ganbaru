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
  import { formatDateTime, formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { dashboardAxisTicks, dashboardDaysFrom } from "$lib/projects/dashboard";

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

  const PAD = { top: 10, right: 14, bottom: 22, left: 34 };
  const HIT_RADIUS = 14;
  const TOOLTIP_HALF_WIDTH = 90;

  let width = $state(0);
  let height = $state(0);
  let hover = $state<number | null>(null);

  const spanDays = $derived(Math.max(dashboardDaysFrom(start, today), 1));
  const ticks = $derived(dashboardAxisTicks(Math.max(0, ...dots.map((dot) => dot.days))));
  const top = $derived(ticks.at(-1) ?? 1);
  const plotWidth = $derived(Math.max(width - PAD.left - PAD.right, 1));
  const plotHeight = $derived(Math.max(height - PAD.top - PAD.bottom, 1));
  /** Dots in date order, so arrow keys walk through them in time. */
  const placed = $derived(
    [...dots]
      .sort((first, second) => first.completedDate.localeCompare(second.completedDate))
      .map((dot) => ({ dot, x: xAt(dot.completedDate), y: yAt(dot.days) })),
  );
  const hovered = $derived(hover === null ? null : placed[hover] ?? null);
  const tooltipLeft = $derived(
    hovered ? Math.min(Math.max(hovered.x, TOOLTIP_HALF_WIDTH), Math.max(width - TOOLTIP_HALF_WIDTH, TOOLTIP_HALF_WIDTH)) : 0,
  );

  function xAt(date: string): number {
    return PAD.left + (Math.max(dashboardDaysFrom(start, date), 0) / spanDays) * plotWidth;
  }

  function yAt(days: number): number {
    return PAD.top + plotHeight - (days / top) * plotHeight;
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
      {#each ticks as tick (tick)}
        <line x1={PAD.left} x2={width - PAD.right} y1={yAt(tick)} y2={yAt(tick)} class="stroke-border" stroke-width="1"></line>
        <text x={PAD.left - 6} y={yAt(tick)} dy="0.32em" text-anchor="end" class="fill-muted-foreground text-panel-detail tabular-nums">{formatNumber(localization.locale, tick)}</text>
      {/each}

      {#if median !== null}
        <line x1={PAD.left} x2={width - PAD.right} y1={yAt(median)} y2={yAt(median)} class="stroke-foreground/50" stroke-width="1"></line>
      {/if}
      {#if typical !== null && typical !== median}
        <line x1={PAD.left} x2={width - PAD.right} y1={yAt(typical)} y2={yAt(typical)} class="stroke-foreground/50" stroke-width="1" stroke-dasharray="4 3"></line>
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

      <text x={PAD.left} y={height - 6} class="fill-muted-foreground text-panel-detail">{dateLabel(start)}</text>
      <text x={width - PAD.right} y={height - 6} text-anchor="end" class="fill-muted-foreground text-panel-detail">{t("format.relativeDaysToday")}</text>
    </svg>

    {#if hovered}
      <div
        class="surface-floating pointer-events-none absolute z-10 max-w-44 -translate-x-1/2 px-2.5 py-1.5 text-panel-detail {hovered.y > 56 ? '-translate-y-full' : ''}"
        style:left="{tooltipLeft}px"
        style:top="{hovered.y > 56 ? hovered.y - 10 : hovered.y + 10}px"
        aria-hidden="true"
      >
        <p class="truncate font-medium">{hovered.dot.title}</p>
        <p class="text-muted-foreground">{formatDays(hovered.dot.days)} · {dateLabel(hovered.dot.completedDate)}</p>
      </div>
    {/if}
  {/if}
</div>
