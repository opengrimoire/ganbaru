<script lang="ts" module>
  import type { DistractionsStatisticsRange } from "$lib/distractions";

  /** The period that the dashboard opens with: the one chosen last, so every button opens on the same period. */
  let lastRange: DistractionsStatisticsRange = "month";
</script>
<script lang="ts">
  import X from "@lucide/svelte/icons/x";
  import { onMount, tick } from "svelte";
  import { loadDistractionsStatistics } from "$lib/api/distractions-statistics";
  import type { EventColor } from "$lib/calendar/types";
  import { getEventColor } from "$lib/calendar/utils";
  import DashboardTooltipLayer from "$lib/components/projects/views/dashboard/DashboardTooltipLayer.svelte";
  import { setDashboardTooltip, type DashboardTooltipRow } from "$lib/components/projects/views/dashboard/tooltip.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import {
    DISTRACTIONS_STATISTICS_RANGES,
    STATISTICS_OTHER_SERIES_KEY,
    distractionsLimitCategoryOptions,
    distractionsLimitName,
    distractionsSourceColor,
    formatStatisticsDuration,
    shiftStatisticsDate,
    statisticsAxisLabelIndexes,
    statisticsBlockHours,
    statisticsBlockedServices,
    statisticsCategorySeries,
    statisticsCountTicks,
    statisticsDurationTicks,
    statisticsLimitRows,
    statisticsPerDay,
    statisticsPlaces,
    statisticsRanked,
    statisticsSeries,
    statisticsServices,
    statisticsSummary,
    statisticsTrackedDays,
    statisticsWeekdayAverages,
    type DistractionsStatistics,
    type DistractionsStatisticsScope,
    type DistractionsUsageSourceType,
    type StatisticsService,
  } from "$lib/distractions";
  import { formatDateLabel, formatDateRange, formatDateTime, formatNumber, capitalizeLabel } from "$lib/i18n/formatters";
  import { getLocalization, type TranslationKey } from "$lib/i18n/translator.svelte";
  import { activateModalFocus, activateModalKeyboardLayer, trapModalTabKey } from "$lib/modal-focus";
  import { BUILD_PLATFORM_PROFILE, platformHasCapability } from "$lib/platform";
  import { getDistractions } from "$lib/stores/distractions.svelte";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import { createBackdropPress } from "$lib/utils/backdrop-press";
  import { portal } from "$lib/utils/portal";
  import type { DistractionsStatisticsTarget } from "./DistractionsStatisticsButton.svelte";
  import StatisticsColumns, { type StatisticsColumn, type StatisticsColumnLabel } from "./StatisticsColumns.svelte";
  import StatisticsHeatmap, { type StatisticsHeatmapRow } from "./StatisticsHeatmap.svelte";
  import StatisticsPanel from "./StatisticsPanel.svelte";
  import StatisticsRankedList, { type StatisticsRankedRow } from "./StatisticsRankedList.svelte";

  /**
   * The history of one part of the blocker as a dashboard: how much time went where, on which days, from which devices,
   * and how often the blocker acted. It reads recorded usage and block events and groups them with the rules that exist
   * now, so it shows what happened and never grades it. With a `target` it describes one blocked website or app alone
   * and leaves out the comparisons between several.
   */
  let {
    scope,
    target = null,
    onClose,
  }: {
    scope: DistractionsStatisticsScope;
    target?: DistractionsStatisticsTarget | null;
    onClose: () => void;
  } = $props();

  /**
   * One load of the dashboard. A period that is loading keeps the figures of the period before on screen, and holds the
   * number of its request so a slower earlier answer cannot replace a later one.
   */
  type LoadState =
    | { phase: "loading"; request: number; range: DistractionsStatisticsRange; shown: DistractionsStatistics | null }
    | { phase: "ready"; shown: DistractionsStatistics }
    | { phase: "failed"; range: DistractionsStatisticsRange };

  interface LegendItem {
    key: string;
    label: string;
    /** CSS color of the swatch, or null for the hatched swatch of a day without data. */
    color: string | null;
  }

  /** A card that takes half of a row when the dashboard has two columns. */
  type HalfCard = "byCategory" | "mostUsed" | "places" | "devices" | "weekday" | "mostBlocked" | "heatmap";

  interface Tile {
    key: string;
    label: string;
    value: string;
    detail: string | null;
  }

  const TITLE_KEYS = {
    limits: "settings.distractions.statistics.title.limits",
    websites: "settings.distractions.statistics.title.websites",
    "mobile-apps": "settings.distractions.statistics.title.mobileApps",
    "desktop-apps": "settings.distractions.statistics.title.desktopApps",
  } as const satisfies Record<DistractionsStatisticsScope, TranslationKey>;

  const EMPTY_KEYS = {
    limits: "settings.distractions.statistics.empty.limits",
    websites: "settings.distractions.statistics.empty.websites",
    "mobile-apps": "settings.distractions.statistics.empty.mobileApps",
    "desktop-apps": "settings.distractions.statistics.empty.desktopApps",
  } as const satisfies Record<DistractionsStatisticsScope, TranslationKey>;

  const RANGE_KEYS = {
    week: "settings.distractions.statistics.range.week",
    month: "settings.distractions.statistics.range.month",
    quarter: "settings.distractions.statistics.range.quarter",
    year: "settings.distractions.statistics.range.year",
  } as const satisfies Record<DistractionsStatisticsRange, TranslationKey>;

  const BEFORE_KEYS = {
    week: "settings.distractions.statistics.before.week",
    month: "settings.distractions.statistics.before.month",
    quarter: "settings.distractions.statistics.before.quarter",
    year: "settings.distractions.statistics.before.year",
  } as const satisfies Record<DistractionsStatisticsRange, TranslationKey>;

  const PLACE_KEYS = {
    website: "settings.distractions.statistics.places.website",
    "mobile-app": "settings.distractions.statistics.places.mobileApp",
    "desktop-app": "settings.distractions.statistics.places.desktopApp",
  } as const satisfies Record<DistractionsUsageSourceType, TranslationKey>;

  /** The paint of what has no series of its own. */
  const OTHER_COLOR = "color-mix(in oklab, var(--muted-foreground) 45%, var(--muted))";
  /** The paint of a chart with one series, which has no identity to tell apart. */
  const SINGLE_COLOR = "var(--primary)";
  /** A Monday, to name the days of the week from. */
  const MONDAY_MS = Date.UTC(2024, 0, 1);
  const DAY_MS = 86_400_000;
  const HOUR_MS = 3_600_000;
  /** The hours that get a label under the grid of blocks. */
  const LABELED_HOURS = [0, 6, 12, 18] as const;

  const distractions = getDistractions();
  const preferences = getPreferences();
  const theme = getTheme();
  const mobileBackStack = getMobileBackStack();
  const backdropPress = createBackdropPress();
  const tooltip = setDashboardTooltip();
  const localization = getLocalization();
  const { t } = localization;

  let dialog = $state<HTMLDivElement>();
  let requests = 0;
  let load = $state.raw<LoadState>({ phase: "loading", request: 0, range: lastRange, shown: null });

  const statistics = $derived(load.phase === "failed" ? null : load.shown);
  const selectedRange = $derived(load.phase === "ready" ? load.shown.range : load.range);

  async function request(range: DistractionsStatisticsRange): Promise<void> {
    requests += 1;
    const id = requests;
    lastRange = range;
    tooltip.clear();
    load = { phase: "loading", request: id, range, shown: load.phase === "failed" ? null : load.shown };
    try {
      const shown = await loadDistractionsStatistics(scope, range, target?.key ?? null);
      if (load.phase === "loading" && load.request === id) load = { phase: "ready", shown };
    } catch (error: unknown) {
      console.error(`load the distraction statistics of "${scope}" failed`, error);
      if (load.phase === "loading" && load.request === id) load = { phase: "failed", range };
    }
  }

  function selectRange(range: DistractionsStatisticsRange): void {
    if (range !== selectedRange || load.phase === "failed") void request(range);
  }

  function dateMs(localDate: string): number {
    return Date.parse(`${localDate}T00:00:00Z`);
  }

  function paint(color: EventColor | null): string {
    return color === null ? OTHER_COLOR : getEventColor(color, theme.current).bg;
  }

  function count(value: number): string {
    return formatNumber(localization.locale, value);
  }

  /** The card that has no neighbor in a run of half cards, which takes the whole row so the row has no hole. */
  function unpairedCard(cards: readonly HalfCard[]): HalfCard | null {
    return cards.length % 2 === 1 ? cards[cards.length - 1] ?? null : null;
  }

  function total(values: readonly number[]): number {
    return values.reduce((sum, value) => sum + value, 0);
  }

  /** Names a bucket in full: one day, or the days of one week. */
  function bucketTitle(shown: DistractionsStatistics, index: number): string {
    const start = shown.buckets[index];
    if (start === undefined) return "";
    if (shown.bucketDays === 1) {
      return formatDateLabel(localization.locale, dateMs(start), { weekday: "short", month: "short", day: "numeric", timeZone: "UTC" });
    }
    const end = shiftStatisticsDate(start, shown.bucketDays - 1);
    return capitalizeLabel(
      formatDateRange(localization.locale, dateMs(start), dateMs(end), { month: "short", day: "numeric", timeZone: "UTC" }),
      localization.locale,
    );
  }

  function bucketLabels(shown: DistractionsStatistics): StatisticsColumnLabel[] {
    const options: Intl.DateTimeFormatOptions = shown.range === "week"
      ? { weekday: "short", timeZone: "UTC" }
      : { month: "short", day: "numeric", timeZone: "UTC" };
    return statisticsAxisLabelIndexes(shown.buckets.length, shown.bucketDays).map((index) => ({
      index,
      text: formatDateLabel(localization.locale, dateMs(shown.buckets[index] ?? shown.localDate), options),
    }));
  }

  function weekdayName(weekday: number, width: "short" | "long"): string {
    return formatDateLabel(localization.locale, MONDAY_MS + weekday * DAY_MS, { weekday: width, timeZone: "UTC" });
  }

  function hourName(hour: number): string {
    return formatDateTime(localization.locale, MONDAY_MS + hour * HOUR_MS, {
      hour: "numeric",
      minute: "2-digit",
      hour12: preferences.calendarTimeFormat === "12h",
      timeZone: "UTC",
    });
  }

  function changeText(change: number | null, range: DistractionsStatisticsRange): string | null {
    if (change === null) return null;
    const before = t(BEFORE_KEYS[range]);
    if (Math.round(Math.abs(change) * 100) === 0) return t("settings.distractions.statistics.changeSame", before);
    const percent = formatNumber(localization.locale, Math.abs(change), { style: "percent", maximumFractionDigits: 0 });
    return change > 0
      ? t("settings.distractions.statistics.changeMore", percent, before)
      : t("settings.distractions.statistics.changeLess", percent, before);
  }

  /** The rows that say where a service was used or blocked: by kind of place when several kinds mix, by name otherwise. */
  function placeRows(service: StatisticsService, mixed: boolean, format: (value: number) => string): DashboardTooltipRow[] {
    if (!mixed) {
      if (service.sources.length < 2) return [{ label: t("settings.distractions.statistics.total"), value: format(service.total) }];
      return service.sources.map((source) => ({ label: source.label, value: format(source.total) }));
    }
    const byType = new Map<DistractionsUsageSourceType, number>();
    for (const source of service.sources) byType.set(source.sourceType, (byType.get(source.sourceType) ?? 0) + source.total);
    return [...byType].map(([sourceType, value]) => ({ label: t(PLACE_KEYS[sourceType]), value: format(value) }));
  }

  function servicePlaces(service: StatisticsService, mixed: boolean): DistractionsUsageSourceType[] {
    return mixed ? [...new Set(service.sources.map((source) => source.sourceType))] : [];
  }

  function restRow(rest: { count: number; total: number }, format: (value: number) => string): StatisticsRankedRow {
    const label = rest.count > 0 ? t("settings.distractions.statistics.moreRows", rest.count) : t("settings.distractions.statistics.other");
    return {
      key: STATISTICS_OTHER_SERIES_KEY,
      label,
      color: OTHER_COLOR,
      value: rest.total,
      valueLabel: format(rest.total),
      places: [],
      tooltip: { title: label, rows: [{ label: t("settings.distractions.statistics.total"), value: format(rest.total) }] },
    };
  }

  const view = $derived.by(() => {
    const shown = statistics;
    if (shown === null) return null;
    /** Scopes that add up websites, phone apps, and desktop apps, where the kind of place is worth telling apart. */
    const mixed = shown.scope === "limits";
    const single = target !== null;
    const categories = distractionsLimitCategoryOptions(distractions.customCategories, (key) => t(key));
    const summary = statisticsSummary(shown);
    const tracked = statisticsTrackedDays(shown);
    const services = statisticsServices(shown);
    const series = statisticsSeries(shown, services);
    const seriesName = (label: string | null): string => label ?? t("settings.distractions.statistics.other");
    const weekly = shown.bucketDays !== 1;

    const perDay = series.map((entry) => statisticsPerDay(entry.values, tracked));
    let usageMax = 0;
    const usageColumns: StatisticsColumn[] = shown.buckets.map((bucket, index) => {
      const missing = (tracked[index] ?? 0) === 0;
      const segments = series
        .map((entry, position) => ({ key: entry.key, color: paint(entry.color), value: perDay[position]?.[index] ?? 0, label: seriesName(entry.label) }))
        .filter((segment) => segment.value > 0);
      const columnTotal = total(segments.map((segment) => segment.value));
      usageMax = Math.max(usageMax, columnTotal);
      const rows: DashboardTooltipRow[] = segments.map((segment) => ({
        label: segment.label,
        value: formatStatisticsDuration(segment.value),
        color: segment.color,
      }));
      if (missing) rows.push({ label: t("settings.distractions.statistics.noData"), value: "" });
      else if (segments.length !== 1) {
        rows.push({ label: t("settings.distractions.statistics.total"), value: formatStatisticsDuration(columnTotal) });
      }
      if (weekly && !missing) {
        rows.push({
          label: t("settings.distractions.statistics.wholeWeek"),
          value: formatStatisticsDuration(columnTotal * (tracked[index] ?? 0)),
        });
      }
      return {
        key: bucket,
        segments: segments.map(({ key, color, value }) => ({ key, color, value })),
        missing,
        tooltip: { title: bucketTitle(shown, index), rows },
      };
    });
    const usageLegend: LegendItem[] = series.map((entry) => ({ key: entry.key, label: seriesName(entry.label), color: paint(entry.color) }));
    if (usageColumns.some((column) => column.missing)) {
      usageLegend.push({ key: "(no-data)", label: t("settings.distractions.statistics.noData"), color: null });
    }

    const seriesColors = new Map(series.map((entry) => [entry.key, paint(entry.color)]));
    const rankedServices = statisticsRanked(services, total(shown.otherSeconds));
    const mostUsed: StatisticsRankedRow[] = single ? [] : rankedServices.shown.map((service) => ({
      key: service.key,
      label: service.label,
      color: seriesColors.get(service.key) ?? OTHER_COLOR,
      value: service.total,
      valueLabel: formatStatisticsDuration(service.total),
      places: servicePlaces(service, mixed),
      tooltip: { title: service.label, rows: placeRows(service, mixed, formatStatisticsDuration) },
    }));
    if (!single && rankedServices.rest) mostUsed.push(restRow(rankedServices.rest, formatStatisticsDuration));

    /** The categories tell a general dashboard apart. A limit is a group already, and one website or app has one category at most. */
    const categorySeries = mixed || single ? [] : statisticsCategorySeries(shown, categories);
    const categorized = categorySeries.some((entry) => entry.key !== STATISTICS_OTHER_SERIES_KEY);
    const byCategory: StatisticsRankedRow[] = !categorized ? [] : categorySeries.map((entry) => {
      const label = seriesName(entry.label);
      return {
        key: entry.key,
        label,
        color: paint(entry.color),
        value: entry.total,
        valueLabel: formatStatisticsDuration(entry.total),
        places: [],
        tooltip: { title: label, rows: [{ label: t("settings.distractions.statistics.total"), value: formatStatisticsDuration(entry.total) }] },
      };
    });

    const limits = statisticsLimitRows(shown).map((row) => {
      const stored = distractions.usageLimits.find((candidate) => candidate.id === row.id);
      const limit = stored ? { ...row, name: distractionsLimitName(stored, categories) } : row;
      const reference = limit.reference?.seconds ?? null;
      const peak = Math.max(reference ?? 0, ...limit.perDay.map((value) => value ?? 0));
      const columns: StatisticsColumn[] = shown.buckets.map((bucket, index) => {
        const value = limit.perDay[index] ?? null;
        const rows: DashboardTooltipRow[] = value === null
          ? [{ label: t("settings.distractions.statistics.noData"), value: "" }]
          : [{ label: limit.name, value: formatStatisticsDuration(value), color: SINGLE_COLOR }];
        if (reference !== null) rows.push({ label: t("settings.distractions.statistics.limitNow"), value: formatStatisticsDuration(reference) });
        return {
          key: bucket,
          segments: value !== null && value > 0 ? [{ key: limit.id, color: SINGLE_COLOR, value }] : [],
          missing: value === null,
          tooltip: { title: bucketTitle(shown, index), rows },
        };
      });
      const budgets = [
        limit.dailyLimitSeconds === null ? null : t("settings.distractions.statistics.budgetDay", formatStatisticsDuration(limit.dailyLimitSeconds)),
        limit.weeklyLimitSeconds === null ? null : t("settings.distractions.statistics.budgetWeek", formatStatisticsDuration(limit.weeklyLimitSeconds)),
      ].filter((budget) => budget !== null);
      return {
        id: limit.id,
        name: limit.name,
        enabled: limit.enabled,
        columns,
        ticks: statisticsDurationTicks(peak),
        reference,
        budgets,
        average: limit.averageSeconds === null ? null : t("settings.distractions.statistics.averagePerDay", formatStatisticsDuration(limit.averageSeconds)),
        daysAbove: limit.daysOverDailyLimit === null ? null : t("settings.distractions.statistics.daysAboveLimit", limit.daysOverDailyLimit),
      };
    });

    const places: StatisticsRankedRow[] = !mixed ? [] : statisticsPlaces(shown).map((place) => {
      const label = t(PLACE_KEYS[place.sourceType]);
      return {
        key: place.sourceType,
        label,
        color: SINGLE_COLOR,
        value: place.seconds,
        valueLabel: formatStatisticsDuration(place.seconds),
        places: [place.sourceType],
        tooltip: { title: label, rows: [{ label: t("settings.distractions.statistics.total"), value: formatStatisticsDuration(place.seconds) }] },
      };
    });

    const devices: StatisticsRankedRow[] = shown.devices
      .filter((device) => device.seconds > 0)
      .sort((left, right) => right.seconds - left.seconds || left.deviceId.localeCompare(right.deviceId))
      .map((device) => {
        const label = device.label
          ?? (device.thisDevice ? t("settings.distractions.statistics.thisDevice") : t("settings.distractions.statistics.otherDevice"));
        return {
          key: device.deviceId,
          label,
          color: SINGLE_COLOR,
          value: device.seconds,
          valueLabel: formatStatisticsDuration(device.seconds),
          places: [],
          tooltip: { title: label, rows: [{ label: t("settings.distractions.statistics.total"), value: formatStatisticsDuration(device.seconds) }] },
        };
      });

    const weekdayAverages = statisticsWeekdayAverages(shown);
    const weekdayColumns: StatisticsColumn[] = weekdayAverages.map((value, weekday) => ({
      key: String(weekday),
      segments: value !== null && value > 0 ? [{ key: "average", color: SINGLE_COLOR, value }] : [],
      missing: value === null,
      tooltip: {
        title: weekdayName(weekday, "long"),
        rows: [value === null
          ? { label: t("settings.distractions.statistics.noData"), value: "" }
          : { label: t("settings.distractions.statistics.dailyAverage"), value: formatStatisticsDuration(value), color: SINGLE_COLOR }],
      },
    }));

    const decisions = [
      { key: "blocked", label: t("settings.distractions.statistics.blockedByRule"), color: paint(distractionsSourceColor(0)) },
      { key: "limitReached", label: t("settings.distractions.statistics.limitReached"), color: paint(distractionsSourceColor(1)) },
      { key: "allowed", label: t("settings.distractions.statistics.allowed"), color: paint(distractionsSourceColor(2)) },
    ] as const;
    const decisionsShown = decisions.filter((decision) => shown.blocks.buckets.some((bucket) => bucket[decision.key] > 0));
    let blockMax = 0;
    const blockColumns: StatisticsColumn[] = shown.buckets.map((bucket, index) => {
      const counts = shown.blocks.buckets[index];
      const segments = decisionsShown
        .map((decision) => ({ key: decision.key, color: decision.color, value: counts?.[decision.key] ?? 0, label: decision.label }))
        .filter((segment) => segment.value > 0);
      blockMax = Math.max(blockMax, total(segments.map((segment) => segment.value)));
      return {
        key: bucket,
        segments: segments.map(({ key, color, value }) => ({ key, color, value })),
        missing: false,
        tooltip: {
          title: bucketTitle(shown, index),
          rows: segments.length > 0
            ? segments.map((segment) => ({ label: segment.label, value: count(segment.value), color: segment.color }))
            : [{ label: t("settings.distractions.statistics.timesBlocked"), value: count(0) }],
        },
      };
    });

    const rankedBlocked = statisticsRanked(statisticsBlockedServices(shown));
    const mostBlocked: StatisticsRankedRow[] = single ? [] : rankedBlocked.shown.map((service) => ({
      key: service.key,
      label: service.label,
      color: SINGLE_COLOR,
      value: service.total,
      valueLabel: count(service.total),
      places: servicePlaces(service, mixed),
      tooltip: { title: service.label, rows: placeRows(service, mixed, count) },
    }));
    if (!single && rankedBlocked.rest) mostBlocked.push(restRow(rankedBlocked.rest, count));

    const blockHours = statisticsBlockHours(shown);
    const heatmapRows: StatisticsHeatmapRow[] = blockHours.rows.map((cells, weekday) => ({
      key: String(weekday),
      label: weekdayName(weekday, "short"),
      cells: cells.map((value, hour) => ({
        value,
        tooltip: {
          title: `${weekdayName(weekday, "long")}, ${hourName(hour)}`,
          rows: [{ label: t("settings.distractions.statistics.timesBlocked"), value: count(value) }],
        },
      })),
    }));

    const peakTotal = summary.peak === null ? null : summary.peak.seconds * (tracked[summary.peak.bucket] ?? 0);
    const tiles: Tile[] = [
      {
        key: "total",
        label: t("settings.distractions.statistics.totalTime"),
        value: formatStatisticsDuration(summary.totalSeconds),
        detail: changeText(summary.change, shown.range),
      },
      {
        key: "average",
        label: t("settings.distractions.statistics.dailyAverage"),
        value: summary.averageSeconds === null ? "–" : formatStatisticsDuration(summary.averageSeconds),
        detail: summary.trackedDays > 0 ? t("settings.distractions.statistics.daysWithData", summary.trackedDays) : null,
      },
      {
        key: "peak",
        label: weekly ? t("settings.distractions.statistics.busiestWeek") : t("settings.distractions.statistics.busiestDay"),
        value: peakTotal === null ? "–" : formatStatisticsDuration(peakTotal),
        detail: summary.peak === null ? null : bucketTitle(shown, summary.peak.bucket),
      },
      {
        key: "blocks",
        label: shown.scope === "limits" ? t("settings.distractions.statistics.limitsReached") : t("settings.distractions.statistics.timesBlocked"),
        value: count(summary.blockCount),
        detail: changeText(summary.blockChange, shown.range)
          ?? (summary.allowedCount > 0 ? t("settings.distractions.statistics.allowedCount", count(summary.allowedCount)) : null),
      },
    ];

    const weekdayShown = shown.range !== "week" && summary.totalSeconds > 0;
    const heatmapShown = blockHours.max > 0;
    /** The chart of weekdays shares its cell with the short lists of places and devices, which stack above it. */
    const usageCards: HalfCard[] = [];
    if (byCategory.length > 0) usageCards.push("byCategory");
    if (mostUsed.length > 0) usageCards.push("mostUsed");
    if (weekdayShown) usageCards.push("weekday");
    else {
      if (places.length > 1) usageCards.push("places");
      if (devices.length > 1) usageCards.push("devices");
    }
    const blockCards: HalfCard[] = [];
    if (mostBlocked.length > 0) blockCards.push("mostBlocked");
    if (heatmapShown) blockCards.push("heatmap");
    const wideCards = [unpairedCard(usageCards), unpairedCard(blockCards)];

    return {
      wide: (card: HalfCard): boolean => wideCards.includes(card),
      empty: summary.totalSeconds <= 0 && summary.blockCount + summary.allowedCount <= 0,
      truncated: shown.truncated || shown.blocks.truncated,
      weekly,
      tiles,
      usage: { columns: usageColumns, ticks: statisticsDurationTicks(usageMax), labels: bucketLabels(shown), legend: usageLegend, any: summary.totalSeconds > 0 },
      mostUsed,
      byCategory,
      limits,
      places,
      devices,
      weekday: !weekdayShown ? null : {
        columns: weekdayColumns,
        ticks: statisticsDurationTicks(Math.max(0, ...weekdayAverages.map((value) => value ?? 0))),
        labels: weekdayColumns.map((_, weekday) => ({ index: weekday, text: weekdayName(weekday, "short") })),
      },
      blocks: decisionsShown.length === 0 ? null : {
        columns: blockColumns,
        ticks: statisticsCountTicks(blockMax),
        labels: bucketLabels(shown),
        legend: decisionsShown.length > 1 ? decisionsShown.map(({ key, label, color }) => ({ key, label, color })) : [],
      },
      mostBlocked,
      heatmap: heatmapShown
        ? { rows: heatmapRows, max: blockHours.max, hourLabels: LABELED_HOURS.map((hour) => ({ hour, text: hourName(hour) })) }
        : null,
    };
  });

  function handleKeydown(event: KeyboardEvent): void {
    if (event.key === "Tab" && dialog) {
      trapModalTabKey(dialog, event);
      return;
    }
    if (event.key !== "Escape") return;
    event.preventDefault();
    onClose();
  }

  onMount(() => {
    void request(lastRange);
    const deactivateBack = platformHasCapability(BUILD_PLATFORM_PROFILE, "system.android-back")
      ? mobileBackStack.activate({ handle: onClose })
      : () => undefined;
    const deactivateKeyboard = activateModalKeyboardLayer(handleKeydown);
    let deactivateFocus = (): void => undefined;
    void tick().then(() => {
      if (dialog) deactivateFocus = activateModalFocus(dialog, dialog);
    });
    return () => {
      deactivateBack();
      deactivateKeyboard();
      deactivateFocus();
    };
  });
</script>

{#snippet legend(items: readonly LegendItem[])}
  {#if items.length > 0}
    <div class="flex flex-wrap items-center gap-x-3 gap-y-1">
      {#each items as item (item.key)}
        <span class="flex items-center gap-1.5 text-panel-detail text-muted-foreground">
          {#if item.color === null}
            <span class="statistics-swatch statistics-swatch-missing"></span>
          {:else}
            <span class="statistics-swatch" style:background-color={item.color}></span>
          {/if}
          {item.label}
        </span>
      {/each}
    </div>
  {/if}
{/snippet}

{#snippet placesPanel(rows: readonly StatisticsRankedRow[], wide: boolean)}
  {#if rows.length > 1}
    <StatisticsPanel title={t("settings.distractions.statistics.byPlace")} {wide}>
      <StatisticsRankedList {rows} />
    </StatisticsPanel>
  {/if}
{/snippet}

{#snippet devicesPanel(rows: readonly StatisticsRankedRow[], wide: boolean)}
  {#if rows.length > 1}
    <StatisticsPanel title={t("settings.distractions.statistics.byDevice")} {wide}>
      <StatisticsRankedList {rows} />
    </StatisticsPanel>
  {/if}
{/snippet}

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  use:portal
  class="statistics-overlay fixed z-90 flex items-center justify-center"
  style="left: var(--visual-viewport-offset-left); top: var(--visual-viewport-offset-top); width: var(--visual-viewport-width); height: var(--visual-viewport-height);"
  onpointerdown={backdropPress.start}
  onclick={(event) => { event.stopPropagation(); if (backdropPress.isClick(event)) onClose(); }}
>
  <div class="surface-backdrop pointer-events-none absolute inset-0"></div>
  <div
    bind:this={dialog}
    class="statistics-dialog surface-dialog relative z-10 flex h-full max-h-192 w-full max-w-240 flex-col overflow-hidden outline-none"
    style="--foreground: var(--card-foreground);"
    role="dialog"
    aria-modal="true"
    aria-labelledby="distractions-statistics-dialog-title"
    tabindex="-1"
    data-floating-root
    onclick={(event) => event.stopPropagation()}
    onscrollcapture={() => tooltip.clear()}
  >
    <header class="statistics-header">
      <h2 id="distractions-statistics-dialog-title" class="statistics-title truncate text-[1rem] font-semibold">{target === null ? t(TITLE_KEYS[scope]) : t("settings.distractions.statistics.title.one", target.label)}</h2>
      <div class="statistics-ranges flex items-center gap-0.5" role="group" aria-label={t("settings.distractions.statistics.period")}>
        {#each DISTRACTIONS_STATISTICS_RANGES as option (option)}
          <button
            type="button"
            class={[
              "statistics-range h-6 rounded-sm px-1.5 text-panel-detail whitespace-nowrap transition-colors",
              option === selectedRange ? "bg-accent text-foreground" : "text-muted-foreground hover:text-foreground",
            ]}
            aria-pressed={option === selectedRange}
            onclick={() => selectRange(option)}
          >{t(RANGE_KEYS[option])}</button>
        {/each}
      </div>
      <button type="button" class="statistics-close dialog-icon-button" aria-label={t("common.close")} onclick={onClose}>
        <X size={16} />
      </button>
    </header>

    <div class="statistics-body min-h-0 flex-1 overflow-y-auto px-5 pt-2 pb-5" aria-busy={load.phase === "loading"}>
      {#if load.phase === "failed"}
        <Notice layout="fill" message={t("settings.distractions.statistics.loadError")} onRetry={() => request(load.phase === "failed" ? load.range : selectedRange)} />
      {:else if view === null}
        <Loading layout="fill" label={t("settings.distractions.statistics.loading")} />
      {:else}
        <div class={["flex min-h-full flex-col gap-3 transition-opacity", load.phase === "loading" && "opacity-60"]}>
          {#if view.empty}
            <p class="m-auto max-w-80 py-8 text-center text-panel text-muted-foreground">{target === null ? t(EMPTY_KEYS[scope]) : t("settings.distractions.statistics.empty.one")}</p>
          {:else}
            <div class="statistics-tiles">
              {#each view.tiles as tile (tile.key)}
                <div class="flex min-w-0 flex-col gap-0.5 rounded-floating border border-border bg-card px-3 py-2.5">
                  <span class="truncate text-panel-detail text-muted-foreground">{tile.label}</span>
                  <span class="truncate text-2xl leading-tight font-semibold tabular-nums">{tile.value}</span>
                  {#if tile.detail}<span class="text-panel-detail text-muted-foreground">{tile.detail}</span>{/if}
                </div>
              {/each}
            </div>

            <div class="statistics-panels">
              {#if view.usage.any}
                <StatisticsPanel
                  title={t("settings.distractions.statistics.timePerDay")}
                  subtitle={view.weekly ? t("settings.distractions.statistics.weeklyColumns") : undefined}
                  wide
                >
                  {#snippet aside()}{@render legend(view.usage.legend)}{/snippet}
                  <StatisticsColumns
                    columns={view.usage.columns}
                    ticks={view.usage.ticks}
                    formatTick={formatStatisticsDuration}
                    labels={view.usage.labels}
                    summary={t("settings.distractions.statistics.timePerDay")}
                  />
                </StatisticsPanel>
              {/if}

              {#if view.limits.length > 0}
                <StatisticsPanel title={t("settings.distractions.statistics.byLimit")} wide>
                  {#snippet aside()}
                    {#if view.limits.some((limit) => limit.reference !== null)}
                      <span class="flex items-center gap-1.5 text-panel-detail text-muted-foreground">
                        <span class="statistics-swatch-reference"></span>
                        {t("settings.distractions.statistics.limitNow")}
                      </span>
                    {/if}
                  {/snippet}
                  <div class="statistics-limits">
                    {#each view.limits as limit (limit.id)}
                      <div class="flex min-w-0 flex-col gap-1">
                        <div class="flex min-w-0 items-baseline gap-2">
                          <span class="min-w-0 truncate text-panel font-medium">{limit.name}</span>
                          {#if !limit.enabled}
                            <span class="shrink-0 text-panel-detail text-muted-foreground">{t("settings.distractions.statistics.limitOff")}</span>
                          {/if}
                          {#if limit.budgets.length > 0}
                            <span class="ml-auto shrink-0 text-panel-detail text-muted-foreground tabular-nums">{limit.budgets.join(" · ")}</span>
                          {/if}
                        </div>
                        <StatisticsColumns
                          columns={limit.columns}
                          ticks={limit.ticks}
                          formatTick={formatStatisticsDuration}
                          reference={limit.reference}
                          compact
                          summary={limit.name}
                        />
                        {#if limit.average || limit.daysAbove}
                          <div class="text-panel-detail text-muted-foreground">
                            {#if limit.average}<p>{limit.average}</p>{/if}
                            {#if limit.daysAbove}<p>{limit.daysAbove}</p>{/if}
                          </div>
                        {/if}
                      </div>
                    {/each}
                  </div>
                </StatisticsPanel>
              {/if}

              {#if view.byCategory.length > 0}
                <StatisticsPanel title={t("settings.distractions.statistics.byCategory")} wide={view.wide("byCategory")}>
                  <StatisticsRankedList rows={view.byCategory} />
                </StatisticsPanel>
              {/if}

              {#if view.mostUsed.length > 0}
                <StatisticsPanel title={t("settings.distractions.statistics.mostUsed")} wide={view.wide("mostUsed")}>
                  <StatisticsRankedList rows={view.mostUsed} />
                </StatisticsPanel>
              {/if}

              {#if view.weekday}
                <div class={["statistics-stack", view.wide("weekday") && "wide"]}>
                  {#if view.places.length > 1 || view.devices.length > 1}
                    <div class="statistics-stack-lists">
                      {@render placesPanel(view.places, false)}
                      {@render devicesPanel(view.devices, false)}
                    </div>
                  {/if}
                  <StatisticsPanel title={t("settings.distractions.statistics.byWeekday")} fill>
                    <StatisticsColumns
                      columns={view.weekday.columns}
                      ticks={view.weekday.ticks}
                      formatTick={formatStatisticsDuration}
                      labels={view.weekday.labels}
                      summary={t("settings.distractions.statistics.byWeekday")}
                      fill
                    />
                  </StatisticsPanel>
                </div>
              {:else}
                {@render placesPanel(view.places, view.wide("places"))}
                {@render devicesPanel(view.devices, view.wide("devices"))}
              {/if}

              {#if view.blocks}
                {@const blocksTitle = scope === "limits" ? t("settings.distractions.statistics.limitsReached") : t("settings.distractions.statistics.timesBlocked")}
                <StatisticsPanel title={blocksTitle} wide>
                  {#snippet aside()}{@render legend(view.blocks?.legend ?? [])}{/snippet}
                  <StatisticsColumns
                    columns={view.blocks.columns}
                    ticks={view.blocks.ticks}
                    formatTick={count}
                    labels={view.blocks.labels}
                    summary={blocksTitle}
                  />
                </StatisticsPanel>
              {/if}

              {#if view.mostBlocked.length > 0}
                <StatisticsPanel title={t("settings.distractions.statistics.mostBlocked")} wide={view.wide("mostBlocked")}>
                  <StatisticsRankedList rows={view.mostBlocked} />
                </StatisticsPanel>
              {/if}

              {#if view.heatmap}
                <StatisticsPanel title={t("settings.distractions.statistics.blocksByHour")} wide={view.wide("heatmap")}>
                  <StatisticsHeatmap
                    rows={view.heatmap.rows}
                    max={view.heatmap.max}
                    hourLabels={view.heatmap.hourLabels}
                    summary={t("settings.distractions.statistics.blocksByHour")}
                  />
                </StatisticsPanel>
              {/if}
            </div>

            <p class="text-panel-detail text-muted-foreground">
              {t("settings.distractions.statistics.footnote")}{#if view.truncated}. {t("settings.distractions.statistics.truncated")}{/if}
            </p>
          {/if}
        </div>
      {/if}
    </div>
    <DashboardTooltipLayer {tooltip} root={dialog} />
  </div>
</div>

<style>
  .statistics-overlay {
    padding: calc(var(--safe-area-top) + 1rem) calc(var(--safe-area-right) + 1rem) calc(var(--safe-area-bottom) + 1rem)
      calc(var(--safe-area-left) + 1rem);
  }

  .statistics-dialog { container-type: inline-size; }

  .statistics-header {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto auto;
    grid-template-areas: "title ranges close";
    align-items: center;
    gap: 0.5rem 0.75rem;
    padding: 1rem 1.25rem 0.25rem;
  }
  .statistics-title { grid-area: title; }
  .statistics-ranges { grid-area: ranges; }
  .statistics-close { grid-area: close; }

  .statistics-body { container-type: inline-size; }

  .statistics-tiles,
  .statistics-panels {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 0.75rem;
  }
  /* The lists above the chart keep their own height, and the chart takes what is left of the row. */
  .statistics-stack,
  .statistics-stack-lists {
    display: flex;
    min-width: 0;
    flex-direction: column;
    gap: 0.75rem;
  }
  .statistics-stack.wide { grid-column: 1 / -1; }
  .statistics-limits {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(15rem, 100%), 1fr));
    gap: 1rem 1.5rem;
  }

  .statistics-swatch { width: 0.5rem; height: 0.5rem; flex-shrink: 0; border-radius: 2px; }
  .statistics-swatch-missing {
    background: repeating-linear-gradient(135deg, color-mix(in oklab, var(--muted-foreground) 45%, transparent) 0 1px, transparent 1px 3px);
    outline: 1px solid color-mix(in oklab, var(--muted-foreground) 30%, transparent);
  }
  .statistics-swatch-reference {
    width: 0.875rem;
    flex-shrink: 0;
    border-top: 1px dashed var(--muted-foreground);
  }

  .dialog-icon-button {
    display: grid;
    width: 1.75rem;
    height: 1.75rem;
    place-items: center;
    border-radius: 0.375rem;
    color: var(--muted-foreground);
  }
  .dialog-icon-button:hover { background: var(--accent); color: var(--foreground); }

  /* The periods move under the title when the header cannot hold them beside it. */
  @container (max-width: 34rem) {
    .statistics-header {
      grid-template-columns: minmax(0, 1fr) auto;
      grid-template-areas: "title close" "ranges ranges";
    }
  }
  @container (min-width: 18rem) {
    .statistics-tiles { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  }
  @container (min-width: 40rem) {
    .statistics-tiles { grid-template-columns: repeat(4, minmax(0, 1fr)); }
  }
  @container (min-width: 44rem) {
    .statistics-panels { grid-template-columns: repeat(2, minmax(0, 1fr)); }
    /* A stack with the whole row puts the lists beside the chart. */
    .statistics-stack.wide {
      display: grid;
      grid-auto-columns: minmax(0, 1fr);
      grid-auto-flow: column;
    }
  }

  @media (pointer: coarse) {
    .dialog-icon-button { width: 2.5rem; height: 2.5rem; }
    .statistics-range { height: 2rem; padding-inline: 0.625rem; }
  }

  /* A narrow window gives the dashboard the whole screen, because a floating frame would only take room from the charts. */
  @media (max-width: 40rem) {
    .statistics-overlay {
      padding: var(--safe-area-top) var(--safe-area-right) var(--safe-area-bottom) var(--safe-area-left);
    }
    .statistics-dialog { max-height: none; border: 0; border-radius: 0; }
  }
</style>
