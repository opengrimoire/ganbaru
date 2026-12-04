<script lang="ts">
  import type { Snippet } from "svelte";
  import Bot from "@lucide/svelte/icons/bot";
  import CircleDashed from "@lucide/svelte/icons/circle-dashed";
  import Diamond from "@lucide/svelte/icons/diamond";
  import X from "@lucide/svelte/icons/x";
  import { getEventColor } from "$lib/calendar/utils";
  import { formatDateLabel, formatDateRange, formatDateTime, formatNumber, formatRelativeDays } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type {
    ProjectDashboardBreakdownRow,
    ProjectDashboardDimension,
    ProjectDashboardSlices,
    ProjectDashboardTaskAggregates,
    ProjectPriorityConfig,
    ProjectStatus,
    ProjectTask,
  } from "$lib/projects/types";
  import {
    projectPriorityDisplayLabel,
    projectStatusBadgeDotStyle,
    projectTaskTypeLabel,
  } from "$lib/projects/display";
  import {
    DASHBOARD_TYPE_ORDER,
    dashboardActiveSlices,
    dashboardBreakdownRows,
    dashboardBurnup,
    dashboardDaysFrom,
    dashboardDueCalendar,
    dashboardDueGroups,
    dashboardForecast,
    dashboardHistoryDays,
    dashboardLeadBuckets,
    dashboardPercent,
    dashboardPercentile,
    dashboardRangeStart,
    dashboardRanges,
    dashboardSliceValue,
    dashboardTrendWeeks,
    dashboardWeekTotals,
    isDashboardTaskType,
    toggleDashboardSlice,
    type DashboardCalendarDay,
    type DashboardForecast,
    type DashboardLeadBucket,
    type DashboardRange,
    type DashboardWeekTotal,
  } from "$lib/projects/dashboard";
  import { isAgentParticipantId } from "$lib/chat/agents/agent-participant-id";
  import { assigneePeople } from "$lib/projects/assignees";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import { getProjectPeople } from "$lib/stores/project-people.svelte";
  import SharePersonAvatar from "$lib/components/sharing/SharePersonAvatar.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import DashboardBreakdown, { type DashboardBreakdownItem } from "./dashboard/DashboardBreakdown.svelte";
  import DashboardBurnup from "./dashboard/DashboardBurnup.svelte";
  import DashboardDueCalendar from "./dashboard/DashboardDueCalendar.svelte";
  import DashboardLeadTimes, { type DashboardLeadTimeDot } from "./dashboard/DashboardLeadTimes.svelte";
  import DashboardMiniBars, { type DashboardMiniBar } from "./dashboard/DashboardMiniBars.svelte";
  import DashboardPanel from "./dashboard/DashboardPanel.svelte";
  import DashboardSparkline, { type DashboardSparkPoint } from "./dashboard/DashboardSparkline.svelte";
  import DashboardTooltipLayer from "./dashboard/DashboardTooltipLayer.svelte";
  import { dashboardTooltipText, setDashboardTooltip, type DashboardTooltipContent } from "./dashboard/tooltip.svelte";

  let {
    projectId,
    statuses,
    priorities,
    todayDate,
    aggregates,
    slices,
    loading,
    filtersActive,
    loadError,
    onSlicesChange,
    onRetry,
    onOpenTask,
    mobileLayout = false,
  }: {
    projectId: string | null;
    statuses: ProjectStatus[];
    priorities: ProjectPriorityConfig[];
    todayDate: string;
    /** Counts and series for the current dashboard query; undefined until its first answer. */
    aggregates?: ProjectDashboardTaskAggregates;
    /** Values the dashboard is narrowed to by clicking its charts. */
    slices: ProjectDashboardSlices;
    /** Whether a newer answer is on its way, so the current one is shown dimmed. */
    loading: boolean;
    /** Whether filters narrow the tasks, so an empty answer means no match rather than an empty project. */
    filtersActive: boolean;
    loadError: string | null;
    onSlicesChange: (slices: ProjectDashboardSlices) => void;
    onRetry: () => unknown;
    onOpenTask: (task: ProjectTask) => void;
    mobileLayout?: boolean;
  } = $props();

  /** Days the open work sparkline covers. */
  const SPARKLINE_DAYS = 30;
  /** Tasks the attention list shows per group before summarizing the rest. */
  const ATTENTION_ROWS = 5;
  /** Farthest back the completion scatter reaches, matching the year of completions the query returns. */
  const LEAD_TIME_DAYS = 365;

  const projects = useProjects();
  const theme = getTheme();
  const localization = getLocalization();
  const { t } = localization;
  const projectPeople = getProjectPeople();
  const tooltip = setDashboardTooltip();

  let root = $state<HTMLDivElement>();

  $effect(() => {
    if (projectId) projectPeople.ensureAgents(projectId);
  });

  const labels = $derived(projectId ? projectPeople.labels(projectId) : undefined);
  const peopleRead = $derived(projectId ? projectPeople.read(projectId) : null);
  const peopleView = $derived(peopleRead ? assigneePeople(peopleRead, projectPeople.ownPerson()) : null);
  const knownPeople = $derived(peopleView?.phase === "ready" ? peopleView.candidates.known : []);
  /** Work per person only means something when the project has members besides the viewer. */
  const sharedProject = $derived.by(() => {
    if (peopleRead?.phase === "loaded") return peopleRead.access.sharing === "shared";
    if (peopleRead?.phase === "loading" && peopleRead.previous?.kind === "access") return peopleRead.previous.access.sharing === "shared";
    return false;
  });

  const tasksById = $derived(new Map(projects.tasks.filter((task) => task.projectId === projectId).map((task) => [task.id, task])));
  const projectTags = $derived(
    projects.tags.filter((tag) => tag.projectId === projectId).sort((first, second) => first.orderKey.localeCompare(second.orderKey)),
  );

  let chosenRange = $state<{ projectId: string | null; range: DashboardRange } | null>(null);
  let chosenDimension = $state<ProjectDashboardDimension>("status");
  let selectedDay = $state<{ projectId: string | null; date: string } | null>(null);

  const daily = $derived(aggregates?.dailyFlow ?? []);
  const historyDays = $derived(dashboardHistoryDays(daily, todayDate));
  const ranges = $derived(dashboardRanges(historyDays));
  const range = $derived.by((): DashboardRange => {
    const chosen = chosenRange?.projectId === projectId ? chosenRange.range : null;
    if (chosen && ranges.includes(chosen)) return chosen;
    return ranges.includes("3m") ? "3m" : "all";
  });
  const rangeStart = $derived(dashboardRangeStart(range, todayDate, historyDays));
  const burnup = $derived(dashboardBurnup(daily, rangeStart, todayDate));
  const open = $derived(aggregates ? aggregates.total - aggregates.completed : 0);
  const forecast = $derived(dashboardForecast(daily, todayDate, open));

  const recentOpen = $derived(
    dashboardBurnup(daily, shiftDays(todayDate, -(SPARKLINE_DAYS - 1)), todayDate).map(
      (point): DashboardSparkPoint => ({ date: point.date, value: point.scope - point.done, label: shortDate(point.date) }),
    ),
  );
  const openChange = $derived(recentOpen.length > 7 ? (recentOpen.at(-1)?.value ?? 0) - (recentOpen.at(-8)?.value ?? 0) : 0);
  const trendWeeks = $derived(dashboardTrendWeeks(historyDays));
  const doneWeeks = $derived(
    dashboardWeekTotals(daily.map((day) => ({ date: day.date, value: day.completed })), todayDate, trendWeeks),
  );
  const doneAverage = $derived(doneWeeks.reduce((sum, week) => sum + week.value, 0) / Math.max(doneWeeks.length, 1));
  const dueAhead = $derived(
    Array.from({ length: 7 }, (_, offset) => {
      const date = shiftDays(todayDate, offset);
      return { date, open: aggregates?.dueDays.find((day) => day.date === date)?.open ?? 0 };
    }),
  );

  const allLeadTimes = $derived((aggregates?.leadTimes ?? []).map((entry) => entry.days));
  const leadMedian = $derived(dashboardPercentile(allLeadTimes, 0.5));
  const leadTypical = $derived(dashboardPercentile(allLeadTimes, 0.85));
  const leadBuckets = $derived(dashboardLeadBuckets(allLeadTimes));
  /** The color done work wears in every chart: the project's first done status, so it matches the status bar. */
  const doneColor = $derived.by(() => {
    const status = statuses.find((entry) => entry.category === "done" && !entry.deletedAt);
    return status ? getEventColor(status.color, theme.current).bg : "var(--primary)";
  });
  const leadStart = $derived(rangeStart > shiftDays(todayDate, -(LEAD_TIME_DAYS - 1)) ? rangeStart : shiftDays(todayDate, -(LEAD_TIME_DAYS - 1)));
  const leadDots = $derived(
    (aggregates?.leadTimes ?? []).flatMap((entry): DashboardLeadTimeDot[] => {
      const task = tasksById.get(entry.taskId);
      if (!task || entry.completedDate < leadStart) return [];
      return [{ taskId: entry.taskId, title: task.title, completedDate: entry.completedDate, days: entry.days }];
    }),
  );
  const visibleLeadTimes = $derived(leadDots.map((dot) => dot.days));
  const visibleMedian = $derived(dashboardPercentile(visibleLeadTimes, 0.5));
  const visibleTypical = $derived(dashboardPercentile(visibleLeadTimes, 0.85));

  const statusRows = $derived(
    dashboardBreakdownRows(aggregates?.breakdowns ?? [], "status", statuses.map((status) => status.id)),
  );
  const dimensions = $derived.by((): ProjectDashboardDimension[] => {
    const rows = aggregates?.breakdowns ?? [];
    const keys = (dimension: ProjectDashboardDimension) => rows.filter((row) => row.dimension === dimension).map((row) => row.key);
    const available: ProjectDashboardDimension[] = ["status", "priority"];
    if (sharedProject || keys("assignee").some((key) => key !== "")) available.push("assignee");
    if (keys("tag").some((key) => key !== "")) available.push("tag");
    if (keys("type").length > 1) available.push("type");
    return available;
  });
  const dimension = $derived(dimensions.includes(chosenDimension) ? chosenDimension : "status");
  const breakdownItems = $derived(breakdownFor(dimension));
  const activeSlices = $derived(dashboardActiveSlices(slices));

  const dueWeeks = $derived(dashboardDueCalendar(aggregates?.dueDays ?? [], todayDate));
  const dueRangeLabel = $derived.by(() => {
    const first = dueWeeks[0]?.[0]?.date;
    const last = dueWeeks.at(-1)?.at(-1)?.date;
    if (!first || !last) return "";
    return formatDateRange(localization.locale, utcDate(first), utcDate(last), { month: "short", day: "numeric", timeZone: "UTC" });
  });
  const dueTasks = $derived(listedTasks(aggregates?.dueTaskIds));
  const day = $derived(selectedDay?.projectId === projectId ? selectedDay.date : null);
  const dayTasks = $derived(day ? dueTasks.filter((task) => task.dueDate === day) : []);
  const upcomingGroups = $derived(dashboardDueGroups(dueTasks.filter((task) => task.dueDate !== undefined && task.dueDate >= todayDate)));

  const attentionGroups = $derived(
    aggregates
      ? [
          { key: "overdue", label: t("projects.dashboard.overdue"), total: aggregates.overdue, tasks: listedTasks(aggregates.overdueTaskIds), tone: "text-destructive" },
          { key: "blocked", label: t("projects.dashboard.blocked"), total: aggregates.blocked, tasks: listedTasks(aggregates.blockedTaskIds), tone: "text-muted-foreground" },
          { key: "stalled", label: t("projects.dashboard.stalled"), total: aggregates.stalled, tasks: listedTasks(aggregates.stalledTaskIds), tone: "text-muted-foreground" },
          { key: "unscheduled", label: t("projects.dashboard.unscheduled"), total: aggregates.unscheduledDue, tasks: listedTasks(aggregates.unscheduledTaskIds), tone: "text-muted-foreground" },
        ].filter((group) => group.total > 0)
      : [],
  );

  function shiftDays(date: string, days: number): string {
    const shifted = new Date(`${date}T00:00:00Z`);
    shifted.setUTCDate(shifted.getUTCDate() + days);
    return shifted.toISOString().slice(0, 10);
  }

  function listedTasks(ids: readonly string[] | undefined): ProjectTask[] {
    return (ids ?? []).flatMap((id) => {
      const task = tasksById.get(id);
      return task ? [task] : [];
    });
  }

  function count(value: number): string {
    return formatNumber(localization.locale, value);
  }

  function days(value: number): string {
    return t("projects.dashboard.days", formatNumber(localization.locale, value, { maximumFractionDigits: value < 10 ? 1 : 0 }));
  }

  function utcDate(date: string): Date {
    return new Date(`${date}T00:00:00Z`);
  }

  function shortDate(date: string): string {
    const year = date.slice(0, 4) === todayDate.slice(0, 4) ? {} : { year: "numeric" as const };
    return formatDateTime(localization.locale, utcDate(date), { month: "short", day: "numeric", ...year, timeZone: "UTC" });
  }

  function weekSpan(week: DashboardWeekTotal): string {
    return formatDateRange(localization.locale, utcDate(week.start), utcDate(week.end), { month: "short", day: "numeric", timeZone: "UTC" });
  }

  function dueGroupLabel(date: string): string {
    const offset = dashboardDaysFrom(todayDate, date);
    if (offset === 0) return t("format.relativeDaysToday");
    if (offset === 1) return t("projects.dashboard.tomorrow");
    const year = date.slice(0, 4) === todayDate.slice(0, 4) ? {} : { year: "numeric" as const };
    return formatDateLabel(localization.locale, utcDate(date), { weekday: "short", month: "short", day: "numeric", ...year, timeZone: "UTC" });
  }

  /** When open work ends at the recent pace; nothing when it never would, since the chart already shows why. */
  function forecastText(value: DashboardForecast): string | undefined {
    return value.kind === "date" ? t("projects.dashboard.forecastDate", shortDate(value.date)) : undefined;
  }

  function personName(personId: string): string {
    const label = labels?.(personId) ?? null;
    const person = knownPeople.find((entry) => entry.personId === personId) ?? null;
    if (label?.isSelf ?? person?.isSelf) return t("contacts.you");
    if (isAgentParticipantId(personId)) return label?.name ?? t("projects.assignees.removedAgent");
    return label?.name ?? person?.name ?? t("projects.assignees.formerPerson");
  }

  /** The name a breakdown value reads as, used by its row and by the slice chip it creates. */
  function sliceLabel(target: ProjectDashboardDimension, key: string): string {
    if (target === "status") return projects.statusById(key)?.name ?? key;
    if (target === "priority") return projectPriorityDisplayLabel(key, priorities, t);
    if (target === "assignee") return key === "" ? t("projects.dashboard.unassigned") : personName(key);
    if (target === "tag") return key === "" ? t("projects.dashboard.noTags") : (projects.tagById(key)?.name ?? key);
    return isDashboardTaskType(key) ? projectTaskTypeLabel(key, t) : key;
  }

  function breakdownOrder(target: ProjectDashboardDimension, rows: readonly ProjectDashboardBreakdownRow[]): string[] {
    if (target === "status") return statuses.map((status) => status.id);
    if (target === "priority") return priorities.map((priority) => priority.id);
    if (target === "tag") return projectTags.map((tag) => tag.id);
    if (target === "type") return [...DASHBOARD_TYPE_ORDER];
    const own = rows.find((row) => row.key !== "" && (labels?.(row.key)?.isSelf ?? false));
    const others = rows
      .filter((row) => row.key !== "" && row !== own)
      .map((row) => row.key)
      .sort((first, second) => personName(first).localeCompare(personName(second), localization.locale));
    return own ? [own.key, ...others] : others;
  }

  function breakdownFor(target: ProjectDashboardDimension): DashboardBreakdownItem[] {
    const rows = (aggregates?.breakdowns ?? []).filter((row) => row.dimension === target);
    return dashboardBreakdownRows(rows, target, breakdownOrder(target, rows)).map((row) => ({
      key: row.key,
      label: sliceLabel(target, row.key),
      open: row.open,
      completed: row.completed,
      overdue: row.overdue,
    }));
  }

  function describeBreakdown(item: DashboardBreakdownItem): DashboardTooltipContent {
    return {
      title: item.label,
      rows: [
        { label: t("projects.dashboard.done"), value: count(item.completed), color: "var(--dashboard-done)" },
        { label: t("projects.dashboard.openWork"), value: count(item.open - item.overdue), color: "color-mix(in oklab, var(--muted-foreground) 40%, transparent)" },
        { label: t("projects.dashboard.overdue"), value: count(item.overdue), color: "var(--destructive)" },
      ],
    };
  }

  function describeDay(entry: Pick<DashboardCalendarDay, "date" | "open" | "milestones">): DashboardTooltipContent {
    const rows = [{ label: t("projects.dashboard.due"), value: count(entry.open) }];
    if (entry.milestones > 0) rows.push({ label: t("projects.dashboard.milestones"), value: count(entry.milestones) });
    return { title: dueGroupLabel(entry.date), rows };
  }

  function toggleSlice(target: ProjectDashboardDimension, key: string | undefined): void {
    onSlicesChange(toggleDashboardSlice(slices, target, key));
  }

  function overdueLabel(task: ProjectTask): string {
    return task.dueDate ? formatRelativeDays(t, dashboardDaysFrom(todayDate, task.dueDate)) : "";
  }

  function attentionMeta(key: string, task: ProjectTask): string {
    if (key === "overdue") return overdueLabel(task);
    if (key === "blocked") return task.blockerReason?.trim() ?? "";
    if (key === "unscheduled" && task.dueDate) return dueGroupLabel(task.dueDate);
    return "";
  }

  function dueTimeLabel(task: ProjectTask): string {
    if (!task.dueTime) return "";
    return formatDateTime(localization.locale, new Date(`1970-01-01T${task.dueTime}Z`), { hour: "numeric", minute: "2-digit", timeZone: "UTC" });
  }

  function statusDot(task: ProjectTask): string {
    return projectStatusBadgeDotStyle(projects.statusById(task.statusId), theme.current);
  }

  function doneWeekBars(weeks: DashboardWeekTotal[]): DashboardMiniBar[] {
    return weeks.map((week) => ({
      key: week.end,
      value: week.value,
      tooltip: { title: weekSpan(week), rows: [{ label: t("projects.dashboard.done"), value: count(week.value), color: "var(--dashboard-done)" }] },
    }));
  }

  function dueAheadBars(entries: Array<{ date: string; open: number }>): DashboardMiniBar[] {
    return entries.map((entry) => ({ key: entry.date, value: entry.open, tooltip: describeDay({ ...entry, milestones: 0 }) }));
  }

  function leadBucketBars(buckets: DashboardLeadBucket[]): DashboardMiniBar[] {
    return buckets.map((bucket) => ({
      key: String(bucket.from),
      value: bucket.count,
      tooltip: { title: leadBucketRange(bucket), rows: [{ label: t("projects.dashboard.tasks"), value: count(bucket.count), color: "var(--dashboard-done)" }] },
    }));
  }

  function leadBucketRange(bucket: DashboardLeadBucket): string {
    if (bucket.to === null) return t("projects.dashboard.leadBucketOver", days(bucket.from));
    if (bucket.from === 0) return t("projects.dashboard.leadBucketUnder", days(bucket.to));
    return t("projects.dashboard.leadBucketBetween", count(bucket.from), days(bucket.to));
  }

  function statusTooltip(status: ProjectStatus | undefined, key: string, total: number): DashboardTooltipContent {
    return { title: status?.name ?? key, rows: [{ label: t("projects.dashboard.tasks"), value: count(total) }] };
  }
</script>

{#snippet kpi(label: string, value: string, detail: string, tone: string, visual: Snippet | null)}
  <div class="dashboard-kpi flex min-w-0 flex-col gap-0.5 rounded-floating border border-border bg-card px-3 py-2.5">
    <p class="truncate text-panel-detail text-muted-foreground">{label}</p>
    <div class="flex min-w-0 flex-1 items-end justify-between gap-3">
      <div class="min-w-0 shrink">
        <p class="truncate text-2xl leading-tight font-semibold tabular-nums {tone}">{value}</p>
        <p class="truncate text-panel-detail text-muted-foreground">{detail}</p>
      </div>
      {#if visual}{@render visual()}{/if}
    </div>
  </div>
{/snippet}

{#snippet taskRow(task: ProjectTask, meta: string, metaTone: string)}
  <button type="button" class="menu-item" onclick={() => onOpenTask(task)}>
    <span class="size-2 shrink-0 rounded-full" style={statusDot(task)} aria-hidden="true"></span>
    <span class="min-w-0 flex-1 truncate">{task.title}</span>
    {#if task.milestone}<Diamond class="text-muted-foreground" aria-label={t("projects.dashboard.milestone")} />{/if}
    {#if meta}<span class="max-w-[45%] shrink-0 truncate text-panel-detail {metaTone}">{meta}</span>{/if}
  </button>
{/snippet}

{#snippet groupLabel(label: string, total: number | null)}
  <div class="menu-label flex items-baseline justify-between gap-2">
    <span class="truncate">{label}</span>
    {#if total !== null}<span class="tabular-nums">{count(total)}</span>{/if}
  </div>
{/snippet}

{#snippet emptyLine(message: string)}
  <p class="px-2 py-1.5 text-panel-detail text-muted-foreground">{message}</p>
{/snippet}

{#snippet legendItem(label: string, swatch: string)}
  <span class="flex items-center gap-1.5 text-panel-detail text-muted-foreground">
    <span class="shrink-0 {swatch}" aria-hidden="true"></span>{label}
  </span>
{/snippet}

{#snippet personMarker(item: DashboardBreakdownItem)}
  {@const person = knownPeople.find((entry) => entry.personId === item.key)}
  {#if person}
    <SharePersonAvatar personKey={person.personKey} name={item.label} hue={person.hue} isSelf={person.isSelf} size={18} />
  {:else if isAgentParticipantId(item.key)}
    <Bot class="size-4.5 shrink-0 text-muted-foreground" aria-hidden="true" />
  {:else}
    <CircleDashed class="size-4.5 shrink-0 text-muted-foreground" aria-hidden="true" />
  {/if}
{/snippet}

<div
  bind:this={root}
  class="project-dashboard relative h-full min-h-0 text-panel"
  class:mobile={mobileLayout}
  style:--dashboard-done={doneColor}
  onscrollcapture={() => tooltip.clear()}
>
  {#if !aggregates}
    {#if loadError}
      <Notice layout="fill" class="text-sm" message={t("projects.dashboard.loadFailed")} copy={loadError} {onRetry} />
    {:else}
      <Loading layout="fill" />
    {/if}
  {:else if aggregates.total === 0 && activeSlices.length === 0}
    <div class="flex h-full flex-col items-center justify-center gap-1 p-6 text-center">
      <p class="panel-heading">{filtersActive ? t("projects.dashboard.noMatches") : t("projects.dashboard.emptyTitle")}</p>
      {#if !filtersActive}<p class="max-w-sm text-panel-detail text-muted-foreground">{t("projects.dashboard.emptyHint")}</p>{/if}
    </div>
  {:else}
    {@const percent = dashboardPercent(aggregates.completed, aggregates.total)}
    <div class="dashboard-layout transition-opacity" class:opacity-60={loading}>
      {#if loadError}
        <Notice class="shrink-0 text-sm" message={t("projects.dashboard.loadFailed")} copy={loadError} {onRetry} />
      {/if}

      {#if activeSlices.length > 0}
        <div class="flex shrink-0 flex-wrap items-center gap-1.5 text-panel-detail">
          <span class="text-muted-foreground">{t("projects.dashboard.slicedBy")}</span>
          {#each activeSlices as slice (slice.dimension)}
            {@const label = sliceLabel(slice.dimension, slice.key)}
            <button
              type="button"
              class="flex h-6 items-center gap-1 rounded-full bg-accent pr-1 pl-2.5 hover:bg-accent/70"
              aria-label={t("projects.dashboard.removeSlice", label)}
              data-app-tooltip={t("projects.dashboard.removeSlice", label)}
              onclick={() => toggleSlice(slice.dimension, undefined)}
            >
              <span class="text-muted-foreground">{t("projects.dashboard.dimension", slice.dimension)}:</span>
              <span class="max-w-40 truncate">{label}</span>
              <X class="size-3.5 text-muted-foreground" aria-hidden="true" />
            </button>
          {/each}
          <button type="button" class="h-6 rounded-full px-2 text-muted-foreground hover:text-foreground" onclick={() => onSlicesChange({})}>
            {t("projects.dashboard.clearSlices")}
          </button>
        </div>
      {/if}

      <div class="dashboard-kpis">
        <div class="dashboard-kpi dashboard-progress flex min-w-0 flex-col gap-0.5 rounded-floating border border-border bg-card px-3 py-2.5">
          <div class="flex min-w-0 items-baseline justify-between gap-2 text-panel-detail text-muted-foreground">
            <p class="truncate">{t("projects.dashboard.progress")}</p>
            <p class="shrink-0 tabular-nums">{t("projects.dashboard.progressDetail", count(aggregates.completed), count(aggregates.total))}</p>
          </div>
          <p class="truncate text-2xl leading-tight font-semibold tabular-nums">{formatNumber(localization.locale, percent / 100, { style: "percent" })}</p>
          <div class="flex h-lh min-w-0 items-center gap-0.5 text-panel-detail">
            {#each statusRows as row (row.key)}
              {@const status = statuses.find((entry) => entry.id === row.key)}
              {@const total = row.open + row.completed}
              {@const selected = slices.statusId === row.key}
              {@const content = statusTooltip(status, row.key, total)}
              {#if total > 0}
                <button
                  type="button"
                  class="flex h-full min-w-1.5 items-center transition-opacity {slices.statusId !== undefined && !selected ? 'opacity-40 hover:opacity-100' : ''}"
                  style:flex-grow={total}
                  style:flex-basis="0"
                  aria-pressed={selected}
                  aria-label={dashboardTooltipText(content)}
                  {@attach tooltip.trigger(() => statusTooltip(status, row.key, total))}
                  onclick={() => toggleSlice("status", row.key)}
                >
                  <span class="block h-2 w-full rounded-sm" style={projectStatusBadgeDotStyle(status, theme.current)}></span>
                </button>
              {/if}
            {:else}
              <span class="h-2 w-full rounded-sm bg-muted"></span>
            {/each}
          </div>
        </div>

        {#snippet openVisual()}
          <DashboardSparkline points={recentOpen} valueLabel={t("projects.dashboard.open")} format={count} label={t("projects.dashboard.openChange", count(openChange))} />
        {/snippet}
        {@render kpi(
          t("projects.dashboard.open"),
          count(open),
          openChange === 0
            ? t("projects.dashboard.openSteady")
            : t("projects.dashboard.openChange", formatNumber(localization.locale, openChange, { signDisplay: "always" })),
          "",
          openVisual,
        )}

        {#snippet doneVisual()}
          <DashboardMiniBars bars={doneWeekBars(doneWeeks)} color="var(--dashboard-done)" />
        {/snippet}
        {@render kpi(
          t("projects.dashboard.doneThisWeek"),
          count(doneWeeks.at(-1)?.value ?? 0),
          t("projects.dashboard.weeklyAverage", formatNumber(localization.locale, doneAverage, { maximumFractionDigits: 1 })),
          "",
          doneVisual,
        )}

        {#snippet overdueVisual()}
          <DashboardMiniBars
            bars={dueAheadBars(dueAhead)}
            color="var(--muted-foreground)"
            emphasizeLast={false}
          />
        {/snippet}
        {@render kpi(
          t("projects.dashboard.overdue"),
          count(aggregates.overdue),
          t("projects.dashboard.dueSoon", count(aggregates.dueThisWeek)),
          aggregates.overdue > 0 ? "text-destructive" : "",
          overdueVisual,
        )}

        {#snippet leadVisual()}
          <DashboardMiniBars
            bars={leadBucketBars(leadBuckets)}
            color="var(--dashboard-done)"
            emphasizeLast={false}
          />
        {/snippet}
        {@render kpi(
          t("projects.dashboard.timeToDone"),
          leadMedian === null ? "-" : days(leadMedian),
          leadTypical === null ? t("projects.dashboard.timeToDoneNone") : t("projects.dashboard.timeToDoneTypical", days(leadTypical)),
          "",
          allLeadTimes.length > 0 ? leadVisual : null,
        )}
      </div>

      <div class="dashboard-row dashboard-main">
        <DashboardPanel title={t("projects.dashboard.burnup")} subtitle={forecastText(forecast)} scroll={false} class="dashboard-burnup">
          {#snippet aside()}
            <div class="flex items-center gap-0.5" role="group" aria-label={t("projects.dashboard.rangeLabel")}>
              {#each ranges as option (option)}
                <button
                  type="button"
                  class="h-6 rounded-sm px-1.5 text-panel-detail {option === range ? 'bg-accent text-foreground' : 'text-muted-foreground hover:text-foreground'}"
                  aria-pressed={option === range}
                  onclick={() => (chosenRange = { projectId, range: option })}
                >
                  {t("projects.dashboard.range", option)}
                </button>
              {/each}
            </div>
          {/snippet}
          <div class="flex size-full min-h-0 flex-col gap-1">
            <div class="flex shrink-0 flex-wrap gap-x-3 gap-y-0.5">
              {@render legendItem(t("projects.dashboard.done"), "size-2 rounded-sm bg-(--dashboard-done)")}
              {@render legendItem(t("projects.dashboard.openWork"), "size-2 rounded-sm bg-muted-foreground/25")}
              {@render legendItem(t("projects.dashboard.scope"), "h-0.5 w-3 bg-muted-foreground")}
              {#if forecast.kind === "date"}
                {@render legendItem(t("projects.dashboard.forecast"), "h-0 w-3 border-t-2 border-dashed border-muted-foreground")}
              {/if}
            </div>
            <div class="min-h-0 flex-1">
              <DashboardBurnup
                points={burnup}
                {forecast}
                summary={t("projects.dashboard.burnupSummary", count(aggregates.completed), count(open), forecastText(forecast) ?? null)}
              />
            </div>
          </div>
        </DashboardPanel>

        <DashboardPanel title={t("projects.dashboard.breakdown")} class="dashboard-breakdown">
          {#snippet aside()}
            {#if dimensions.length > 1}
              <div class="flex flex-wrap items-center gap-0.5" role="group" aria-label={t("projects.dashboard.breakdownBy")}>
                {#each dimensions as option (option)}
                  <button
                    type="button"
                    class="h-6 rounded-sm px-1.5 text-panel-detail {option === dimension ? 'bg-accent text-foreground' : 'text-muted-foreground hover:text-foreground'}"
                    aria-pressed={option === dimension}
                    onclick={() => (chosenDimension = option)}
                  >
                    {t("projects.dashboard.dimension", option)}
                  </button>
                {/each}
              </div>
            {/if}
          {/snippet}
          <div class="flex flex-wrap gap-x-3 gap-y-0.5 px-2 pb-1">
            {@render legendItem(t("projects.dashboard.done"), "size-2 rounded-sm bg-(--dashboard-done)")}
            {@render legendItem(t("projects.dashboard.openWork"), "size-2 rounded-sm bg-muted-foreground/40")}
            {@render legendItem(t("projects.dashboard.overdue"), "size-2 rounded-sm bg-destructive")}
          </div>
          <DashboardBreakdown
            items={breakdownItems}
            selectedKey={dashboardSliceValue(slices, dimension)}
            leading={dimension === "assignee" ? personMarker : undefined}
            describe={describeBreakdown}
            onToggle={(key) => toggleSlice(dimension, key)}
          />
        </DashboardPanel>
      </div>

      <div class="dashboard-row dashboard-bottom">
        <DashboardPanel title={t("projects.dashboard.needsAttention")}>
          {#each attentionGroups as group (group.key)}
            {@render groupLabel(group.label, group.total)}
            {#each group.tasks.slice(0, ATTENTION_ROWS) as task (task.id)}
              {@render taskRow(task, attentionMeta(group.key, task), group.tone)}
            {/each}
            {#if group.total > Math.min(group.tasks.length, ATTENTION_ROWS)}
              <p class="px-2 py-1 text-panel-detail text-muted-foreground">
                {t("projects.dashboard.more", count(group.total - Math.min(group.tasks.length, ATTENTION_ROWS)))}
              </p>
            {/if}
          {:else}
            {@render emptyLine(t("projects.dashboard.nothingNeedsAttention"))}
          {/each}
        </DashboardPanel>

        {#snippet dueRange()}
          <span class="truncate text-panel-detail text-muted-foreground">{dueRangeLabel}</span>
        {/snippet}
        <DashboardPanel title={t("projects.dashboard.dueCalendar")} scroll={false} aside={dueRange}>
          <div class="dashboard-due min-h-0">
            <div class="dashboard-due-layout min-h-0">
              <div class="dashboard-due-grid min-h-0 min-w-0">
                <DashboardDueCalendar
                  weeks={dueWeeks}
                  selected={day}
                  describe={describeDay}
                  onSelect={(date) => (selectedDay = date ? { projectId, date } : null)}
                />
              </div>
              <div class="dashboard-due-list -mx-1.5 min-h-0 min-w-0 flex-1 overflow-y-auto overscroll-contain">
                {#if day}
                  {@render groupLabel(dueGroupLabel(day), dayTasks.length)}
                  {#each dayTasks as task (task.id)}
                    {@render taskRow(task, dueTimeLabel(task), "text-muted-foreground")}
                  {:else}
                    {@render emptyLine(t("projects.dashboard.nothingDueOnDay"))}
                  {/each}
                {:else}
                  {#each upcomingGroups as group (group.date)}
                    {@render groupLabel(dueGroupLabel(group.date), null)}
                    {#each group.tasks as task (task.id)}
                      {@render taskRow(task, dueTimeLabel(task), "text-muted-foreground")}
                    {/each}
                  {:else}
                    {@render emptyLine(t("projects.dashboard.noUpcoming"))}
                  {/each}
                {/if}
              </div>
            </div>
          </div>
        </DashboardPanel>

        <DashboardPanel title={t("projects.dashboard.leadTimes")} scroll={false}>
          {#snippet aside()}
            {#if visibleMedian !== null}
              {@render legendItem(`${t("projects.dashboard.median")} ${days(visibleMedian)}`, "h-px w-3 bg-foreground/50")}
            {/if}
            {#if visibleTypical !== null && visibleTypical !== visibleMedian}
              {@render legendItem(`${t("projects.dashboard.typical")} ${days(visibleTypical)}`, "h-0 w-3 border-t border-dashed border-foreground/50")}
            {/if}
          {/snippet}
          {#if leadDots.length === 0}
            <div class="flex size-full items-center justify-center p-2 text-center text-panel-detail text-muted-foreground">
              {t("projects.dashboard.leadTimesEmpty")}
            </div>
          {:else}
            <DashboardLeadTimes
              dots={leadDots}
              start={leadStart}
              today={todayDate}
              median={visibleMedian}
              typical={visibleTypical}
              summary={`${t("projects.dashboard.leadTimes")}: ${t("projects.dashboard.timeToDoneMedian", days(visibleMedian ?? 0))}`}
              formatDays={days}
              onOpen={(taskId) => {
                const task = tasksById.get(taskId);
                if (task) onOpenTask(task);
              }}
            />
          {/if}
        </DashboardPanel>
      </div>
    </div>
  {/if}
  <DashboardTooltipLayer {tooltip} {root} />
</div>

<style>
  /* The dashboard fits its pane on desktop and stacks into one scrolling column when the pane is too small. */
  .project-dashboard {
    container-type: size;
  }

  .dashboard-layout {
    display: flex;
    height: 100%;
    flex-direction: column;
    gap: 0.75rem;
    overflow-y: auto;
    padding: 0.75rem;
  }

  /* Five tiles never leave one alone on a row: Progress takes a full row whenever the rest share one. */
  .dashboard-kpis {
    display: grid;
    flex-shrink: 0;
    grid-template-columns: minmax(0, 1fr);
    gap: 0.75rem;
  }

  @container (min-width: 24rem) {
    .dashboard-kpis {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }

    .dashboard-kpis .dashboard-progress {
      grid-column: 1 / -1;
    }
  }

  @container (min-width: 50rem) {
    .dashboard-kpis {
      grid-template-columns: repeat(4, minmax(0, 1fr));
    }
  }

  @container (min-width: 66rem) {
    .dashboard-kpis {
      grid-template-columns: repeat(5, minmax(0, 1fr));
    }

    .dashboard-kpis .dashboard-progress {
      grid-column: auto;
    }
  }

  .dashboard-row {
    display: grid;
    flex-shrink: 0;
    grid-template-columns: minmax(0, 1fr);
    gap: 0.75rem;
  }

  .dashboard-row :global(.dashboard-panel-body) {
    max-height: 18rem;
  }

  .dashboard-row :global(.dashboard-panel-chart) {
    height: 13rem;
    flex: none;
  }

  .dashboard-main :global(.dashboard-burnup .dashboard-panel-chart) {
    height: 16rem;
  }

  /* The due calendar sits beside its list when the panel has room and above it otherwise. */
  .dashboard-due {
    container: dashboard-due / inline-size;
  }

  .dashboard-due-layout {
    display: flex;
    flex-direction: column;
    gap: 1rem;
  }

  .dashboard-due-grid {
    width: 100%;
    max-width: 20rem;
    align-self: center;
  }

  .dashboard-due-list {
    max-height: 12rem;
  }

  .dashboard-row :global(.dashboard-panel-chart:has(.dashboard-due)) {
    height: auto;
  }

  @container dashboard-due (min-width: 22rem) {
    .dashboard-due-layout {
      height: 12rem;
      flex-direction: row;
    }

    .dashboard-due-grid {
      width: clamp(12.5rem, 55%, 18rem);
      max-width: none;
      flex-shrink: 0;
      align-self: stretch;
    }

    .dashboard-due-list {
      max-height: none;
    }
  }

  @container (min-width: 60rem) and (min-height: 36rem) {
    .project-dashboard:not(.mobile) .dashboard-layout {
      overflow: hidden;
    }

    .project-dashboard:not(.mobile) .dashboard-row {
      min-height: 0;
      flex-shrink: 1;
      grid-template-rows: minmax(0, 1fr);
    }

    .project-dashboard:not(.mobile) .dashboard-main {
      flex: 6 1 0;
      min-height: 12.5rem;
      grid-template-columns: minmax(0, 2fr) minmax(0, 1fr);
    }

    .project-dashboard:not(.mobile) .dashboard-bottom {
      flex: 5 1 0;
      min-height: 14.5rem;
      grid-template-columns: minmax(0, 1fr) minmax(0, 1.6fr) minmax(0, 1fr);
    }

    .project-dashboard:not(.mobile) .dashboard-row :global(.dashboard-panel-body) {
      max-height: none;
    }

    .project-dashboard:not(.mobile) .dashboard-row :global(.dashboard-panel-chart) {
      height: auto;
      flex: 1 1 0;
    }

    .project-dashboard:not(.mobile) .dashboard-due,
    .project-dashboard:not(.mobile) .dashboard-due-layout {
      height: 100%;
    }
  }
</style>
