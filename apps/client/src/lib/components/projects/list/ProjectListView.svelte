<script lang="ts">
  import { getWorkspacePaneShown } from "$lib/workspace-tabs/pane-shown";
  import { onDestroy, untrack } from "svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { TOUCH_PICKERS } from "$lib/components/ui/picker-presentation";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { userErrorMessage } from "$lib/i18n/user-errors";
  import { getCalendar } from "$lib/stores/calendar.svelte";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import { getEventColor } from "$lib/calendar/utils";
  import { cn } from "$lib/utils";
  import { collectionRowContentStart } from "$lib/components/collections/row-expansion";
  import {
    projectListDateLabel,
    projectListFrozenOffsets,
    projectListNumberLabel,
    projectListRowColor,
    projectListTimeLabel,
  } from "$lib/projects/list/presentation";
  import { createCollectionTextMeasurer, type CollectionTextMeasurer } from "$lib/components/collections/text-measure";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { setProjectListTableContext } from "./table-context";
  import type { ProjectTaskQueryController } from "$lib/components/projects/task-query-controller.svelte";
  import ProjectListCalculationFooter from "./ProjectListCalculationFooter.svelte";
  import { projectPriorityDisplayLabel } from "$lib/projects/display";
  import {
    projectCustomFieldDisplayText,
    projectCustomFieldUsesOptions,
  } from "$lib/projects/custom-fields";
  import {
    PROJECT_TASK_LIST_SAMPLE_TIME,
    projectTaskListAutoColumnWidths,
    projectTaskListGridMinWidth,
    projectTaskListGridTemplate,
    projectTaskListGutterWidth,
    projectTaskListLeadingGridTemplate,
    projectTaskListNameTrackWidth,
    type ProjectTaskListColumnWidths,
    type ProjectTaskListGridInput,
    type ProjectTaskListResizableColumn,
    type ProjectTaskListTextStyle,
  } from "$lib/projects/list/view";
  import {
    projectListDueDateEditPlan,
    projectListStartDateEditPlan,
  } from "$lib/projects/list/date-edit";
  import {
    projectListGroupTaskCreateTarget,
    projectListGroupTaskDraftKey,
    projectListSectionTaskCreateTarget,
  } from "$lib/projects/list/quick-add";
  import {
    type ProjectCustomField,
    type ProjectCustomFieldOption,
    type ProjectCustomFieldValue,
    type ProjectCustomFieldValueUpdate,
    type ProjectTag,
    type ProjectPriority,
    type ProjectPriorityConfig,
    type ProjectSection,
    type ProjectStatus,
    type ProjectTask,
    type ProjectTaskGroupMode,
    type ProjectTaskListColumn,
    type ProjectTaskSortDirection,
    type ProjectTaskSortMode,
  } from "$lib/projects/types";
  import type { ProjectTaskListGroup } from "$lib/projects/tasks/view";
  import ProjectListColumnHeaders from "./ProjectListColumnHeaders.svelte";
  import ProjectListGroupHeader from "./ProjectListGroupHeader.svelte";
  import ProjectListScrollbars from "./ProjectListScrollbars.svelte";
  import ProjectListSectionAddRow from "./ProjectListSectionAddRow.svelte";
  import { getProjectEditAccessContext } from "$lib/components/projects/edit-access-context";
  import ProjectListSectionBlock from "./ProjectListSectionBlock.svelte";
  import ProjectListTaskAddRow from "./ProjectListTaskAddRow.svelte";
  import ProjectListTaskRows from "./ProjectListTaskRows.svelte";
  import { ProjectListRowDragController } from "./row-drag-controller.svelte";
  import { ProjectListInteractionController } from "./interaction-controller.svelte";
  import { ProjectListQuickAddController } from "./quick-add-controller.svelte";
  import { ProjectListViewportController } from "./viewport-controller.svelte";
  import { createProjectListColumnReorder } from "./column-reorder";
  import { getWorkspacePaneFocus } from "$lib/workspace-tabs/pane-focus";

  let {
    mobileLayout = false,
    taskQuery,
    selectedProjectId,
    sections,
    statuses,
    priorities,
    tasks,
    allProjectTasks,
    listTaskGroups,
    taskGroupBy,
    taskSortMode,
    taskSortDirection,
    taskListColumns,
    taskListColumnWidths,
    projectCustomFields,
    selectedTaskId,
    selectedTaskIds,
    showArchivedTasks,
    onOpenTask,
    onSelectedTaskIdsChange,
    onTaskListColumnWidthsChange,
    onNeedMore,
  }: {
    mobileLayout?: boolean;
    taskQuery?: ProjectTaskQueryController;
    selectedProjectId: string | null;
    sections: ProjectSection[];
    statuses: ProjectStatus[];
    priorities: ProjectPriorityConfig[];
    tasks: ProjectTask[];
    allProjectTasks: ProjectTask[];
    listTaskGroups: ProjectTaskListGroup[];
    taskGroupBy: ProjectTaskGroupMode;
    taskSortMode: ProjectTaskSortMode;
    taskSortDirection: ProjectTaskSortDirection;
    taskListColumns: ProjectTaskListColumn[];
    taskListColumnWidths: ProjectTaskListColumnWidths;
    projectCustomFields: ProjectCustomField[];
    selectedTaskId: string | null;
    selectedTaskIds: string[];
    showArchivedTasks: boolean;
    onOpenTask: (task: ProjectTask) => void;
    onSelectedTaskIdsChange: (taskIds: string[]) => void;
    onTaskListColumnWidthsChange: (widths: ProjectTaskListColumnWidths, options?: { persist?: boolean }) => Promise<void>;
    onNeedMore: () => void;
  } = $props();

  const projects = useProjects();
  const calendar = getCalendar();
  /** Start of each loaded Calendar event by id, rebuilt once per Calendar change so each row label is a lookup. */
  const eventStartById = $derived(new Map(calendar.sourceEvents.map((event) => [event.id, event.start])));
  const theme = getTheme();
  const localization = getLocalization();
  const { t } = localization;
  const preferences = getPreferences();
  const tableQuery = untrack(() => taskQuery);
  const editAccessContext = getProjectEditAccessContext();
  const editAccess = $derived(editAccessContext.of(selectedProjectId));

  let sectionNameDrafts = $state<Record<string, string>>({});
  let listViewportWidth = $state(0);
  /** Whether the pane is on screen; a kept hidden pane reads a zero width, so it keeps the width it last measured. */
  const paneShown = getWorkspacePaneShown();
  let listViewportWidthRem = $state<number | undefined>(undefined);
  const interaction = new ProjectListInteractionController({
    getSelectedTaskIds: () => selectedTaskIds,
    selectedTaskIdsChanged: (taskIds) => onSelectedTaskIdsChange(taskIds),
    dateMenusAreDialogs: TOUCH_PICKERS,
  });
  const quickAdd = new ProjectListQuickAddController({
    projects,
    getSelectedProjectId: () => selectedProjectId,
    getGroupBy: () => taskGroupBy,
    getStatuses: () => statuses,
    getPriorities: () => priorities,
    selectProjectFirstMessage: () => t("projects.tasks.selectProjectFirst"),
    createFailedMessage: (error) => userErrorMessage(error, t("projects.tasks.createFailed")),
  });
  const drag = new ProjectListRowDragController({
    getTasks: () => tasks,
    getAllTasks: () => allProjectTasks,
    getSections: () => sections,
    getGroupBy: () => taskGroupBy,
    getSortMode: () => taskSortMode,
    getSortDirection: () => taskSortDirection,
    canEditTasks: () => editAccess.tasks,
    canEditStructure: () => editAccess.structure,
    updateTask: (task, patch) => projects.updateTask(task, patch),
    updateSection: (section, patch) => projects.updateSection(section, patch),
  });
  const viewport = new ProjectListViewportController({
    getColumnWidths: () => taskListColumnWidths,
    getGridInput: taskListGridInputFor,
    persistColumnWidths: (widths) => onTaskListColumnWidthsChange(widths, { persist: true }),
  });
  const columnReorder = tableQuery ? createProjectListColumnReorder(tableQuery, {
    resizing: () => viewport.resizeGesture !== null,
    scroller: () => viewport.container ? { element: viewport.container, scrollTo: viewport.setHorizontalScroll } : null,
  }) : undefined;
  onDestroy(() => columnReorder?.destroy());

  /** Everything column widths fit, apart from manual widths, so resizing reuses the fitted widths. */
  const taskListContentInput: ProjectTaskListGridInput = $derived({
    columns: taskListColumns,
    tasks,
    statuses,
    customFields: projectCustomFields,
    nameLabel: t("projects.list.name"),
    sectionLabels: sections.map((section) => section.name),
    groupLabels: listTaskGroups.map((group) => taskListGroupTitle(group.value)),
    columnLabel: taskListColumnLabel,
    headerIcons: preferences.projectsShowPropertyIcons,
    measureText: measureTextRem,
    priorityLabel: (priority: ProjectPriority) => projectPriorityDisplayLabel(priority, priorities, t),
    priorityLabels: priorities.filter((priority) => !priority.deletedAt).map((priority) => priority.name),
    estimateLabel,
    dateLabel: taskListDateLabel,
    emptyDateLabel: (column) => column === "start" ? t("projects.detail.noDate") : t("projects.filters.noDueDate"),
    emptyValueLabel: t("projects.customFields.emptyValue"),
    today: localDateKey(new Date()),
    customFieldCellLabel,
    customFieldOptionNames: (field) => customFieldOptions(field).map((option) => option.name),
    dependencyLabels: taskDependencyLabels,
    dependencySampleLabels: [t("projects.list.blockedBy", 2), t("projects.list.blocks", 2)],
    scheduledLabel,
    scheduledSampleLabels: [
      t("projects.schedule.nextScheduled", `${localDateKey(new Date())} ${PROJECT_TASK_LIST_SAMPLE_TIME}`, 2),
      t("projects.schedule.scheduledCount", 2),
    ],
  });
  const taskListAutoColumnWidths = $derived(projectTaskListAutoColumnWidths(taskListContentInput));

  function taskListGridInputFor(columnWidths: ProjectTaskListColumnWidths): ProjectTaskListGridInput {
    return { ...taskListContentInput, columnWidths, autoColumnWidths: taskListAutoColumnWidths };
  }

  /** Measures cell text in the fonts the table renders; replaced when the font family, scale, or loaded fonts change. */
  let measureTextPx = $state<CollectionTextMeasurer | undefined>(undefined);
  $effect(() => {
    const host = viewport.container;
    void preferences.fontFamilyId;
    void preferences.fontScale;
    if (!host) return;
    const refresh = () => {
      measureTextPx = createCollectionTextMeasurer(host);
    };
    refresh();
    const fonts = "fonts" in document ? document.fonts : undefined;
    fonts?.addEventListener("loadingdone", refresh);
    return () => fonts?.removeEventListener("loadingdone", refresh);
  });

  function measureTextRem(text: string, style: ProjectTaskListTextStyle): number | undefined {
    if (!measureTextPx) return undefined;
    const rootFontSize = Number.parseFloat(getComputedStyle(document.documentElement).fontSize);
    return Number.isFinite(rootFontSize) && rootFontSize > 0 ? measureTextPx(text, style) / rootFontSize : undefined;
  }

  function localDateKey(date: Date): string {
    return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, "0")}-${String(date.getDate()).padStart(2, "0")}`;
  }

  /** The label a date cell shows, matching the cell's own date and time formatting. */
  function taskListDateLabel(column: ProjectTaskListColumn, date: string, time?: string): string {
    const presentation = taskQuery?.listPresentation;
    const dateLabel = projectListDateLabel(date, presentation?.dateFormats[column] ?? "locale", localization.locale, localDateKey(new Date()));
    if (!time || (column !== "start" && column !== "due")) return dateLabel;
    const timeLabel = projectListTimeLabel(time, presentation?.timeFormats[column] ?? "locale", localization.locale);
    return timeLabel ? `${dateLabel} ${timeLabel}` : dateLabel;
  }

  /** What a custom field cell shows for a task, formatted as the cell formats it. */
  function customFieldCellLabel(task: ProjectTask, field: ProjectCustomField): string | undefined {
    const column: ProjectTaskListColumn = `custom:${field.id}`;
    const value = customFieldValue(task, field);
    if (field.fieldType === "checkbox") return undefined;
    if (field.fieldType === "number") {
      if (value?.numberValue === undefined) return undefined;
      return projectListNumberLabel(Number(value.numberValue), taskQuery?.listPresentation.numberFormats[column] ?? "number", localization.locale);
    }
    if (field.fieldType === "date") return value?.dateValue ? taskListDateLabel(column, value.dateValue) : undefined;
    return customFieldDisplayValue(task, field);
  }

  function taskDependencyLabels(task: ProjectTask): string[] {
    const blockedBy = blockedByDependencies(task).length;
    const blocks = blocksDependencies(task).length;
    return [
      ...(blockedBy > 0 ? [t("projects.list.blockedBy", blockedBy)] : []),
      ...(blocks > 0 ? [t("projects.list.blocks", blocks)] : []),
    ];
  }
  const taskListGridInput = $derived(taskListGridInputFor(viewport.effectiveColumnWidths));
  const taskListGridTemplate = $derived(projectTaskListGridTemplate(taskListGridInput));
  const taskListGridMinWidth = $derived(projectTaskListGridMinWidth(taskListGridInput));
  const taskListLeadingGridTemplate = $derived(projectTaskListLeadingGridTemplate(taskListGridInput));
  const taskListNameTrackWidth = $derived(projectTaskListNameTrackWidth(taskListGridInput));
  const taskListContentStart = collectionRowContentStart(projectTaskListGutterWidth());
  /** Picking one endpoint of an empty range chains to the other date menu on desktop; touch dialogs edit one date at a time. */
  const listDateMenusChain = $derived(!TOUCH_PICKERS && taskListColumns.includes("start") && taskListColumns.includes("due"));
  const frozenOffsets: Partial<Record<ProjectTaskListResizableColumn | "selection" | "expand", number>> = $derived(taskQuery ? projectListFrozenOffsets(taskQuery.listPresentation, taskListGridInput, listViewportWidthRem) : {});
  $effect(() => {
    sections.length;
    listTaskGroups.length;
    const container = viewport.container;
    if (!container || listViewportWidth <= 0) return;
    const content = container.firstElementChild;
    const row = container.querySelector<HTMLElement>(".collection-row");
    const rootFontSize = Number.parseFloat(getComputedStyle(document.documentElement).fontSize);
    if (!(content instanceof HTMLElement) || !row || !Number.isFinite(rootFontSize) || rootFontSize <= 0) return;
    const contentStyle = getComputedStyle(content);
    const rowStyle = getComputedStyle(row);
    const padding = [contentStyle.paddingLeft, contentStyle.paddingRight, rowStyle.paddingLeft, rowStyle.paddingRight]
      .reduce((sum, value) => sum + (Number.parseFloat(value) || 0), 0);
    listViewportWidthRem = Math.max(0, listViewportWidth - padding) / rootFontSize;
  });
  if (tableQuery) setProjectListTableContext({
    query: tableQuery,
    gutter: projectTaskListGutterWidth(),
    nameTrackWidth: () => taskListNameTrackWidth,
    cellClass: (column) => [
      frozenOffsets[column] !== undefined ? "project-list-frozen-cell" : "",
      column === "selection" || column === "expand" ? "project-list-gutter-cell" : "",
      column !== "selection" && column !== "expand" && tableQuery.listPresentation.wrappedColumns.includes(column) ? "project-list-wrap-cell" : "",
    ].join(" "),
    cellStyle: (column) => frozenOffsets[column] === undefined ? "" : `left: calc(var(--project-list-content-inset) + ${frozenOffsets[column]}rem);`,
    rowStyle: (task, selected) => {
      const color = projectListRowColor(task, tableQuery.listPresentation.colorRules);
      const background = selected ? "color-mix(in srgb, var(--accent) 40%, var(--cal-bg))"
        : color === undefined ? "var(--cal-bg)" : `color-mix(in srgb, ${getEventColor(color, theme.current).bg} 15%, var(--cal-bg))`;
      return `--project-list-row-bg: ${background}; background: linear-gradient(to right, var(--cal-bg) ${taskListContentStart}, ${background} ${taskListContentStart});`;
    },
    columnReorder,
  });

  const paneFocused = getWorkspacePaneFocus();

  function handleHorizontalKeydown(event: KeyboardEvent): void {
    if (!paneFocused()) return;
    if (event.key === "Escape" && quickAdd.hasActiveDraft()) {
      event.preventDefault();
      event.stopPropagation();
      quickAdd.cancelActiveDrafts();
      blurTarget(event.target);
      return;
    }
    viewport.handleHorizontalKeydown(event);
  }

  function eventTargetElement(target: EventTarget | null): Element | null {
    if (target instanceof Element) return target;
    if (target instanceof Node) return target.parentElement;
    return null;
  }

  function blurTarget(target: EventTarget | null): void {
    const targetElement = eventTargetElement(target);
    if (targetElement instanceof HTMLElement) {
      targetElement.blur();
      return;
    }
    if (document.activeElement instanceof HTMLElement) {
      document.activeElement.blur();
    }
  }

  function handleProjectWindowPointerDown(event: PointerEvent): void {
    const target = event.target;
    if (!(target instanceof Node)) return;
    const targetElement = eventTargetElement(target);
    if (targetElement) {
      quickAdd.cancelForOutsideTarget(targetElement);
      interaction.handleOutsidePointerTarget(targetElement);
    }
  }

  function taskListGroupTitle(value: string): string {
    if (taskGroupBy === "status") {
      return statuses.find((status) => status.id === value)?.name ?? t("projects.grouping.missingStatus");
    }
    if (taskGroupBy === "priority") {
      return projectPriorityDisplayLabel(value, priorities, t);
    }
    if (taskGroupBy === "due") {
      if (value === "overdue") return t("projects.filters.overdue");
      if (value === "today") return t("projects.filters.today");
      if (value === "week") return t("projects.filters.thisWeek");
      if (value === "later") return t("projects.grouping.laterDue");
      if (value === "earlier") return t("projects.grouping.earlierDue");
      return t("projects.filters.noDueDate");
    }
    if (value === "scheduled") return t("projects.filters.scheduled");
    if (value === "unscheduled") return t("projects.filters.unscheduled");
    return value;
  }

  function taskListColumnLabel(column: ProjectTaskListColumn): string {
    const customFieldId = column.startsWith("custom:") ? column.slice("custom:".length) : undefined;
    if (customFieldId) {
      return projectCustomFields.find((field) => field.id === customFieldId)?.name
        ?? t("projects.columns.customField");
    }
    if (column === "priority") return t("projects.columns.priority");
    if (column === "estimate") return t("projects.columns.estimate");
    if (column === "start") return t("projects.columns.start");
    if (column === "due") return t("projects.columns.due");
    if (column === "scheduled") return t("projects.columns.scheduled");
    if (column === "dependencies") return t("projects.columns.dependencies");
    if (column === "assignee") return t("projects.columns.assignee");
    if (column === "reviewer") return t("projects.columns.reviewer");
    return t("projects.columns.status");
  }

  function subtasksForTask(parent: ProjectTask): ProjectTask[] {
    return showArchivedTasks
      ? projects.subtasksForTaskIncludingArchived(parent.id)
      : projects.subtasksForTask(parent.id);
  }

  function statusForTask(task: ProjectTask): ProjectStatus | undefined {
    return projects.statusById(task.statusId);
  }

  function blockedByDependencies(task: ProjectTask) {
    return projects.dependenciesBlockingTask(task.id);
  }

  function blocksDependencies(task: ProjectTask) {
    return projects.dependenciesBlockedByTask(task.id);
  }

  function tagsForTask(task: ProjectTask): ProjectTag[] {
    return projects.tagsForTask(task.id);
  }

  function visibleTaskTags(task: ProjectTask): ProjectTag[] {
    return tagsForTask(task).slice(0, 3);
  }

  function hiddenTaskTagCount(task: ProjectTask): number {
    return Math.max(0, tagsForTask(task).length - visibleTaskTags(task).length);
  }

  function customFieldOptions(field: ProjectCustomField): ProjectCustomFieldOption[] {
    return projects.customFieldOptionsForField(field.id);
  }

  function customFieldDisplayValue(task: ProjectTask, field: ProjectCustomField): string | undefined {
    const value = projects.customFieldValueForTask(task.id, field.id);
    const displayText = projectCustomFieldDisplayText(value, field);
    if (displayText !== undefined && field.fieldType !== "checkbox") return displayText;
    if (field.fieldType === "checkbox") {
      if (value?.checkboxValue === undefined) return undefined;
      return value.checkboxValue
        ? t("projects.customFields.checked")
        : t("projects.customFields.unchecked");
    }
    if (!projectCustomFieldUsesOptions(field.fieldType)) return undefined;
    const optionNames = projects.customFieldOptionValuesForTask(task.id, field.id)
      .map((option) => option.name);
    return optionNames.length > 0 ? optionNames.join(", ") : undefined;
  }

  function customFieldValue(task: ProjectTask, field: ProjectCustomField): ProjectCustomFieldValue | undefined {
    return projects.customFieldValueForTask(task.id, field.id);
  }

  function customFieldOptionValues(task: ProjectTask, field: ProjectCustomField): ProjectCustomFieldOption[] {
    return projects.customFieldOptionValuesForTask(task.id, field.id);
  }

  async function saveTaskCustomFieldValueFromList(
    task: ProjectTask,
    field: ProjectCustomField,
    value: Omit<ProjectCustomFieldValueUpdate, "taskId" | "fieldId">,
  ): Promise<void> {
    if (task.archivedAt) return;
    await projects.saveCustomFieldValue({
      taskId: task.id,
      fieldId: field.id,
      ...value,
    });
  }

  async function setTaskStatusFromList(task: ProjectTask, status: ProjectStatus): Promise<void> {
    if (task.archivedAt || task.statusId === status.id) {
      interaction.statusMenuTaskId = null;
      return;
    }
    await projects.setTasksStatus([task], status.id);
    if (interaction.statusMenuTaskId === task.id) interaction.statusMenuTaskId = null;
  }

  async function setTaskPriorityFromList(task: ProjectTask, priority: ProjectPriority): Promise<void> {
    if (task.archivedAt || task.priority === priority) {
      interaction.priorityMenuTaskId = null;
      return;
    }
    await projects.setTaskPriority(task, priority);
    if (interaction.priorityMenuTaskId === task.id) interaction.priorityMenuTaskId = null;
  }

  /**
   * Apply a date pick, then close its menu and chain to the paired date menu only while the picked menu is still open
   * for this task, so a save that finishes late never closes or replaces a menu opened meanwhile.
   */
  async function setTaskStartDateFromList(task: ProjectTask, startDate: string | undefined): Promise<void> {
    const plan = projectListStartDateEditPlan({
      task,
      selectedDate: startDate,
      chainPairedMenu: listDateMenusChain,
    });
    if (plan.patch) {
      await projects.updateTask(task, plan.patch);
    }
    if (interaction.startDateMenuTaskId !== task.id) return;
    interaction.startDateMenuTaskId = null;
    interaction.dueDateMenuTaskId = plan.nextOpenMenu === "due" ? task.id : null;
  }

  /** Apply a due date pick with the same menu ownership rule as the start date. */
  async function setTaskDueDateFromList(task: ProjectTask, dueDate: string | undefined): Promise<void> {
    const plan = projectListDueDateEditPlan({
      task,
      selectedDate: dueDate,
      chainPairedMenu: listDateMenusChain,
    });
    if (plan.patch) {
      await projects.updateTask(task, plan.patch);
    }
    if (interaction.dueDateMenuTaskId !== task.id) return;
    interaction.dueDateMenuTaskId = null;
    interaction.startDateMenuTaskId = plan.nextOpenMenu === "start" ? task.id : null;
  }

  async function setTaskStartTimeFromList(task: ProjectTask, startTime: string | undefined): Promise<void> {
    if (task.archivedAt) {
      interaction.startDateMenuTaskId = null;
      return;
    }
    if (!task.startDate || task.startTime === startTime) return;
    await projects.updateTask(task, { startTime });
  }

  async function setTaskDueTimeFromList(task: ProjectTask, dueTime: string | undefined): Promise<void> {
    if (task.archivedAt) {
      interaction.dueDateMenuTaskId = null;
      return;
    }
    if (!task.dueDate || task.dueTime === dueTime) return;
    await projects.updateTask(task, { dueTime });
  }

  async function renameTaskFromList(task: ProjectTask, title: string): Promise<void> {
    const nextTitle = title.trim();
    if (task.archivedAt || !nextTitle || nextTitle === task.title) return;
    await projects.updateTask(task, { title: nextTitle });
  }

  function sectionNameDraft(section: ProjectSection): string {
    return sectionNameDrafts[section.id] ?? section.name;
  }

  function sectionDraftDirty(section: ProjectSection): boolean {
    return sectionNameDraft(section) !== section.name;
  }

  function sectionDraftSaveable(section: ProjectSection): boolean {
    return sectionDraftDirty(section)
      && sectionNameDraft(section).trim().length > 0
      && !section.hiddenAt
      && !section.archivedAt;
  }

  async function saveSection(section: ProjectSection): Promise<void> {
    const name = sectionNameDraft(section).trim();
    if (!name) return;
    await projects.updateSection(section, { name });
    sectionNameDrafts = {
      ...sectionNameDrafts,
      [section.id]: name,
    };
  }

  async function hideSection(section: ProjectSection): Promise<void> {
    await projects.hideSection(section);
  }

  async function archiveSection(section: ProjectSection): Promise<void> {
    await projects.archiveSection(section);
  }

  async function restoreSection(section: ProjectSection): Promise<void> {
    await projects.restoreSection(section);
  }

  async function toggleSectionCollapsed(section: ProjectSection): Promise<void> {
    await projects.updateSection(section, { collapsed: !section.collapsed });
  }

  function openTaskDetail(task: ProjectTask): void {
    drag.openTask(task, onOpenTask);
  }

  function estimateLabel(minutes: number): string {
    return t("projects.list.estimateMinutes", minutes);
  }

  function scheduledLinksForTask(taskId: string) {
    return projects.eventLinksForTask(taskId).filter((link) => link.linkKind === "scheduled");
  }

  function scheduledLabel(taskId: string): string | null {
    const links = scheduledLinksForTask(taskId);
    const count = links.length;
    const starts = links
      .map((link) => eventStartById.get(link.eventId))
      .filter((start): start is string => Boolean(start))
      .sort((a, b) => a.localeCompare(b));
    const now = new Date();
    const date = `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, "0")}-${String(now.getDate()).padStart(2, "0")} ${String(now.getHours()).padStart(2, "0")}:${String(now.getMinutes()).padStart(2, "0")}`;
    const nextStart = starts.find((start) => start >= date) ?? starts[0];
    if (nextStart) return t("projects.schedule.nextScheduled", nextStart.slice(0, 16), count);
    return count > 0 ? t("projects.schedule.scheduledCount", count) : null;
  }

  function handleScroll(event: Event): void {
    const target = event.currentTarget as HTMLElement;
    if (target.scrollHeight - target.scrollTop - target.clientHeight < 600) onNeedMore();
  }
</script>

<svelte:window
  onkeydown={handleHorizontalKeydown}
  onpointerdown={handleProjectWindowPointerDown}
  onpointermove={viewport.handleResizePointerMove}
  onpointerup={(event) => viewport.finishResize(event, true)}
  onpointercancel={(event) => viewport.finishResize(event, false)}
/>

<div
  bind:this={viewport.container}
  bind:clientWidth={() => listViewportWidth, (width) => { if (paneShown()) listViewportWidth = width; }}
  class="project-list-scroll h-full min-h-0 overflow-auto overscroll-contain"
  style={`--project-list-divider-left: ${taskListContentStart};`}
  data-mobile-layout={mobileLayout}
  data-view-scroll="list"
  onscroll={handleScroll}
>
  <!-- While tasks are selected the bottom padding clears the floating selection toolbar so the last row stays reachable. -->
  <div class={cn("flex min-h-full flex-col gap-5 p-3", selectedTaskIds.length > 0 && "pb-16")}>
    {#if viewport.resizeError}
      <Notice class="text-sm" message={t("projects.columns.widthSaveFailed")} copy={viewport.resizeError} />
    {/if}
    {#if taskQuery?.loadError}
      <Notice
        class="text-sm"
        message={t("projects.tasks.loadFailed")}
        copy={taskQuery.loadError}
        onRetry={() => taskQuery?.retryCurrent(selectedTaskIds, selectedTaskId)}
      />
    {/if}
    {#if taskQuery?.presentationError}<Notice class="text-xs" message={taskQuery.presentationError} />{/if}
    {#if taskQuery?.propertyError}<Notice class="text-xs" message={taskQuery.propertyError} />{/if}
    {#if taskQuery?.listColumnsError}<Notice class="text-xs" message={taskQuery.listColumnsError} />{/if}
    {#if taskGroupBy === "section"}
      {#each sections as section (section.id)}
        {@const sectionTasks = drag.tasksForSection(section)}
        <ProjectListSectionBlock
            {section}
            {sectionTasks}
            gridTemplate={taskListGridTemplate}
            gridMinWidth={taskListGridMinWidth}
            leadingGridTemplate={taskListLeadingGridTemplate}
            {taskListColumns}
            {taskListColumnLabel}
            {statuses}
            {priorities}
            {projectCustomFields}
            {selectedTaskId}
            statusMenuTaskId={interaction.statusMenuTaskId}
            priorityMenuTaskId={interaction.priorityMenuTaskId}
            startDateMenuTaskId={interaction.startDateMenuTaskId}
            dueDateMenuTaskId={interaction.dueDateMenuTaskId}
            draggingTaskId={drag.draggingTaskId}
            dropPendingTaskId={drag.dropPendingTaskId}
            sectionDragOver={drag.dragOverSectionId === section.id}
            sectionDragging={drag.draggingSectionId === section.id}
            sectionDropPending={drag.sectionDropPendingId === section.id}
            sectionDropMarkerBefore={drag.sectionMarkerVisible(section, "before")}
            sectionDropMarkerAfter={drag.sectionMarkerVisible(section, "after")}
            taskSectionDropMarkerVisible={drag.dragOverSectionId === section.id && drag.dragOverPosition === "section"}
            theme={theme.current}
            allTasksSelected={interaction.allTasksSelected(sectionTasks)}
            partiallySelected={interaction.someTasksSelected(sectionTasks) && !interaction.allTasksSelected(sectionTasks)}
            canDragSection={drag.canStartSection(section)}
            sectionDraft={sectionNameDraft(section)}
            sectionDraftDirty={sectionDraftDirty(section)}
            sectionDraftSaveable={sectionDraftSaveable(section)}
            sectionOptionsMenuOpen={interaction.sectionOptionsMenuId === section.id}
            taskDraft={quickAdd.sectionTaskDrafts[section.id] ?? ""}
            taskAddLabel={t("projects.list.addTaskInSection", section.name)}
            taskAddActive={quickAdd.activeSectionTaskDraftInputId === section.id}
            taskAddPending={quickAdd.pendingTarget !== null}
            taskAddError={quickAdd.errorFor(projectListSectionTaskCreateTarget(section.id))}
            {statusForTask}
            {subtasksForTask}
            {scheduledLabel}
            {visibleTaskTags}
            {hiddenTaskTagCount}
            {blockedByDependencies}
            {blocksDependencies}
            taskSelected={(task) => interaction.taskSelected(task)}
            {estimateLabel}
            {customFieldDisplayValue}
            {customFieldOptions}
            {customFieldValue}
            {customFieldOptionValues}
            canStartTaskDrag={drag.canStartTask}
            taskDropMarkerVisible={(task, position) => drag.taskMarkerVisible(section, task, position)}
            onSectionDragOver={(event) => drag.handleSectionGroupDragOver(event, section)}
            onSectionDrop={(event) => { void drag.dropSectionOrTask(event, section); }}
            onToggleSectionSelection={() => interaction.toggleTaskGroupSelection(sectionTasks)}
            onToggleSectionCollapsed={() => toggleSectionCollapsed(section)}
            onSectionDraftChange={(value) => {
              sectionNameDrafts = {
                ...sectionNameDrafts,
                [section.id]: value,
              };
            }}
            onSaveSection={() => saveSection(section)}
            onToggleSectionOptionsMenu={() => {
              interaction.sectionOptionsMenuId = interaction.sectionOptionsMenuId === section.id ? null : section.id;
            }}
            onRestoreSection={() => {
              interaction.sectionOptionsMenuId = null;
              return restoreSection(section);
            }}
            onHideSection={() => {
              interaction.sectionOptionsMenuId = null;
              return hideSection(section);
            }}
            onArchiveSection={() => {
              interaction.sectionOptionsMenuId = null;
              return archiveSection(section);
            }}
            onSectionPointerDown={(event) => drag.handleSectionPointerDown(event, section)}
            onSectionPointerUp={drag.clearSectionGesture}
            onSectionPointerCancel={drag.clearSectionGesture}
            onSectionDragStart={(event) => drag.handleSectionDragStart(event, section)}
            onSectionDragEnd={drag.handleSectionDragEnd}
            onResizePointerDown={viewport.startResize}
            onResizeDoubleClick={viewport.handleResizeDoubleClick}
            onResizeKeydown={viewport.handleResizeKeydown}
            onSaveCustomFieldValue={saveTaskCustomFieldValueFromList}
            onToggleTaskSelection={interaction.toggleTaskSelection}
            onOpenTask={openTaskDetail}
            onTaskPointerDown={(event, task) => drag.handleTaskPointerDown(event, task)}
            onTaskPointerUp={drag.clearTaskGesture}
            onTaskPointerCancel={drag.clearTaskGesture}
            onTaskDragStart={(event, task) => drag.handleTaskDragStart(event, task)}
            onTaskDragEnd={drag.handleTaskDragEnd}
            onTaskDragOver={(event, task) => drag.handleTaskDragOver(event, section, task)}
            onTaskDrop={(event, task) => { void drag.dropTask(event, section, task); }}
            onToggleStatusMenu={(task) => interaction.toggleTaskMenu("status", task.id)}
            onSetStatus={(task, nextStatus) => { void setTaskStatusFromList(task, nextStatus); }}
            onTogglePriorityMenu={(task) => interaction.toggleTaskMenu("priority", task.id)}
            onSetPriority={(task, priority) => { void setTaskPriorityFromList(task, priority); }}
            onToggleStartDateMenu={(task) => interaction.toggleTaskMenu("start", task.id)}
            onCloseStartDateMenu={() => interaction.closeTaskMenu("start")}
            onSetStartDate={(task, startDate) => { void setTaskStartDateFromList(task, startDate); }}
            onClearStartDate={(task) => { void setTaskStartDateFromList(task, undefined); }}
            onSetStartTime={(task, startTime) => { void setTaskStartTimeFromList(task, startTime); }}
            onClearStartTime={(task) => { void setTaskStartTimeFromList(task, undefined); }}
            onToggleDueDateMenu={(task) => interaction.toggleTaskMenu("due", task.id)}
            onCloseDueDateMenu={() => interaction.closeTaskMenu("due")}
            onSetDueDate={(task, dueDate) => { void setTaskDueDateFromList(task, dueDate); }}
            onClearDueDate={(task) => { void setTaskDueDateFromList(task, undefined); }}
            onSetDueTime={(task, dueTime) => { void setTaskDueTimeFromList(task, dueTime); }}
            onClearDueTime={(task) => { void setTaskDueTimeFromList(task, undefined); }}
            onRenameTask={(task, title) => { void renameTaskFromList(task, title); }}
            taskExpanded={(task, hasSubtasks) => interaction.taskExpanded(task, hasSubtasks)}
            onToggleTaskExpanded={(task, hasSubtasks) => interaction.toggleTaskExpanded(task, hasSubtasks)}
            subtaskQuickAdd={quickAdd}
            onTaskDraftChange={(value) => {
                quickAdd.sectionTaskDrafts = {
                  ...quickAdd.sectionTaskDrafts,
                  [section.id]: value,
                };
            }}
            onTaskAddActiveChange={(active) => {
                if (active) {
                  quickAdd.activeSectionTaskDraftInputId = section.id;
                } else if (quickAdd.activeSectionTaskDraftInputId === section.id) {
                  quickAdd.activeSectionTaskDraftInputId = null;
                }
            }}
            onSubmitTask={() => quickAdd.submitSectionTask(section.id)}
        />
      {/each}
      {#if editAccess.structure}
      <ProjectListSectionAddRow
        gridTemplate={taskListGridTemplate}
        gridMinWidth={taskListGridMinWidth}
        leadingGridTemplate={taskListLeadingGridTemplate}
        label={t("projects.header.addSection")}
        draft={quickAdd.sectionDraft}
        active={quickAdd.sectionDraftInputActive}
        onDraftChange={(value) => {
          quickAdd.sectionDraft = value;
        }}
        onActiveChange={(active) => {
          quickAdd.sectionDraftInputActive = active;
        }}
        onSubmit={() => quickAdd.submitSection()}
      />
      {/if}
    {:else}
      {#each listTaskGroups as group (group.id)}
        {@const groupKey = projectListGroupTaskDraftKey(taskGroupBy, group)}
        {@const groupTitle = taskListGroupTitle(group.value)}
        {@const groupQuickAddPlan = quickAdd.groupPlan(group)}
        {@const groupCreateTarget = projectListGroupTaskCreateTarget(groupKey)}
        <section
          class="flex flex-col gap-0"
          style={`min-width: max(100%, ${taskListGridMinWidth});`}
        >
          <ProjectListGroupHeader
            title={groupTitle}
            gridTemplate={taskListGridTemplate}
            gridMinWidth={taskListGridMinWidth}
            leadingGridTemplate={taskListLeadingGridTemplate}
            taskCount={group.tasks.length}
            allSelected={interaction.allTasksSelected(group.tasks)}
            partiallySelected={interaction.someTasksSelected(group.tasks) && !interaction.allTasksSelected(group.tasks)}
            expanded={interaction.groupExpanded(groupKey)}
            onToggleSelection={() => interaction.toggleTaskGroupSelection(group.tasks)}
            onToggleExpanded={() => interaction.toggleGroupExpanded(groupKey)}
          />
          {#if interaction.groupExpanded(groupKey)}
          <ProjectListColumnHeaders
            mode="group"
            rowKey={`group:${groupKey}`}
            gridTemplate={taskListGridTemplate}
            gridMinWidth={taskListGridMinWidth}
            {taskListColumns}
            {taskListColumnLabel}
            onResizePointerDown={viewport.startResize}
            onResizeDoubleClick={viewport.handleResizeDoubleClick}
            onResizeKeydown={viewport.handleResizeKeydown}
          />
          <ProjectListTaskRows
            tasks={group.tasks}
            {statuses}
            {priorities}
            {taskListColumns}
            {projectCustomFields}
            {selectedTaskId}
            statusMenuTaskId={interaction.statusMenuTaskId}
            priorityMenuTaskId={interaction.priorityMenuTaskId}
            startDateMenuTaskId={interaction.startDateMenuTaskId}
            dueDateMenuTaskId={interaction.dueDateMenuTaskId}
            gridTemplate={taskListGridTemplate}
            gridMinWidth={taskListGridMinWidth}
            theme={theme.current}
            {statusForTask}
            {subtasksForTask}
            {scheduledLabel}
            {visibleTaskTags}
            {hiddenTaskTagCount}
            {blockedByDependencies}
            {blocksDependencies}
            taskSelected={(task) => interaction.taskSelected(task)}
            {estimateLabel}
            {customFieldDisplayValue}
            {customFieldOptions}
            {customFieldValue}
            {customFieldOptionValues}
            onSaveCustomFieldValue={saveTaskCustomFieldValueFromList}
            onToggleTaskSelection={interaction.toggleTaskSelection}
            onOpenTask={openTaskDetail}
            onToggleStatusMenu={(task) => interaction.toggleTaskMenu("status", task.id)}
            onSetStatus={(task, nextStatus) => { void setTaskStatusFromList(task, nextStatus); }}
            onTogglePriorityMenu={(task) => interaction.toggleTaskMenu("priority", task.id)}
            onSetPriority={(task, priority) => { void setTaskPriorityFromList(task, priority); }}
            onToggleStartDateMenu={(task) => interaction.toggleTaskMenu("start", task.id)}
            onCloseStartDateMenu={() => interaction.closeTaskMenu("start")}
            onSetStartDate={(task, startDate) => { void setTaskStartDateFromList(task, startDate); }}
            onClearStartDate={(task) => { void setTaskStartDateFromList(task, undefined); }}
            onSetStartTime={(task, startTime) => { void setTaskStartTimeFromList(task, startTime); }}
            onClearStartTime={(task) => { void setTaskStartTimeFromList(task, undefined); }}
            onToggleDueDateMenu={(task) => interaction.toggleTaskMenu("due", task.id)}
            onCloseDueDateMenu={() => interaction.closeTaskMenu("due")}
            onSetDueDate={(task, dueDate) => { void setTaskDueDateFromList(task, dueDate); }}
            onClearDueDate={(task) => { void setTaskDueDateFromList(task, undefined); }}
            onSetDueTime={(task, dueTime) => { void setTaskDueTimeFromList(task, dueTime); }}
            onClearDueTime={(task) => { void setTaskDueTimeFromList(task, undefined); }}
            onRenameTask={(task, title) => { void renameTaskFromList(task, title); }}
            taskExpanded={(task, hasSubtasks) => interaction.taskExpanded(task, hasSubtasks)}
            onToggleTaskExpanded={(task, hasSubtasks) => interaction.toggleTaskExpanded(task, hasSubtasks)}
            subtaskQuickAdd={quickAdd}
          />
            {#if groupQuickAddPlan.enabled && editAccess.tasks}
              <ProjectListTaskAddRow
                mode="group"
                rowId={groupKey}
                gridTemplate={taskListGridTemplate}
                gridMinWidth={taskListGridMinWidth}
                label={t("projects.list.addTaskInSection", groupTitle)}
                draft={quickAdd.groupTaskDrafts[groupKey] ?? ""}
                active={quickAdd.activeGroupTaskDraftInputId === groupKey}
                pending={quickAdd.pendingTarget !== null}
                error={quickAdd.errorFor(groupCreateTarget)}
                onDraftChange={(value) => {
                  quickAdd.groupTaskDrafts = {
                    ...quickAdd.groupTaskDrafts,
                    [groupKey]: value,
                  };
                }}
                onActiveChange={(active) => {
                  if (active) {
                    quickAdd.activeGroupTaskDraftInputId = groupKey;
                  } else if (quickAdd.activeGroupTaskDraftInputId === groupKey) {
                    quickAdd.activeGroupTaskDraftInputId = null;
                  }
                }}
                onSubmit={() => quickAdd.submitGroupTask(group)}
              />
            {/if}
          {/if}
        </section>
      {/each}
    {/if}
    {#if tasks.length === 0 && allProjectTasks.length > 0}
      <div class="rounded-md border border-dashed border-border px-2 py-3 text-[0.8rem] text-muted-foreground">
        {t("projects.filters.noMatchingTasks")}
      </div>
    {/if}
    {#if taskQuery}
      <ProjectListCalculationFooter query={taskQuery} gridTemplate={taskListGridTemplate} gridMinWidth={taskListGridMinWidth} columns={taskListColumns} columnLabel={taskListColumnLabel} />
    {/if}
  </div>
</div>
<ProjectListScrollbars
  scrollContainer={viewport.container}
  getMaxScrollLeft={viewport.maxHorizontalScrollLeft}
  onScrollPositionChange={viewport.setHorizontalScroll}
/>

<style>
  :global(.project-list-scroll .project-list-divider) {
    position: relative;
    --project-list-divider-right: 0.25rem;
  }

  :global(.project-list-scroll .project-list-divider)::after {
    position: absolute;
    right: var(--project-list-divider-right);
    bottom: 0;
    left: var(--project-list-divider-left);
    height: 0;
    border-bottom: 1px solid var(--cal-gridline);
    content: "";
    pointer-events: none;
  }

  :global(.project-list-scroll .project-list-sticky-row) {
    position: relative;
    z-index: 1;
    background-color: var(--cal-bg);
  }

  /* A header row is its own stacking context, so while its menu is open it rises above the rows below, including their open buttons and focused frozen cells (`z-index: 10`). */
  :global(.project-list-scroll .project-list-sticky-row:has([aria-expanded="true"])) {
    z-index: 11;
  }

  /* Native sticky positioning moves with the scroll in the same frame; a transform written from script lags behind compositor scrolling. */
  :global(.project-list-scroll .project-list-leading-row) {
    position: sticky;
    left: var(--project-list-content-inset);
  }

  :global(.project-list-scroll .project-list-add-row-caret) {
    animation: project-list-caret-blink 1s step-end infinite;
  }

  @keyframes project-list-caret-blink {
    0%,
    49% {
      opacity: 1;
    }

    50%,
    100% {
      opacity: 0;
    }
  }

  .project-list-scroll {
    --project-list-content-inset: 1rem;
    --collection-surface: var(--cal-bg);
    overflow-x: hidden;
    overflow-y: auto;
    padding-right: 0.5rem;
    padding-bottom: 0.5rem;
    scrollbar-width: none;
  }

  :global(.project-list-scroll .project-list-frozen-cell) {
    position: sticky;
    z-index: 3;
    border-radius: 0;
    background-color: var(--project-list-row-bg, var(--cal-bg));
  }

  /* The gutter sits outside the table, so a frozen checkbox or chevron keeps the list surface instead of the row color. */
  :global(.project-list-scroll .project-list-frozen-cell.project-list-gutter-cell) {
    background-color: var(--cal-bg);
  }

  :global(.project-list-scroll .project-list-frozen-cell:focus-within),
  :global(.project-list-scroll .project-list-frozen-cell:has([aria-expanded="true"])) {
    z-index: 10;
  }

  :global(.project-list-scroll .project-list-wrap-cell .truncate) {
    overflow: visible;
    white-space: normal;
    overflow-wrap: anywhere;
  }

  /* The custom tracks are hidden on the mobile shell, so it reserves no gutter for them. */
  :global(html[data-shell="mobile"]) .project-list-scroll {
    padding-right: 0;
    padding-bottom: 0;
  }

  .project-list-scroll[data-mobile-layout="true"] {
    overflow-x: auto;
    touch-action: pan-x pan-y pinch-zoom;
  }

  .project-list-scroll[data-mobile-layout="true"] :global(.project-list-leading-row) {
    z-index: 2;
    width: min(22rem, calc(100vw - 2rem));
    /* The fill leaves the bottom pixel clear so the header's divider stays visible under the pinned label and controls, as task row dividers do once their gutter scrolls away. */
    background: linear-gradient(var(--cal-bg) 0 0) left top / 100% calc(100% - 1px) no-repeat;
  }

  .project-list-scroll::-webkit-scrollbar {
    display: none;
  }
</style>
