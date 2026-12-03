<script lang="ts">
  import CircleDashed from "@lucide/svelte/icons/circle-dashed";
  import Diamond from "@lucide/svelte/icons/diamond";
  import { formatDateLabel, formatDateTime, formatNumber, formatRelativeDays } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type {
    ProjectDashboardTaskAggregates,
    ProjectSection,
    ProjectStatus,
    ProjectTask,
    ProjectTaskChangeEvent,
  } from "$lib/projects/types";
  import { projectStatusBadgeDotStyle, projectTaskHistoryEventLabel, projectTaskHistoryMeta } from "$lib/projects/display";
  import {
    dashboardDaysFrom,
    dashboardDueGroups,
    dashboardFlowWeeks,
    dashboardPercent,
    dashboardSectionRows,
    dashboardStatusSegments,
  } from "$lib/projects/dashboard";
  import { assigneePeople, type AssignablePerson } from "$lib/projects/assignees";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import { getProjectPeople } from "$lib/stores/project-people.svelte";
  import SharePersonAvatar from "$lib/components/sharing/SharePersonAvatar.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import DashboardFlowChart from "./dashboard/DashboardFlowChart.svelte";
  import DashboardPanel from "./dashboard/DashboardPanel.svelte";

  let {
    projectId,
    statuses,
    sections,
    todayDate,
    scheduledThisWeekMinutes,
    aggregates,
    filtersActive,
    loadError,
    onRetry,
    onOpenTask,
    mobileLayout = false,
  }: {
    projectId: string | null;
    statuses: ProjectStatus[];
    sections: ProjectSection[];
    todayDate: string;
    scheduledThisWeekMinutes: number;
    /** Counts and lists for the current dashboard query; undefined until its first answer. */
    aggregates?: ProjectDashboardTaskAggregates;
    /** Whether filters narrow the tasks, so an empty answer means no match rather than an empty project. */
    filtersActive: boolean;
    loadError: string | null;
    onRetry: () => unknown;
    onOpenTask: (task: ProjectTask) => void;
    mobileLayout?: boolean;
  } = $props();

  const projects = useProjects();
  const theme = getTheme();
  const localization = getLocalization();
  const { t } = localization;
  const projectPeople = getProjectPeople();

  $effect(() => {
    if (projectId) projectPeople.ensure(projectId);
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
  const overdueTasks = $derived(listedTasks(aggregates?.overdueTaskIds));
  const blockedTasks = $derived(listedTasks(aggregates?.blockedTaskIds));
  const upcomingGroups = $derived(dashboardDueGroups(listedTasks(aggregates?.upcomingTaskIds)));
  const statusSegments = $derived(dashboardStatusSegments(statuses, aggregates?.statusCounts ?? {}));
  const sectionRows = $derived(dashboardSectionRows(sections, aggregates?.sectionCounts ?? []));
  const flowWeeks = $derived(aggregates ? dashboardFlowWeeks(aggregates.dailyFlow, todayDate, aggregates.firstCreatedDate) : []);
  const flowTotals = $derived(flowWeeks.reduce(
    (sum, week) => ({ created: sum.created + week.created, completed: sum.completed + week.completed }),
    { created: 0, completed: 0 },
  ));
  const personRows = $derived(workRows());

  interface PersonWorkRow {
    personId: string;
    person: AssignablePerson | null;
    name: string;
    isSelf: boolean;
    open: number;
    openEstimateMinutes: number;
  }

  /** Open work per assignee, the viewer first and then by name, so the list never reads as a ranking. */
  function workRows(): PersonWorkRow[] {
    const rows = (aggregates?.assigneeCounts ?? []).map((count): PersonWorkRow => {
      const person = knownPeople.find((entry) => entry.personId === count.personId) ?? null;
      const label = labels?.(count.personId) ?? null;
      const isSelf = label?.isSelf ?? person?.isSelf ?? false;
      const name = isSelf ? t("contacts.you") : (label?.name ?? person?.name ?? t("projects.assignees.formerPerson"));
      return { personId: count.personId, person, name, isSelf, open: count.open, openEstimateMinutes: count.openEstimateMinutes };
    });
    return rows.sort((a, b) => Number(b.isSelf) - Number(a.isSelf) || a.name.localeCompare(b.name, localization.locale));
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

  function duration(minutes: number): string {
    if (minutes < 60) return t("projects.dashboard.minutes", count(minutes));
    const hours = formatNumber(localization.locale, minutes / 60, { maximumFractionDigits: minutes < 600 ? 1 : 0 });
    return t("projects.dashboard.hours", hours);
  }

  function utcDate(date: string): Date {
    return new Date(`${date}T00:00:00Z`);
  }

  function dueGroupLabel(date: string): string {
    const days = dashboardDaysFrom(todayDate, date);
    if (days === 0) return t("format.relativeDaysToday");
    if (days === 1) return t("projects.dashboard.tomorrow");
    const year = date.slice(0, 4) === todayDate.slice(0, 4) ? {} : { year: "numeric" as const };
    return formatDateLabel(localization.locale, utcDate(date), { weekday: "short", month: "short", day: "numeric", ...year, timeZone: "UTC" });
  }

  function dueTimeLabel(task: ProjectTask): string {
    if (!task.dueTime) return "";
    return formatDateTime(localization.locale, new Date(`1970-01-01T${task.dueTime}Z`), { hour: "numeric", minute: "2-digit", timeZone: "UTC" });
  }

  function overdueLabel(task: ProjectTask): string {
    return task.dueDate ? formatRelativeDays(t, dashboardDaysFrom(todayDate, task.dueDate)) : "";
  }

  function localDateKey(date: Date): string {
    const month = String(date.getMonth() + 1).padStart(2, "0");
    const day = String(date.getDate()).padStart(2, "0");
    return `${date.getFullYear()}-${month}-${day}`;
  }

  /** When a change happened, as a time today and a date before, and who made it in a shared project. */
  function eventMeta(event: ProjectTaskChangeEvent): string {
    const occurred = new Date(event.occurredAt);
    const date = localDateKey(occurred);
    const when = date === todayDate
      ? formatDateTime(localization.locale, occurred, { hour: "numeric", minute: "2-digit" })
      : formatDateTime(localization.locale, occurred, {
          month: "short",
          day: "numeric",
          ...(date.slice(0, 4) === todayDate.slice(0, 4) ? {} : { year: "numeric" as const }),
        });
    return projectTaskHistoryMeta(event, when, t, labels);
  }

  function statusDot(task: ProjectTask): string {
    return projectStatusBadgeDotStyle(projects.statusById(task.statusId), theme.current);
  }
</script>

{#snippet stat(label: string, value: string, detail: string, tone: string)}
  <div class="min-w-0">
    <p class="truncate text-panel-detail text-muted-foreground">{label}</p>
    <p class="panel-heading tabular-nums {tone}">{value}</p>
    {#if detail}<p class="truncate text-panel-detail text-muted-foreground">{detail}</p>{/if}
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

{#snippet moreLine(total: number, shown: number)}
  {#if total > shown}
    <p class="px-2 py-1 text-panel-detail text-muted-foreground">{t("projects.dashboard.more", count(total - shown))}</p>
  {/if}
{/snippet}

{#snippet emptyLine(message: string)}
  <p class="px-2 py-1.5 text-panel-detail text-muted-foreground">{message}</p>
{/snippet}

<div class="project-dashboard h-full min-h-0 text-panel" class:mobile={mobileLayout}>
  {#if !aggregates}
    {#if loadError}
      <Notice layout="fill" class="text-sm" message={t("projects.dashboard.loadFailed")} copy={loadError} {onRetry} />
    {:else}
      <Loading layout="fill" />
    {/if}
  {:else if aggregates.total === 0}
    <div class="flex h-full flex-col items-center justify-center gap-1 p-6 text-center">
      <p class="panel-heading">{filtersActive ? t("projects.dashboard.noMatches") : t("projects.dashboard.emptyTitle")}</p>
      {#if !filtersActive}<p class="max-w-sm text-panel-detail text-muted-foreground">{t("projects.dashboard.emptyHint")}</p>{/if}
    </div>
  {:else}
    {@const percent = dashboardPercent(aggregates.completed, aggregates.total)}
    <div class="dashboard-layout">
      {#if loadError}
        <Notice class="shrink-0 text-sm" message={t("projects.dashboard.loadFailed")} copy={loadError} {onRetry} />
      {/if}
      <section class="dashboard-summary rounded-floating border border-border bg-card px-3 py-2.5">
        <div class="dashboard-progress min-w-0">
          <div class="flex items-baseline gap-2">
            <p class="panel-heading tabular-nums">{t("projects.dashboard.progress", count(aggregates.completed), count(aggregates.total))}</p>
            <p class="text-panel-detail tabular-nums text-muted-foreground">
              {formatNumber(localization.locale, percent / 100, { style: "percent" })}
            </p>
          </div>
          <div class="mt-1.5 flex h-1.5 gap-px overflow-hidden rounded-full bg-muted" aria-hidden="true">
            {#each statusSegments as segment (segment.status.id)}
              <span class="h-full min-w-0.5 basis-0" style={projectStatusBadgeDotStyle(segment.status, theme.current)} style:flex-grow={segment.count}></span>
            {/each}
          </div>
          <ul class="mt-1.5 flex flex-wrap gap-x-3 gap-y-0.5 text-panel-detail text-muted-foreground">
            {#each statusSegments as segment (segment.status.id)}
              <li class="flex min-w-0 items-center gap-1.5">
                <span class="size-1.5 shrink-0 rounded-full" style={projectStatusBadgeDotStyle(segment.status, theme.current)} aria-hidden="true"></span>
                <span class="truncate">{segment.status.name}</span>
                <span class="tabular-nums text-foreground">{count(segment.count)}</span>
              </li>
            {/each}
          </ul>
        </div>
        {@render stat(t("projects.dashboard.overdue"), count(aggregates.overdue), "", aggregates.overdue > 0 ? "text-destructive" : "")}
        {@render stat(t("projects.dashboard.dueSoon"), count(aggregates.dueThisWeek), "", "")}
        {@render stat(t("projects.dashboard.blocked"), count(aggregates.blocked), "", "")}
        {@render stat(
          t("projects.dashboard.openEstimate"),
          duration(aggregates.openEstimateMinutes),
          aggregates.missingEstimate > 0 ? t("projects.dashboard.withoutEstimate", count(aggregates.missingEstimate)) : "",
          "",
        )}
        {@render stat(
          t("projects.dashboard.scheduledThisWeek"),
          duration(scheduledThisWeekMinutes),
          aggregates.unscheduledDue > 0 ? t("projects.dashboard.dueNotScheduled", count(aggregates.unscheduledDue)) : "",
          "",
        )}
      </section>

      <div class="dashboard-row dashboard-lists">
        <DashboardPanel title={t("projects.dashboard.needsAttention")}>
          {#if aggregates.overdue === 0 && aggregates.blocked === 0}
            {@render emptyLine(t("projects.dashboard.nothingNeedsAttention"))}
          {/if}
          {#if aggregates.overdue > 0}
            {@render groupLabel(t("projects.dashboard.overdue"), aggregates.overdue)}
            {#each overdueTasks as task (task.id)}
              {@render taskRow(task, overdueLabel(task), "text-destructive")}
            {/each}
            {@render moreLine(aggregates.overdue, overdueTasks.length)}
          {/if}
          {#if aggregates.blocked > 0}
            {@render groupLabel(t("projects.dashboard.blocked"), aggregates.blocked)}
            {#each blockedTasks as task (task.id)}
              {@render taskRow(task, task.blockerReason?.trim() ?? "", "text-muted-foreground")}
            {/each}
            {@render moreLine(aggregates.blocked, blockedTasks.length)}
          {/if}
        </DashboardPanel>

        <DashboardPanel title={t("projects.dashboard.comingUp")}>
          {#each upcomingGroups as group (group.date)}
            {@render groupLabel(dueGroupLabel(group.date), null)}
            {#each group.tasks as task (task.id)}
              {@render taskRow(task, dueTimeLabel(task), "text-muted-foreground")}
            {/each}
          {:else}
            {@render emptyLine(t("projects.dashboard.noUpcoming"))}
          {/each}
        </DashboardPanel>

        <DashboardPanel title={t("projects.dashboard.recentActivity")}>
          {#each aggregates.recentEvents as event (event.id)}
            {@const task = tasksById.get(event.taskId)}
            <button
              type="button"
              class="menu-item"
              disabled={!task}
              onclick={() => {
                if (task) onOpenTask(task);
              }}
            >
              <span class="min-w-0 flex-1">
                <span class="flex min-w-0 items-baseline gap-2">
                  <span class="min-w-0 flex-1 truncate">{task?.title ?? t("projects.detail.missingHistoryTask")}</span>
                  <span class="max-w-[50%] shrink-0 truncate text-panel-detail text-muted-foreground">{eventMeta(event)}</span>
                </span>
                <span class="block truncate text-panel-detail text-muted-foreground">{projectTaskHistoryEventLabel(event, t, labels)}</span>
              </span>
            </button>
          {:else}
            {@render emptyLine(t("projects.dashboard.noActivity"))}
          {/each}
        </DashboardPanel>
      </div>

      <div class="dashboard-row dashboard-trends" class:with-people={sharedProject}>
        <DashboardPanel title={t("projects.dashboard.flow")} scroll={false}>
          {#snippet aside()}
            <span class="flex items-center gap-1.5 text-panel-detail text-muted-foreground">
              <span class="size-2 rounded-sm bg-muted-foreground/30" aria-hidden="true"></span>
              {t("projects.dashboard.flowCreated")}
              <span class="tabular-nums text-foreground">{count(flowTotals.created)}</span>
            </span>
            <span class="flex items-center gap-1.5 text-panel-detail text-muted-foreground">
              <span class="size-2 rounded-sm bg-primary" aria-hidden="true"></span>
              {t("projects.dashboard.flowCompleted")}
              <span class="tabular-nums text-foreground">{count(flowTotals.completed)}</span>
            </span>
          {/snippet}
          <DashboardFlowChart weeks={flowWeeks} />
        </DashboardPanel>

        <DashboardPanel title={t("projects.dashboard.sections")}>
          <ul>
            {#each sectionRows as row (row.section.id)}
              {@const total = row.open + row.completed}
              <li class="flex min-h-(--panel-row-height) items-center gap-2 px-2">
                <span class="min-w-0 flex-1 truncate">{row.section.name}</span>
                <span class="h-1 w-14 shrink-0 overflow-hidden rounded-full bg-muted" aria-hidden="true">
                  <span class="block h-full rounded-full bg-primary" style:width="{dashboardPercent(row.completed, total)}%"></span>
                </span>
                <span class="min-w-12 shrink-0 text-right text-panel-detail tabular-nums text-muted-foreground">
                  {t("projects.dashboard.sectionProgress", count(row.completed), count(total))}
                </span>
              </li>
            {/each}
          </ul>
        </DashboardPanel>

        {#if sharedProject}
          <DashboardPanel title={t("projects.dashboard.people")}>
            <ul>
              {#each personRows as row (row.personId)}
                <li class="flex min-h-(--panel-row-height) items-center gap-2 px-2">
                  {#if row.person}
                    <SharePersonAvatar personKey={row.person.personKey} name={row.name} hue={row.person.hue} isSelf={row.isSelf} size={18} />
                  {:else}
                    <CircleDashed class="size-4.5 shrink-0 text-muted-foreground" aria-hidden="true" />
                  {/if}
                  <span class="min-w-0 flex-1 truncate">{row.name}</span>
                  <span class="shrink-0 text-panel-detail tabular-nums text-muted-foreground">
                    {t("projects.dashboard.openTasks", count(row.open))}{#if row.openEstimateMinutes > 0}{" · "}{duration(row.openEstimateMinutes)}{/if}
                  </span>
                </li>
              {/each}
              {#if aggregates.unassigned > 0}
                <li class="flex min-h-(--panel-row-height) items-center gap-2 px-2 text-muted-foreground">
                  <CircleDashed class="size-4.5 shrink-0" aria-hidden="true" />
                  <span class="min-w-0 flex-1 truncate">{t("projects.dashboard.unassigned")}</span>
                  <span class="shrink-0 text-panel-detail tabular-nums">{t("projects.dashboard.openTasks", count(aggregates.unassigned))}</span>
                </li>
              {/if}
            </ul>
          </DashboardPanel>
        {/if}
      </div>
    </div>
  {/if}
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

  .dashboard-summary {
    display: grid;
    flex-shrink: 0;
    grid-template-columns: repeat(auto-fit, minmax(7.5rem, 1fr));
    gap: 0.75rem 1.5rem;
  }

  .dashboard-progress {
    grid-column: span 2;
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
    height: 9rem;
    flex: none;
  }

  @container (min-width: 52rem) and (min-height: 30rem) {
    .project-dashboard:not(.mobile) .dashboard-layout {
      overflow: hidden;
    }

    .project-dashboard:not(.mobile) .dashboard-row {
      min-height: 0;
      flex-shrink: 1;
      grid-template-columns: repeat(3, minmax(0, 1fr));
      grid-template-rows: minmax(0, 1fr);
    }

    .project-dashboard:not(.mobile) .dashboard-lists {
      flex: 5 1 0;
      min-height: 10rem;
    }

    .project-dashboard:not(.mobile) .dashboard-trends {
      flex: 3 1 0;
      min-height: 9rem;
      grid-template-columns: minmax(0, 2fr) minmax(0, 1fr);
    }

    .project-dashboard:not(.mobile) .dashboard-trends.with-people {
      grid-template-columns: minmax(0, 1.5fr) minmax(0, 1fr) minmax(0, 1fr);
    }

    .project-dashboard:not(.mobile) .dashboard-row :global(.dashboard-panel-body) {
      max-height: none;
    }

    .project-dashboard:not(.mobile) .dashboard-row :global(.dashboard-panel-chart) {
      height: auto;
      flex: 1 1 0;
    }
  }
</style>
