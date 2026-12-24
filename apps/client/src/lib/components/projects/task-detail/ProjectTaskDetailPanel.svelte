<script module lang="ts">
  import {
    beginLazyComponentLoad,
    createLazyComponentLoader,
    rejectLazyComponentLoad,
    resolveLazyComponentLoad,
    type LazyComponentLoadState,
  } from "$lib/lazy-component-loader";

  const TASK_MOVE_DIALOG_LOAD_KEY = "task-move-dialog";
  type TaskMoveDialogLoadKey = typeof TASK_MOVE_DIALOG_LOAD_KEY;
  /** The move dialog constructor, loaded on the first move so its audience and copy logic stay out of route closures. */
  type TaskMoveDialogComponent = typeof import("./ProjectTaskMoveDialog.svelte").default;

  const taskMoveDialogLoader = createLazyComponentLoader<TaskMoveDialogLoadKey, TaskMoveDialogComponent>({
    [TASK_MOVE_DIALOG_LOAD_KEY]: () => import("./ProjectTaskMoveDialog.svelte"),
  });
</script>

<script lang="ts">
  import { getWorkspacePaneShown } from "$lib/workspace-tabs/pane-shown";
  import { Temporal } from "@js-temporal/polyfill";
  import CalendarScrollbar from "$lib/components/calendar/CalendarScrollbar.svelte";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import {
    selectDateRangeEnd,
    selectDateRangeStart,
  } from "$lib/calendar/date-range-selection";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { userErrorMessage } from "$lib/i18n/user-errors";
  import { activateModalFocus } from "$lib/modal-focus";
  import { BUILD_PLATFORM_PROFILE, platformHasCapability } from "$lib/platform";
  import type {
    ProjectChecklistItem,
    ProjectCustomField,
    ProjectCustomFieldOption,
    ProjectTag,
    ProjectLinkableEvent,
    ProjectPriority,
    ProjectStatus,
    ProjectTask,
    ProjectTaskType,
  } from "$lib/projects/types";
  import type { ProjectTaskUpdatePatch } from "$lib/projects/snapshot/update-payloads";
  import { getCalendar } from "$lib/stores/calendar.svelte";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import { cn } from "$lib/utils";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";
  import type { ProjectTaskModalLayout } from "$lib/projects/toolbar";
  import {
    canCreateTag as canCreateTaskTag,
    dependencyCandidateTasks as buildDependencyCandidateTasks,
    parentTaskCandidateTasks as buildParentTaskCandidateTasks,
    projectTaskDetailCustomFieldDirty,
    projectTaskDetailCustomFieldDrafts,
    projectTaskDetailMergeSavedCustomFieldDraft,
    projectTaskDetailCustomFieldRawDraft,
    projectTaskDetailCustomFieldSaveDraft,
    projectTaskDetailDraftDirty,
    projectTaskDetailDateReminder,
    projectTaskDetailDraftFromTask,
    projectTaskDetailDraftPatch,
    projectTaskDetailDraftsEqual,
    projectTaskNewDetailDraft,
    projectTaskNewDetailDraftHasExtras,
    tagCandidateTags as buildTagCandidateTags,
    type ProjectTaskDetailDraft,
    type ProjectTaskDetailCustomFieldDrafts,
  } from "$lib/projects/tasks/detail";
  import {
    applyProjectTaskDraftRelations,
    emptyProjectTaskDraftRelations,
    moveProjectTaskDraftEntry,
    projectTaskDraftChecklistItems,
    projectTaskDraftDependencies,
    projectTaskDraftHasTagName,
    projectTaskDraftPreview,
    projectTaskDraftRelationsChanged,
    projectTaskDraftSubtaskTasks,
    projectTaskDraftTags,
    removeProjectTaskDraftTag,
    type ProjectTaskDraftCustomFieldValue,
    type ProjectTaskDraftRelations,
    type ProjectTaskDraftRelationWriter,
  } from "$lib/projects/tasks/draft-relations";
  import ProjectFieldConflict from "$lib/components/projects/conflicts/ProjectFieldConflict.svelte";
  import ProjectTaskDetailChecklistSection from "./ProjectTaskDetailChecklistSection.svelte";
  import ProjectTaskDetailCustomFieldsSection from "./ProjectTaskDetailCustomFieldsSection.svelte";
  import ProjectTaskDetailDescriptionSection from "./ProjectTaskDetailDescriptionSection.svelte";
  import ProjectTaskDetailDependenciesSection from "./ProjectTaskDetailDependenciesSection.svelte";
  import ProjectTaskDetailFooter from "./ProjectTaskDetailFooter.svelte";
  import { getProjectEditAccessContext } from "$lib/components/projects/edit-access-context";
  import ProjectTaskDetailHeader from "./ProjectTaskDetailHeader.svelte";
  import ProjectTaskDetailHistorySection from "./ProjectTaskDetailHistorySection.svelte";
  import ProjectTaskDetailParentSection from "./ProjectTaskDetailParentSection.svelte";
  import ProjectTaskDetailPlanningSection from "./ProjectTaskDetailPlanningSection.svelte";
  import ProjectTaskDetailPropertiesSection from "./ProjectTaskDetailPropertiesSection.svelte";
  import ProjectTaskDetailScheduledBlocksController from "./ProjectTaskDetailScheduledBlocksController.svelte";
  import ProjectTaskDetailSubtasksSection from "./ProjectTaskDetailSubtasksSection.svelte";
  import ProjectTaskDetailTagsSection from "./ProjectTaskDetailTagsSection.svelte";
  import { OPENING_MAY_FOCUS_TEXT } from "$lib/mobile/keyboard";

  let {
    taskId,
    layout = "modal",
    showArchivedTasks,
    showInactiveSections,
    onClose,
    onOpenTask,
    onShowArchivedTasks,
    draftProjectId = null,
    onCreated,
  }: {
    /** Existing task to edit, or null while composing a new task draft. */
    taskId: string | null;
    layout?: ProjectTaskModalLayout;
    showArchivedTasks: boolean;
    showInactiveSections: boolean;
    onClose: () => void;
    onOpenTask: (taskId: string) => void;
    onShowArchivedTasks: () => void;
    /** Project that receives the new task when no task ID is given. */
    draftProjectId?: string | null;
    /** Called after a draft is created so the parent can show the persisted task. */
    onCreated?: (task: ProjectTask) => void;
  } = $props();

  const projects = useProjects();
  const calendar = getCalendar();
  const theme = getTheme();
  const { t } = getLocalization();
  const mobileBackStack = getMobileBackStack();
  const androidSystemBackAvailable = platformHasCapability(
    BUILD_PLATFORM_PROFILE,
    "system.android-back",
  );

  let detailDraftTaskId = $state<string | null>(null);
  let detailDialog = $state<HTMLDivElement | null>(null);
  let detailDraftUpdatedAt = $state<string | null>(null);
  let detailTitle = $state("");
  let detailDescription = $state("");
  let detailSectionId = $state("");
  let detailStatusId = $state("");
  let detailPriority = $state<ProjectPriority>("normal");
  let detailTaskType = $state<ProjectTaskType>("task");
  let detailEstimateMinutes = $state("");
  let detailStartDate = $state("");
  let detailStartTime = $state("");
  let detailStartReminderMinutes = $state<number | null>(null);
  let detailDueDate = $state("");
  let detailDueTime = $state("");
  let detailDueReminderMinutes = $state<number | null>(null);
  let detailTargetEndDate = $state("");
  let detailBlockerReason = $state("");
  let detailChangeReason = $state("");
  let detailMilestone = $state(false);
  /** The task a save, archive, or restore runs for, named by a token so a superseded run cannot end a later one. */
  let detailSave = $state.raw<{ readonly targetId: string; readonly token: symbol } | null>(null);
  let detailError = $state<string | null>(null);
  let detailScrollContainer: HTMLDivElement | undefined = $state();
  let discardCloseConfirmOpen = $state(false);
  /** The task the move dialog moves into another project and the dialog's import, or null while the dialog is closed. */
  let taskMove = $state.raw<{
    readonly task: ProjectTask;
    readonly load: LazyComponentLoadState<TaskMoveDialogLoadKey, TaskMoveDialogComponent>;
  } | null>(null);
  let datePickerTarget: DetailDateTarget | null = $state(null);
  let customFieldDatePickerTarget = $state<string | null>(null);
  let pendingTaskOpenId = $state<string | null>(null);
  let subtaskDraft = $state("");
  let checklistDraft = $state("");
  let tagDraft = $state("");
  let checklistTitleDrafts = $state<Record<string, string>>({});
  let customFieldTextDrafts = $state<Record<string, string>>({});
  let customFieldNumberDrafts = $state<Record<string, string>>({});
  let customFieldDateDrafts = $state<Record<string, string>>({});
  let customFieldCheckboxDrafts = $state<Record<string, boolean>>({});
  let customFieldSelectDrafts = $state<Record<string, string>>({});
  let customFieldMultiDrafts = $state<Record<string, string[]>>({});
  const customFieldSaveGenerations = new Map<string, number>();
  const customFieldSaveQueues = new Map<string, Promise<void>>();
  let dependencySearch = $state("");
  let parentTaskSearch = $state("");

  type DetailDateTarget = "start" | "due" | "target";

  let newTaskInitialDraft = $state<ProjectTaskDetailDraft | null>(null);
  let draftRelations = $state<ProjectTaskDraftRelations>(emptyProjectTaskDraftRelations());
  let draftTaskId = $state(crypto.randomUUID());
  let draftStartedAt = $state(Temporal.Now.instant().toString());
  /** Error to show once the task created from a draft is loaded for editing. */
  let createdTaskError = $state<{ taskId: string; message: string } | null>(null);

  const selectedTask = $derived(taskId ? projects.taskById(taskId) : undefined);
  const draftMode = $derived(!taskId && draftProjectId !== null);
  /** The task the panel shows, or the draft's own id while a new task is composed. */
  const detailTargetId = $derived(selectedTask?.id ?? (draftMode ? draftTaskId : null));
  const detailSaving = $derived(detailSave !== null && detailSave.targetId === detailTargetId);
  const draftTask = $derived(
    draftMode && draftProjectId
      ? projectTaskDraftPreview({
          id: draftTaskId,
          projectId: draftProjectId,
          draft: currentDetailDraft(),
          parentTaskId: draftRelations.parentTaskId,
          timestamp: draftStartedAt,
        })
      : undefined,
  );
  /** Persisted task, or the stand-in for an unsaved draft, shown by the detail sections. */
  const sectionTask = $derived(selectedTask ?? draftTask);
  const selectedProjectId = $derived(selectedTask?.projectId ?? (draftMode ? draftProjectId : null));
  const editAccessContext = getProjectEditAccessContext();
  const detailAccess = $derived(editAccessContext.of(selectedProjectId));
  const allProjectSections = $derived(projects.sectionsForProjectIncludingInactive(selectedProjectId));
  const sections = $derived.by(() =>
    showInactiveSections ? allProjectSections : projects.sectionsForProject(selectedProjectId)
  );
  const visibleSectionIds = $derived.by(() => new Set(sections.map((section) => section.id)));
  const statuses = $derived(projects.taskStatusesForProject(selectedProjectId));
  const priorities = $derived(projects.taskPrioritiesForProject(selectedProjectId));
  const activeProjectTasks = $derived.by(() =>
    projects.tasksForProject(selectedProjectId).filter((task) => visibleSectionIds.has(task.sectionId))
  );
  const allProjectTasksWithArchived = $derived.by(() =>
    projects.tasksForProjectIncludingArchived(selectedProjectId)
      .filter((task) => visibleSectionIds.has(task.sectionId))
  );
  const allProjectTasks = $derived(showArchivedTasks ? allProjectTasksWithArchived : activeProjectTasks);
  const projectCustomFields = $derived(projects.customFieldsForProject(selectedProjectId));
  const allProjectEvents = $derived.by(() => {
    if (!selectedProjectId) return [];
    return calendar.sourceEvents
      .filter((event) => event.projectId === selectedProjectId)
      .sort((a, b) => a.start.localeCompare(b.start));
  });
  const detailDirty = $derived.by(() => {
    if (draftMode) {
      return newTaskInitialDraft !== null
        && !projectTaskDetailDraftsEqual(newTaskInitialDraft, currentDetailDraft());
    }
    if (!selectedTask) return false;
    return projectTaskDetailDraftDirty(selectedTask, currentDetailDraft());
  });
  const detailCanSubmit = $derived(draftMode ? detailTitle.trim().length > 0 : detailDirty);
  const detailHasUnsavedEdits = $derived.by(() => {
    if (draftMode) {
      return detailDirty
        || projectTaskDraftRelationsChanged(draftRelations)
        || draftCustomFieldsChanged();
    }
    if (!selectedTask) return false;
    return detailDirty
      || projectCustomFields.some((field) => customFieldValueDirty(selectedTask, field))
      || projects.checklistItemsForTask(selectedTask.id).some(
        (item) => (checklistTitleDrafts[item.id] ?? item.title) !== item.title,
      );
  });
  const todayDate = $derived(Temporal.Now.plainDateISO().toString());

  $effect(() => {
    if (!selectedTask) return;
    if (
      detailDraftTaskId !== selectedTask.id
      || (!detailHasUnsavedEdits && detailDraftUpdatedAt !== selectedTask.updatedAt)
    ) {
      loadTaskDetailDraft(selectedTask);
    }
  });

  $effect(() => {
    if (!draftMode || !draftProjectId || newTaskInitialDraft) return;
    const sectionId = projects.defaultSection(draftProjectId)?.id;
    const statusId = projects.defaultStatus(draftProjectId)?.id;
    if (!sectionId || !statusId) return;
    loadNewTaskDraft(draftProjectId, projectTaskNewDetailDraft({ sectionId, statusId }));
  });

  function statusForTask(task: ProjectTask): ProjectStatus | undefined {
    return projects.statusById(task.statusId);
  }

  function taskById(taskId: string): ProjectTask | undefined {
    return allProjectTasks.find((task) => task.id === taskId);
  }

  function blockedByDependencies(task: ProjectTask) {
    if (draftMode) return projectTaskDraftDependencies(draftRelations, task.id, draftStartedAt);
    return projects.dependenciesBlockingTask(task.id);
  }

  function blocksDependencies(task: ProjectTask) {
    if (draftMode) return [];
    return projects.dependenciesBlockedByTask(task.id);
  }

  function checklistItemsForTask(task: ProjectTask): ProjectChecklistItem[] {
    if (draftMode) return projectTaskDraftChecklistItems(draftRelations, task.id, draftStartedAt);
    return projects.checklistItemsForTask(task.id);
  }

  function eventIdsForTask(task: ProjectTask): string[] {
    if (draftMode) return draftRelations.eventIds;
    return projects.eventLinksForTask(task.id).map((link) => link.eventId);
  }

  function historyForTask(task: ProjectTask) {
    if (draftMode) return [];
    return projects.taskChangeEventsForTask(task.id).slice(0, 8);
  }

  function searchLinkableEvents(
    projectId: string,
    taskId: string,
    query: string,
    startDate?: string,
    endDate?: string,
    limit?: number,
  ): Promise<ProjectLinkableEvent[]> {
    // A draft has no persisted identity yet, so search as an unlinked task.
    const searchTaskId = draftMode ? "" : taskId;
    return projects.searchLinkableEvents(projectId, searchTaskId, query, startDate, endDate, limit);
  }

  function dependencyCandidateTasks(task: ProjectTask): ProjectTask[] {
    return buildDependencyCandidateTasks({
      task,
      allProjectTasks,
      blockedByDependencies: blockedByDependencies(task),
      dependencySearch,
    });
  }

  function taskHasAnySubtasks(task: ProjectTask): boolean {
    if (draftMode) return draftRelations.subtasks.length > 0;
    return projects.subtasksForTaskIncludingArchived(task.id).length > 0;
  }

  function parentTaskCandidateTasks(task: ProjectTask): ProjectTask[] {
    return buildParentTaskCandidateTasks({
      task,
      activeProjectTasks,
      parentTaskSearch,
    });
  }

  function tagsForTask(task: ProjectTask): ProjectTag[] {
    if (draftMode) {
      return projectTaskDraftTags({
        relations: draftRelations,
        projectTags: projects.tagsForProject(task.projectId),
        projectId: task.projectId,
        timestamp: draftStartedAt,
      });
    }
    return projects.tagsForTask(task.id);
  }

  function tagCandidateTags(task: ProjectTask): ProjectTag[] {
    const tags = draftMode
      ? projects.tagsForProject(task.projectId).filter((tag) => !draftRelations.tagIds.includes(tag.id))
      : projects.unlinkedTagsForTask(task);
    return buildTagCandidateTags({ tags, tagDraft });
  }

  function canCreateTag(task: ProjectTask): boolean {
    const projectTags = projects.tagsForProject(task.projectId);
    return canCreateTaskTag({ projectTags, tagDraft })
      && (!draftMode || !projectTaskDraftHasTagName(draftRelations, projectTags, tagDraft));
  }

  function customFieldOptions(field: ProjectCustomField): ProjectCustomFieldOption[] {
    return projects.customFieldOptionsForField(field.id);
  }

  function currentDetailDraft(): ProjectTaskDetailDraft {
    return {
      title: detailTitle,
      description: detailDescription,
      sectionId: detailSectionId,
      statusId: detailStatusId,
      priority: detailPriority,
      taskType: detailTaskType,
      estimateMinutes: detailEstimateMinutes,
      startDate: detailStartDate,
      startTime: detailStartTime,
      startReminderMinutes: detailStartReminderMinutes,
      dueDate: detailDueDate,
      dueTime: detailDueTime,
      dueReminderMinutes: detailDueReminderMinutes,
      targetEndDate: detailTargetEndDate,
      blockerReason: detailBlockerReason,
      changeReason: detailChangeReason,
      milestone: detailMilestone,
    };
  }

  function currentCustomFieldDrafts(): ProjectTaskDetailCustomFieldDrafts {
    return {
      textDrafts: customFieldTextDrafts,
      numberDrafts: customFieldNumberDrafts,
      dateDrafts: customFieldDateDrafts,
      checkboxDrafts: customFieldCheckboxDrafts,
      selectDrafts: customFieldSelectDrafts,
      multiDrafts: customFieldMultiDrafts,
    };
  }

  function customFieldValueDirty(task: ProjectTask, field: ProjectCustomField): boolean {
    // Draft values are written on creation, so they never offer a separate save.
    if (draftMode) return false;
    return projectTaskDetailCustomFieldDirty({
      field,
      drafts: currentCustomFieldDrafts(),
      value: projects.customFieldValueForTask(task.id, field.id),
      optionValues: projects.customFieldOptionValuesForTask(task.id, field.id),
    });
  }

  function draftCustomFieldDirty(field: ProjectCustomField): boolean {
    return projectTaskDetailCustomFieldDirty({
      field,
      drafts: currentCustomFieldDrafts(),
      value: undefined,
      optionValues: [],
    });
  }

  function draftCustomFieldsChanged(): boolean {
    return projectCustomFields.some(draftCustomFieldDirty);
  }

  /**
   * Parses the custom field values set on a draft. Returns the first invalid
   * reason instead when a value cannot be saved.
   */
  function draftCustomFieldValues():
    | { ok: true; values: ProjectTaskDraftCustomFieldValue[] }
    | { ok: false; message: string } {
    const values: ProjectTaskDraftCustomFieldValue[] = [];
    for (const field of projectCustomFields.filter(draftCustomFieldDirty)) {
      const draft = projectTaskDetailCustomFieldSaveDraft({ field, drafts: currentCustomFieldDrafts() });
      if (!draft.ok) {
        return {
          ok: false,
          message: draft.reason === "invalid-number"
            ? t("projects.customFields.invalidNumber")
            : t("projects.detail.invalidDate"),
        };
      }
      values.push({ fieldId: field.id, ...draft.value });
    }
    return { ok: true, values };
  }

  function subtasksForTask(parent: ProjectTask): ProjectTask[] {
    if (draftMode) return projectTaskDraftSubtaskTasks(draftRelations, parent);
    return showArchivedTasks
      ? projects.subtasksForTaskIncludingArchived(parent.id)
      : projects.subtasksForTask(parent.id);
  }

  function applyDetailDraft(detailDraft: ProjectTaskDetailDraft): void {
    detailTitle = detailDraft.title;
    detailDescription = detailDraft.description;
    detailSectionId = detailDraft.sectionId;
    detailStatusId = detailDraft.statusId;
    detailPriority = detailDraft.priority;
    detailTaskType = detailDraft.taskType;
    detailEstimateMinutes = detailDraft.estimateMinutes;
    detailStartDate = detailDraft.startDate;
    detailStartTime = detailDraft.startTime;
    detailStartReminderMinutes = detailDraft.startReminderMinutes;
    detailDueDate = detailDraft.dueDate;
    detailDueTime = detailDraft.dueTime;
    detailDueReminderMinutes = detailDraft.dueReminderMinutes;
    detailTargetEndDate = detailDraft.targetEndDate;
    detailBlockerReason = detailDraft.blockerReason;
    detailChangeReason = detailDraft.changeReason;
    detailMilestone = detailDraft.milestone;
    detailError = null;
    datePickerTarget = null;
  }

  function loadNewTaskDraft(projectId: string, detailDraft: ProjectTaskDetailDraft): void {
    newTaskInitialDraft = detailDraft;
    draftRelations = emptyProjectTaskDraftRelations();
    draftTaskId = crypto.randomUUID();
    draftStartedAt = Temporal.Now.instant().toString();
    applyDetailDraft(detailDraft);
    loadRelationDrafts({}, projectTaskDetailCustomFieldDrafts({
      fields: projects.customFieldsForProject(projectId),
      valueForField: () => undefined,
      optionValuesForField: () => [],
    }));
  }

  function loadTaskDetailDraft(task: ProjectTask): void {
    detailDraftTaskId = task.id;
    detailDraftUpdatedAt = task.updatedAt;
    applyDetailDraft(projectTaskDetailDraftFromTask(task));
    if (createdTaskError?.taskId === task.id) detailError = createdTaskError.message;
    createdTaskError = null;
    loadRelationDrafts(
      Object.fromEntries(projects.checklistItemsForTask(task.id).map((item) => [item.id, item.title])),
      projectTaskDetailCustomFieldDrafts({
        fields: projects.customFieldsForProject(task.projectId),
        valueForField: (field) => projects.customFieldValueForTask(task.id, field.id),
        optionValuesForField: (field) => projects.customFieldOptionValuesForTask(task.id, field.id),
      }),
    );
  }

  function loadRelationDrafts(
    checklistTitles: Record<string, string>,
    customFieldDrafts: ProjectTaskDetailCustomFieldDrafts,
  ): void {
    subtaskDraft = "";
    checklistDraft = "";
    tagDraft = "";
    checklistTitleDrafts = checklistTitles;
    customFieldTextDrafts = customFieldDrafts.textDrafts;
    customFieldNumberDrafts = customFieldDrafts.numberDrafts;
    customFieldDateDrafts = customFieldDrafts.dateDrafts;
    customFieldCheckboxDrafts = customFieldDrafts.checkboxDrafts;
    customFieldSelectDrafts = customFieldDrafts.selectDrafts;
    customFieldMultiDrafts = customFieldDrafts.multiDrafts;
    dependencySearch = "";
    parentTaskSearch = "";
    datePickerTarget = null;
    customFieldDatePickerTarget = null;
  }

  function closeTaskDetailImmediately(): void {
    if (selectedTask) loadTaskDetailDraft(selectedTask);
    newTaskInitialDraft = null;
    onClose();
  }

  function requestTaskDetailClose(): void {
    if (detailHasUnsavedEdits) {
      pendingTaskOpenId = null;
      discardCloseConfirmOpen = true;
      return;
    }
    closeTaskDetailImmediately();
  }

  $effect(() => {
    if (!androidSystemBackAvailable) return;
    return mobileBackStack.activate({
      handle: requestTaskDetailClose,
    });
  });

  $effect(() => {
    if (!androidSystemBackAvailable || !datePickerTarget) return;
    return mobileBackStack.activate({
      handle: () => {
        datePickerTarget = null;
      },
    });
  });

  $effect(() => {
    if (!androidSystemBackAvailable || !customFieldDatePickerTarget) return;
    return mobileBackStack.activate({
      handle: () => {
        customFieldDatePickerTarget = null;
      },
    });
  });

  $effect(() => {
    if ((!selectedTask && !draftMode) || !detailDialog || discardCloseConfirmOpen) return;
    // Opening an existing task on a phone focuses the dialog itself so its title field does not open the keyboard.
    return activateModalFocus(detailDialog, draftMode || OPENING_MAY_FOCUS_TEXT ? null : detailDialog);
  });

  function confirmDiscardTaskDetail(): void {
    discardCloseConfirmOpen = false;
    const nextTaskId = pendingTaskOpenId;
    pendingTaskOpenId = null;
    if (selectedTask) loadTaskDetailDraft(selectedTask);
    if (nextTaskId) {
      onOpenTask(nextTaskId);
      return;
    }
    newTaskInitialDraft = null;
    onClose();
  }

  function cancelDiscardTaskDetail(): void {
    discardCloseConfirmOpen = false;
    pendingTaskOpenId = null;
  }

  function openTaskDetail(task: ProjectTask): void {
    if (detailHasUnsavedEdits) {
      pendingTaskOpenId = task.id;
      discardCloseConfirmOpen = true;
      return;
    }
    onOpenTask(task.id);
  }

  /** Whether the pane is on screen; a kept hidden pane takes no keys. */
  const paneShown = getWorkspacePaneShown();
  function handleTaskDetailKeydown(event: KeyboardEvent): void {
    if (!paneShown()) return;
    if (event.key !== "Escape" || event.defaultPrevented || discardCloseConfirmOpen) return;
    if (detailDialog?.querySelector("[data-app-floating-surface]")) return;
    event.preventDefault();
    event.stopPropagation();
    requestTaskDetailClose();
  }

  function setDetailDateValue(target: DetailDateTarget, value: string): void {
    if (target === "start") {
      detailStartDate = value;
      if (!value) {
        detailStartTime = "";
        detailStartReminderMinutes = null;
      }
      return;
    }
    if (target === "due") {
      detailDueDate = value;
      if (!value) {
        detailDueTime = "";
        detailDueReminderMinutes = null;
      }
      return;
    }
    if (target === "target") {
      detailTargetEndDate = value;
      return;
    }
  }

  /** Set a start time, keeping a reminder offset the new time still offers. */
  function changeDetailStartTime(time: string | null): void {
    detailStartTime = time ?? "";
    detailStartReminderMinutes = projectTaskDetailDateReminder(detailStartDate, detailStartTime, detailStartReminderMinutes);
  }

  /** Set a due time, keeping a reminder offset the new time still offers. */
  function changeDetailDueTime(time: string | null): void {
    detailDueTime = time ?? "";
    detailDueReminderMinutes = projectTaskDetailDateReminder(detailDueDate, detailDueTime, detailDueReminderMinutes);
  }

  function toggleDetailDatePicker(target: DetailDateTarget): void {
    datePickerTarget = datePickerTarget === target ? null : target;
    customFieldDatePickerTarget = null;
  }

  function selectDetailDate(dateStr: string): void {
    if (!datePickerTarget) return;
    if (datePickerTarget === "start") {
      const nextRange = selectDateRangeStart({
        selectedDate: dateStr,
        startDate: detailStartDate || undefined,
        endDate: detailDueDate || undefined,
      });
      detailStartDate = nextRange.startDate ?? "";
      detailDueDate = nextRange.endDate ?? "";
      datePickerTarget = null;
      return;
    }
    if (datePickerTarget === "due") {
      const nextRange = selectDateRangeEnd({
        selectedDate: dateStr,
        startDate: detailStartDate || undefined,
        endDate: detailDueDate || undefined,
      });
      detailStartDate = nextRange.startDate ?? "";
      detailDueDate = nextRange.endDate ?? "";
      datePickerTarget = null;
      return;
    }
    setDetailDateValue(datePickerTarget, dateStr);
    datePickerTarget = null;
  }

  function clearDetailDate(target: DetailDateTarget): void {
    setDetailDateValue(target, "");
    if (datePickerTarget === target) datePickerTarget = null;
  }

  function selectCustomFieldDate(dateStr: string): void {
    if (!customFieldDatePickerTarget) return;
    customFieldDateDrafts = {
      ...customFieldDateDrafts,
      [customFieldDatePickerTarget]: dateStr,
    };
    customFieldDatePickerTarget = null;
  }

  function clearCustomFieldDate(fieldId: string): void {
    customFieldDateDrafts = {
      ...customFieldDateDrafts,
      [fieldId]: "",
    };
    if (customFieldDatePickerTarget === fieldId) customFieldDatePickerTarget = null;
  }

  function toggleCustomFieldMultiOption(field: ProjectCustomField, option: ProjectCustomFieldOption): void {
    const current = customFieldMultiDrafts[field.id] ?? [];
    customFieldMultiDrafts = {
      ...customFieldMultiDrafts,
      [field.id]: current.includes(option.id)
        ? current.filter((optionId) => optionId !== option.id)
        : [...current, option.id],
    };
  }

  async function saveTaskCustomField(task: ProjectTask, field: ProjectCustomField): Promise<void> {
    if (draftMode) return;
    detailError = null;
    const requestKey = `${task.id}:${field.id}`;
    const requestGeneration = (customFieldSaveGenerations.get(requestKey) ?? 0) + 1;
    customFieldSaveGenerations.set(requestKey, requestGeneration);
    const submittedDrafts = currentCustomFieldDrafts();
    const submittedRawDraft = projectTaskDetailCustomFieldRawDraft({
      field,
      drafts: submittedDrafts,
    });
    let saveRequest: Promise<void> | null = null;
    try {
      const draft = projectTaskDetailCustomFieldSaveDraft({
        field,
        drafts: submittedDrafts,
      });
      if (!draft.ok) {
        detailError = draft.reason === "invalid-number"
          ? t("projects.customFields.invalidNumber")
          : t("projects.detail.invalidDate");
        return;
      }
      const previousSave = customFieldSaveQueues.get(requestKey) ?? Promise.resolve();
      saveRequest = previousSave
        .catch(() => undefined)
        .then(() => projects.saveCustomFieldValue({
          taskId: task.id,
          fieldId: field.id,
          ...draft.value,
        }));
      customFieldSaveQueues.set(requestKey, saveRequest);
      await saveRequest;
      if (selectedTask?.id !== task.id) return;
      const mergedDrafts = projectTaskDetailMergeSavedCustomFieldDraft({
        field,
        drafts: currentCustomFieldDrafts(),
        saved: draft.value,
        submittedRawDraft,
        requestGeneration,
        latestRequestGeneration: customFieldSaveGenerations.get(requestKey) ?? 0,
      });
      customFieldTextDrafts = mergedDrafts.textDrafts;
      customFieldNumberDrafts = mergedDrafts.numberDrafts;
      customFieldDateDrafts = mergedDrafts.dateDrafts;
      customFieldCheckboxDrafts = mergedDrafts.checkboxDrafts;
      customFieldSelectDrafts = mergedDrafts.selectDrafts;
      customFieldMultiDrafts = mergedDrafts.multiDrafts;
    } catch (error) {
      if (
        customFieldSaveGenerations.get(requestKey) !== requestGeneration
        || selectedTask?.id !== task.id
      ) return;
      detailError = userErrorMessage(error, t("projects.customFields.valueSaveFailed"));
    } finally {
      if (saveRequest && customFieldSaveQueues.get(requestKey) === saveRequest) {
        customFieldSaveQueues.delete(requestKey);
      }
    }
  }

  async function submitSubtask(parent: ProjectTask): Promise<void> {
    const statusId = projects.defaultStatus(parent.projectId)?.id ?? parent.statusId;
    if (draftMode) {
      const title = subtaskDraft.trim();
      if (!title) return;
      draftRelations = {
        ...draftRelations,
        subtasks: [...draftRelations.subtasks, { id: crypto.randomUUID(), title, statusId }],
      };
      subtaskDraft = "";
      return;
    }
    await projects.addTask(parent.projectId, subtaskDraft, parent.sectionId, statusId, parent.id);
    subtaskDraft = "";
  }

  async function toggleSubtaskComplete(subtask: ProjectTask): Promise<void> {
    if (!draftMode) {
      await projects.toggleTaskDone(subtask);
      return;
    }
    const target = statusForTask(subtask)?.terminal
      ? projects.reopenStatus(subtask.projectId)
      : projects.doneStatus(subtask.projectId);
    if (!target) return;
    draftRelations = {
      ...draftRelations,
      subtasks: draftRelations.subtasks.map((entry) =>
        entry.id === subtask.id ? { ...entry, statusId: target.id } : entry),
    };
  }

  function removeDraftSubtask(subtask: ProjectTask): void {
    draftRelations = {
      ...draftRelations,
      subtasks: draftRelations.subtasks.filter((entry) => entry.id !== subtask.id),
    };
  }

  async function submitChecklistItem(task: ProjectTask): Promise<void> {
    if (draftMode) {
      const title = checklistDraft.trim();
      if (!title) return;
      const id = crypto.randomUUID();
      draftRelations = {
        ...draftRelations,
        checklist: [...draftRelations.checklist, { id, title, completed: false }],
      };
      checklistTitleDrafts = { ...checklistTitleDrafts, [id]: title };
      checklistDraft = "";
      return;
    }
    await projects.addChecklistItem(task.id, checklistDraft);
    checklistDraft = "";
  }

  async function setChecklistItemCompleted(item: ProjectChecklistItem, completed: boolean): Promise<void> {
    if (!draftMode) {
      await projects.setChecklistItemCompleted(item, completed);
      return;
    }
    draftRelations = {
      ...draftRelations,
      checklist: draftRelations.checklist.map((entry) =>
        entry.id === item.id ? { ...entry, completed } : entry),
    };
  }

  async function saveChecklistItem(item: ProjectChecklistItem): Promise<void> {
    const title = (checklistTitleDrafts[item.id] ?? item.title).trim();
    if (!title) {
      detailError = t("projects.detail.checklistItemTitleRequired");
      return;
    }
    detailError = null;
    if (draftMode) {
      draftRelations = {
        ...draftRelations,
        checklist: draftRelations.checklist.map((entry) =>
          entry.id === item.id ? { ...entry, title } : entry),
      };
    } else {
      await projects.updateChecklistItem(item, { title });
    }
    checklistTitleDrafts = { ...checklistTitleDrafts, [item.id]: title };
  }

  async function deleteChecklistItem(item: ProjectChecklistItem): Promise<void> {
    if (!draftMode) {
      await projects.removeChecklistItem(item.id);
      return;
    }
    draftRelations = {
      ...draftRelations,
      checklist: draftRelations.checklist.filter((entry) => entry.id !== item.id),
    };
  }

  /**
   * Whether the panel still shows the task a write started for, so a write that settles after another task opened in
   * the panel leaves that task's drafts and error alone.
   */
  function stillShowing(targetId: string | null): boolean {
    return targetId !== null && detailTargetId === targetId;
  }

  /** Marks a save, archive, or restore as running for a task and returns the token that ends it. */
  function beginDetailSave(targetId: string): symbol {
    const token = Symbol("project task detail save");
    detailSave = { targetId, token };
    return token;
  }

  /** Ends the run the token names, unless a later run replaced it. */
  function endDetailSave(token: symbol): void {
    if (detailSave?.token === token) detailSave = null;
  }

  async function attachExistingTag(task: ProjectTask, tag: ProjectTag): Promise<void> {
    detailError = null;
    if (draftMode) {
      draftRelations = { ...draftRelations, tagIds: [...draftRelations.tagIds, tag.id] };
      tagDraft = "";
      return;
    }
    const shown = detailTargetId;
    try {
      await projects.linkTaskTag(task.id, tag.id);
      if (stillShowing(shown)) tagDraft = "";
    } catch (error) {
      if (stillShowing(shown)) detailError = userErrorMessage(error, t("projects.detail.tagSaveFailed"));
    }
  }

  async function submitTaskTag(task: ProjectTask): Promise<void> {
    const name = tagDraft.trim();
    if (!name) {
      detailError = t("projects.detail.tagNameRequired");
      return;
    }
    detailError = null;
    if (draftMode) {
      const existing = projects.tagsForProject(task.projectId)
        .find((tag) => tag.name.trim().toLowerCase() === name.toLowerCase());
      if (existing) {
        if (!draftRelations.tagIds.includes(existing.id)) {
          draftRelations = { ...draftRelations, tagIds: [...draftRelations.tagIds, existing.id] };
        }
      } else if (!projectTaskDraftHasTagName(draftRelations, [], name)) {
        draftRelations = { ...draftRelations, newTagNames: [...draftRelations.newTagNames, name] };
      }
      tagDraft = "";
      return;
    }
    const shown = detailTargetId;
    try {
      await projects.addAndLinkTaskTag(task, name);
      if (stillShowing(shown)) tagDraft = "";
    } catch (error) {
      if (stillShowing(shown)) detailError = userErrorMessage(error, t("projects.detail.tagSaveFailed"));
    }
  }

  async function detachTaskTag(task: ProjectTask, tag: ProjectTag): Promise<void> {
    detailError = null;
    if (draftMode) {
      draftRelations = removeProjectTaskDraftTag(draftRelations, tag.id);
      return;
    }
    const shown = detailTargetId;
    try {
      await projects.unlinkTaskTag(task.id, tag.id);
    } catch (error) {
      if (stillShowing(shown)) detailError = userErrorMessage(error, t("projects.detail.tagSaveFailed"));
    }
  }

  async function moveChecklistItemInDetail(item: ProjectChecklistItem, direction: -1 | 1): Promise<void> {
    detailError = null;
    if (draftMode) {
      draftRelations = {
        ...draftRelations,
        checklist: moveProjectTaskDraftEntry(draftRelations.checklist, item.id, direction),
      };
      return;
    }
    await projects.moveChecklistItem(item, direction);
  }

  async function moveSubtaskInDetail(task: ProjectTask, direction: -1 | 1): Promise<void> {
    detailError = null;
    if (draftMode) {
      draftRelations = {
        ...draftRelations,
        subtasks: moveProjectTaskDraftEntry(draftRelations.subtasks, task.id, direction),
      };
      return;
    }
    await projects.moveSubtask(task, direction);
  }

  async function promoteSubtaskFromDetail(task: ProjectTask): Promise<void> {
    detailError = null;
    if (draftMode) {
      draftRelations = { ...draftRelations, parentTaskId: null };
      return;
    }
    const shown = detailTargetId;
    try {
      await projects.promoteSubtask(task);
    } catch (error) {
      if (stillShowing(shown)) detailError = userErrorMessage(error, t("projects.detail.promoteFailed"));
    }
  }

  async function demoteTaskFromDetail(task: ProjectTask, parentTask: ProjectTask): Promise<void> {
    detailError = null;
    if (draftMode) {
      // Subtasks live in their parent's section.
      draftRelations = { ...draftRelations, parentTaskId: parentTask.id };
      detailSectionId = parentTask.sectionId;
      parentTaskSearch = "";
      return;
    }
    const shown = detailTargetId;
    try {
      await projects.demoteTaskToSubtask(task, parentTask);
      if (stillShowing(shown)) parentTaskSearch = "";
    } catch (error) {
      if (stillShowing(shown)) detailError = userErrorMessage(error, t("projects.detail.demoteFailed"));
    }
  }

  async function addBlockingDependency(blockingTask: ProjectTask, blockedTask: ProjectTask): Promise<void> {
    detailError = null;
    if (draftMode) {
      if (!draftRelations.blockedByTaskIds.includes(blockingTask.id)) {
        draftRelations = {
          ...draftRelations,
          blockedByTaskIds: [...draftRelations.blockedByTaskIds, blockingTask.id],
        };
      }
      dependencySearch = "";
      return;
    }
    const shown = detailTargetId;
    try {
      await projects.addTaskDependency(blockingTask.id, blockedTask.id);
      if (stillShowing(shown)) dependencySearch = "";
    } catch (error) {
      if (stillShowing(shown)) detailError = userErrorMessage(error, t("projects.detail.dependencySaveFailed"));
    }
  }

  async function removeDependency(dependencyId: string): Promise<void> {
    detailError = null;
    if (draftMode) {
      // Draft dependencies are identified by their blocking task.
      draftRelations = {
        ...draftRelations,
        blockedByTaskIds: draftRelations.blockedByTaskIds.filter((id) => id !== dependencyId),
      };
      return;
    }
    const shown = detailTargetId;
    try {
      await projects.removeTaskDependency(dependencyId);
    } catch (error) {
      if (stillShowing(shown)) detailError = userErrorMessage(error, t("projects.detail.dependencySaveFailed"));
    }
  }

  async function linkExistingEvent(task: ProjectTask, event: ProjectLinkableEvent): Promise<boolean> {
    detailError = null;
    if (draftMode) {
      if (!draftRelations.eventIds.includes(event.id)) {
        draftRelations = { ...draftRelations, eventIds: [...draftRelations.eventIds, event.id] };
      }
      return true;
    }
    const shown = detailTargetId;
    try {
      await projects.linkTaskEvent(task.id, event.id, "scheduled");
      return true;
    } catch (error) {
      if (stillShowing(shown)) detailError = userErrorMessage(error, t("projects.detail.eventLinkSaveFailed"));
      return false;
    }
  }

  async function unlinkExistingEvent(task: ProjectTask, event: ProjectLinkableEvent): Promise<void> {
    detailError = null;
    if (draftMode) {
      draftRelations = {
        ...draftRelations,
        eventIds: draftRelations.eventIds.filter((id) => id !== event.id),
      };
      return;
    }
    const shown = detailTargetId;
    try {
      await projects.unlinkTaskEvent(task.id, event.id);
    } catch (error) {
      if (stillShowing(shown)) detailError = userErrorMessage(error, t("projects.detail.eventLinkSaveFailed"));
    }
  }

  /** Opens the move dialog for `task`, importing it on the first move; a late import lands only on its own open. */
  async function openTaskMove(task: ProjectTask, retry = false): Promise<boolean> {
    const loading = beginLazyComponentLoad(taskMove?.load ?? null, TASK_MOVE_DIALOG_LOAD_KEY);
    const cached = retry ? null : taskMoveDialogLoader.read(TASK_MOVE_DIALOG_LOAD_KEY);
    if (cached) {
      taskMove = { task, load: resolveLazyComponentLoad(loading, TASK_MOVE_DIALOG_LOAD_KEY, loading.requestId, cached) };
      return true;
    }
    taskMove = { task, load: loading };
    try {
      const component = await taskMoveDialogLoader.load(TASK_MOVE_DIALOG_LOAD_KEY);
      if (taskMove?.task.id !== task.id) return false;
      taskMove = { task, load: resolveLazyComponentLoad(taskMove.load, TASK_MOVE_DIALOG_LOAD_KEY, loading.requestId, component) };
      return taskMove.load.status === "ready";
    } catch (error: unknown) {
      console.error("Load the task move dialog failed", error);
      if (taskMove?.task.id === task.id) {
        taskMove = { task, load: rejectLazyComponentLoad(taskMove.load, TASK_MOVE_DIALOG_LOAD_KEY, loading.requestId, error) };
      }
      return false;
    }
  }

  async function archiveTaskFromDetail(task: ProjectTask): Promise<void> {
    detailError = null;
    const token = beginDetailSave(task.id);
    try {
      await projects.archiveTasks([task]);
    } catch (error) {
      if (stillShowing(task.id)) detailError = userErrorMessage(error, t("projects.detail.archiveFailed"));
    } finally {
      endDetailSave(token);
    }
  }

  async function restoreTaskFromDetail(task: ProjectTask): Promise<void> {
    detailError = null;
    const token = beginDetailSave(task.id);
    onShowArchivedTasks();
    try {
      await projects.restoreTasks([task]);
    } catch (error) {
      if (stillShowing(task.id)) detailError = userErrorMessage(error, t("projects.detail.restoreFailed"));
    } finally {
      endDetailSave(token);
    }
  }

  function detailSaveErrorMessage(error: unknown): string {
    return userErrorMessage(error, t("projects.detail.saveFailed"));
  }

  async function createTaskFromDraft(
    projectId: string,
    initialDraft: ProjectTaskDetailDraft,
    patch: ProjectTaskUpdatePatch,
  ): Promise<void> {
    const customFieldValues = draftCustomFieldValues();
    if (!customFieldValues.ok) {
      detailError = customFieldValues.message;
      return;
    }
    const draft = currentDetailDraft();
    const relations = draftRelationsWithTitleDrafts();
    let created: ProjectTask | undefined;
    const errors: string[] = [];
    const token = beginDetailSave(draftTaskId);
    detailError = null;
    try {
      created = await projects.addTask(
        projectId,
        draft.title,
        draft.sectionId,
        draft.statusId,
        relations.parentTaskId ?? undefined,
      );
      if (created && projectTaskNewDetailDraftHasExtras(initialDraft, draft)) {
        await projects.updateTask(created, patch);
      }
    } catch (error) {
      if (!created) {
        detailError = userErrorMessage(error, t("projects.tasks.createFailed"));
        endDetailSave(token);
        return;
      }
      // The task exists, so keep the unsaved fields on it for a retry with Save changes.
      detailDraftTaskId = created.id;
      detailDraftUpdatedAt = created.updatedAt;
      errors.push(detailSaveErrorMessage(error));
    }
    if (!created) {
      endDetailSave(token);
      return;
    }
    const relationFailures = await applyProjectTaskDraftRelations({
      task: created,
      relations,
      customFieldValues: customFieldValues.values,
      writer: draftRelationWriter(),
    });
    endDetailSave(token);
    if (relationFailures.length > 0) {
      console.warn("[projects] draft relation writes failed", relationFailures);
      errors.push(t("projects.detail.draftRelationsFailed"));
    }
    if (errors.length > 0) {
      const message = errors.join(" ");
      detailError = message;
      // Loading the created task resets the form unless its unsaved fields were kept above.
      if (detailDraftTaskId !== created.id) createdTaskError = { taskId: created.id, message };
    }
    newTaskInitialDraft = null;
    onCreated?.(created);
  }

  /** Applies checklist titles edited in place but not yet confirmed. */
  function draftRelationsWithTitleDrafts(): ProjectTaskDraftRelations {
    return {
      ...draftRelations,
      checklist: draftRelations.checklist.map((item) => ({
        ...item,
        title: checklistTitleDrafts[item.id]?.trim() || item.title,
      })),
    };
  }

  function draftRelationWriter(): ProjectTaskDraftRelationWriter {
    return {
      addChecklistItem: async (taskId, title, completed) => {
        const item = await projects.addChecklistItem(taskId, title);
        if (item && completed) await projects.setChecklistItemCompleted(item, true);
      },
      addSubtask: async (parent, title, statusId) => {
        await projects.addTask(parent.projectId, title, parent.sectionId, statusId, parent.id);
      },
      linkTag: (taskId, tagId) => projects.linkTaskTag(taskId, tagId),
      addAndLinkTag: (task, name) => projects.addAndLinkTaskTag(task, name),
      addDependency: (blockingTaskId, blockedTaskId) =>
        projects.addTaskDependency(blockingTaskId, blockedTaskId),
      linkEvent: (taskId, eventId) => projects.linkTaskEvent(taskId, eventId, "scheduled"),
      saveCustomFieldValue: (value) => projects.saveCustomFieldValue(value),
    };
  }

  /** Saves the selected task, or creates the draft task; a submit while a save runs is ignored. */
  async function saveTaskDetail(): Promise<void> {
    if (detailSaving || !detailAccess.tasks) return;
    const patch = projectTaskDetailDraftPatch(currentDetailDraft());
    if (!patch.ok) {
      if (patch.reason === "title-required") {
        detailError = t("projects.detail.titleRequired");
      } else if (patch.reason === "invalid-estimate") {
        detailError = t("projects.detail.invalidEstimate");
      } else if (patch.reason === "invalid-date") {
        detailError = t("projects.detail.invalidDate");
      }
      return;
    }
    if (draftMode) {
      if (draftProjectId && newTaskInitialDraft) {
        await createTaskFromDraft(draftProjectId, newTaskInitialDraft, patch.patch);
      }
      return;
    }
    if (!selectedTask) return;
    const task = selectedTask;
    const token = beginDetailSave(task.id);
    detailError = null;
    try {
      await projects.updateTask(task, patch.patch);
      if (!stillShowing(task.id)) return;
      detailChangeReason = "";
      detailDraftUpdatedAt = selectedTask?.updatedAt ?? task.updatedAt;
    } catch (error) {
      if (stillShowing(task.id)) detailError = detailSaveErrorMessage(error);
    } finally {
      endDetailSave(token);
    }
  }
</script>

<svelte:window onkeydown={handleTaskDetailKeydown} />

{#if selectedTask || draftMode}
    <!-- svelte-ignore a11y_click_events_have_key_events -->
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
      class="surface-backdrop fixed inset-0 z-70 flex items-center justify-center p-3"
      style={androidSystemBackAvailable
        ? "padding: calc(var(--safe-area-top) + 0.75rem) calc(var(--safe-area-right) + 0.75rem) calc(var(--safe-area-bottom) + 0.75rem) calc(var(--safe-area-left) + 0.75rem)"
        : undefined}
      onclick={requestTaskDetailClose}
    >
    <div
      bind:this={detailDialog}
      class={cn(
        "task-detail-dialog",
        "surface-dialog flex max-h-full max-w-full min-h-0 flex-col overflow-hidden",
        layout === "fullscreen" && androidSystemBackAvailable && "h-full w-full",
        layout === "fullscreen" && !androidSystemBackAvailable && "h-[calc(100dvh-1rem)] w-[calc(100vw-1rem)]",
        layout === "sheet" && "h-[min(88dvh,48rem)] w-[calc(100vw-1rem)] max-w-6xl",
        layout === "modal" && "h-[min(92dvh,62rem)] w-[min(78rem,calc(100vw-2rem))]",
      )}
      data-floating-root
      role="dialog"
      data-mobile={androidSystemBackAvailable || undefined}
      aria-modal="true"
      aria-label={draftMode ? t("projects.detail.newTitle") : t("projects.detail.title")}
      tabindex="-1"
      onclick={(event) => event.stopPropagation()}
    >
      <ProjectTaskDetailHeader
        task={selectedTask ?? null}
        projectName={selectedProjectId ? projects.projectById(selectedProjectId)?.name ?? "" : ""}
        title={detailTitle}
        onTitleChange={(value) => { detailTitle = value; }}
        onClose={requestTaskDetailClose}
        editable={detailAccess.tasks}
      />

      <form class="flex min-h-0 flex-1 flex-col" onsubmit={(event) => { event.preventDefault(); void saveTaskDetail(); }}>
        <div class="relative min-h-0 flex-1">
          <div bind:this={detailScrollContainer} use:scrollEdgeFadeAction class="task-detail-scroll hide-scrollbar h-full overflow-y-auto overscroll-contain">
            {#key selectedTask?.id ?? "draft"}
              <div class="task-detail-workspace">
                <div class="task-detail-content">
                  {#if selectedTask}
                    <ProjectFieldConflict
                      projectId={selectedTask.projectId}
                      target="task"
                      id={selectedTask.id}
                      field="title"
                      onResolved={(text) => { detailTitle = text; }}
                    />
                    <ProjectFieldConflict
                      projectId={selectedTask.projectId}
                      target="task"
                      id={selectedTask.id}
                      field="description"
                      onResolved={(text) => { detailDescription = text; }}
                    />
                  {/if}
                  <fieldset class="contents" disabled={!detailAccess.tasks}>
                  <ProjectTaskDetailDescriptionSection
                    value={detailDescription}
                    onChange={(value) => { detailDescription = value; }}
                  />
                  </fieldset>

                  {#if sectionTask}
                  {@const selectedTaskHistory = historyForTask(sectionTask)}
                  {@const selectedTaskChecklist = checklistItemsForTask(sectionTask)}
                  {@const selectedTaskSubtasks = subtasksForTask(sectionTask)}
                  {@const selectedTaskBlockedBy = blockedByDependencies(sectionTask)}
                  {@const selectedTaskBlocks = blocksDependencies(sectionTask)}
                  {@const selectedTaskDependencyCandidates = dependencyCandidateTasks(sectionTask)}
                  {@const selectedTaskEventIds = eventIdsForTask(sectionTask)}
                  <fieldset class="contents" disabled={!detailAccess.tasks}>
                  <ProjectTaskDetailChecklistSection
                    task={sectionTask}
                    items={selectedTaskChecklist}
                    titleDrafts={checklistTitleDrafts}
                    draft={checklistDraft}
                    onTitleDraftChange={(itemId, value) => {
                      checklistTitleDrafts = {
                        ...checklistTitleDrafts,
                        [itemId]: value,
                      };
                    }}
                    onDraftChange={(value) => { checklistDraft = value; }}
                    onToggleCompleted={setChecklistItemCompleted}
                    onSaveItem={saveChecklistItem}
                    onMoveItem={moveChecklistItemInDetail}
                    onDeleteItem={deleteChecklistItem}
                    onSubmitItem={submitChecklistItem}
                  />
                  </fieldset>

                  <ProjectTaskDetailSubtasksSection
                    editable={detailAccess.tasks}
                    task={sectionTask}
                    subtasks={selectedTaskSubtasks}
                    theme={theme.current}
                    draft={subtaskDraft}
                    {statusForTask}
                    onDraftChange={(value) => { subtaskDraft = value; }}
                    onSubmitSubtask={submitSubtask}
                    onToggleComplete={toggleSubtaskComplete}
                    onOpenTask={openTaskDetail}
                    onPromoteSubtask={promoteSubtaskFromDetail}
                    onMoveSubtask={moveSubtaskInDetail}
                    onRemoveSubtask={draftMode ? removeDraftSubtask : undefined}
                  />

                  <fieldset class="contents" disabled={!detailAccess.tasks}>
                  <ProjectTaskDetailDependenciesSection
                    task={sectionTask}
                    blockedByDependencies={selectedTaskBlockedBy}
                    blocksDependencies={selectedTaskBlocks}
                    dependencyCandidates={selectedTaskDependencyCandidates}
                    dependencySearch={dependencySearch}
                    {taskById}
                    onDependencySearchChange={(value) => { dependencySearch = value; }}
                    onAddBlockingDependency={addBlockingDependency}
                    onRemoveDependency={removeDependency}
                  />
                  </fieldset>

                  <ProjectTaskDetailScheduledBlocksController
                    task={sectionTask}
                    taskEventIds={selectedTaskEventIds}
                    {allProjectEvents}
                    {todayDate}
                    {searchLinkableEvents}
                    onLinkEvent={linkExistingEvent}
                    onUnlinkEvent={unlinkExistingEvent}
                  />

                  <ProjectTaskDetailHistorySection projectId={sectionTask.projectId} events={selectedTaskHistory} />
                  {/if}

                </div>
                <aside class="task-detail-properties" aria-label={t("projects.detail.properties")}>
                  <h2 class="text-[0.866667rem] font-semibold">{t("projects.detail.properties")}</h2>
                  <fieldset class="contents" disabled={!detailAccess.tasks}>
                  <ProjectTaskDetailPropertiesSection
                    projectId={selectedProjectId}
                    taskId={selectedTask?.id ?? null}
                    archived={Boolean(selectedTask?.archivedAt)}
                    {statuses}
                    {sections}
                    {priorities}
                    theme={theme.current}
                    statusId={detailStatusId}
                    sectionId={detailSectionId}
                    priority={detailPriority}
                    taskType={detailTaskType}
                    onStatusChange={(value) => { detailStatusId = value; }}
                    onSectionChange={(value) => { detailSectionId = value; }}
                    onPriorityChange={(value) => { detailPriority = value; }}
                    onTaskTypeChange={(value) => { detailTaskType = value; }}
                  />

                  <ProjectTaskDetailPlanningSection
                    milestone={detailMilestone}
                    onMilestoneChange={(value) => { detailMilestone = value; }}
                    estimateMinutes={detailEstimateMinutes}
                    startDate={detailStartDate}
                    startTime={detailStartTime}
                    dueDate={detailDueDate}
                    dueTime={detailDueTime}
                    targetEndDate={detailTargetEndDate}
                    blockerReason={detailBlockerReason}
                    changeReason={detailChangeReason}
                    {todayDate}
                    startPickerOpen={datePickerTarget === "start"}
                    duePickerOpen={datePickerTarget === "due"}
                    targetPickerOpen={datePickerTarget === "target"}
                    onEstimateMinutesChange={(value) => { detailEstimateMinutes = value; }}
                    onBlockerReasonChange={(value) => { detailBlockerReason = value; }}
                    onChangeReasonChange={(value) => { detailChangeReason = value; }}
                    onToggleStartPicker={() => toggleDetailDatePicker("start")}
                    onToggleDuePicker={() => toggleDetailDatePicker("due")}
                    onToggleTargetPicker={() => toggleDetailDatePicker("target")}
                    onClearStartDate={() => clearDetailDate("start")}
                    onClearDueDate={() => clearDetailDate("due")}
                    onClearTargetEndDate={() => clearDetailDate("target")}
                    onSelectDate={selectDetailDate}
                    startReminderMinutes={detailStartReminderMinutes}
                    dueReminderMinutes={detailDueReminderMinutes}
                    onStartTimeChange={changeDetailStartTime}
                    onDueTimeChange={changeDetailDueTime}
                    onStartReminderChange={(minutes) => { detailStartReminderMinutes = minutes; }}
                    onDueReminderChange={(minutes) => { detailDueReminderMinutes = minutes; }}
                    onCancelDatePicker={() => { datePickerTarget = null; }}
                    remindersAvailable={detailAccess.reminders}
                  />

                  {#if sectionTask}
                  {@const selectedTaskTags = tagsForTask(sectionTask)}
                  {@const selectedTaskTagCandidates = tagCandidateTags(sectionTask)}
                  {@const selectedTaskParent = sectionTask.parentTaskId ? taskById(sectionTask.parentTaskId) : undefined}
                  <ProjectTaskDetailParentSection
                    task={sectionTask}
                    parentTask={selectedTaskParent}
                    parentCandidates={parentTaskCandidateTasks(sectionTask)}
                    parentSearch={parentTaskSearch}
                    hasSubtasks={taskHasAnySubtasks(sectionTask)}
                    onParentSearchChange={(value) => { parentTaskSearch = value; }}
                    onPromoteSubtask={promoteSubtaskFromDetail}
                    onDemoteTask={demoteTaskFromDetail}
                  />

                  <ProjectTaskDetailTagsSection
                    task={sectionTask}
                    tags={selectedTaskTags}
                    candidates={selectedTaskTagCandidates}
                    draft={tagDraft}
                    canCreate={canCreateTag(sectionTask)}
                    theme={theme.current}
                    onDraftChange={(value) => { tagDraft = value; }}
                    onAttachTag={attachExistingTag}
                    onSubmitTag={submitTaskTag}
                    onDetachTag={detachTaskTag}
                  />

                  {#if projectCustomFields.length > 0}
                    <ProjectTaskDetailCustomFieldsSection
                      task={sectionTask}
                      draft={draftMode}
                      fields={projectCustomFields}
                      textDrafts={customFieldTextDrafts}
                      numberDrafts={customFieldNumberDrafts}
                      dateDrafts={customFieldDateDrafts}
                      checkboxDrafts={customFieldCheckboxDrafts}
                      selectDrafts={customFieldSelectDrafts}
                      multiDrafts={customFieldMultiDrafts}
                      datePickerTarget={customFieldDatePickerTarget}
                      {todayDate}
                      {customFieldOptions}
                      {customFieldValueDirty}
                      onTextDraftChange={(fieldId, value) => {
                        customFieldTextDrafts = {
                          ...customFieldTextDrafts,
                          [fieldId]: value,
                        };
                      }}
                      onNumberDraftChange={(fieldId, value) => {
                        customFieldNumberDrafts = {
                          ...customFieldNumberDrafts,
                          [fieldId]: value,
                        };
                      }}
                      onCheckboxDraftChange={(fieldId, value) => {
                        customFieldCheckboxDrafts = {
                          ...customFieldCheckboxDrafts,
                          [fieldId]: value,
                        };
                      }}
                      onSelectDraftChange={(fieldId, value) => {
                        customFieldSelectDrafts = {
                          ...customFieldSelectDrafts,
                          [fieldId]: value,
                        };
                      }}
                      onToggleMultiOption={toggleCustomFieldMultiOption}
                      onSaveField={saveTaskCustomField}
                      onToggleDatePicker={(fieldId) => {
                        customFieldDatePickerTarget = customFieldDatePickerTarget === fieldId ? null : fieldId;
                        datePickerTarget = null;
                      }}
                      onClearDate={clearCustomFieldDate}
                      onSelectDate={selectCustomFieldDate}
                      onCancelDatePicker={() => { customFieldDatePickerTarget = null; }}
                    />
                  {/if}
                  {/if}
                  </fieldset>
                </aside>
              </div>
            {/key}
          </div>
          <CalendarScrollbar
            scrollContainer={detailScrollContainer}
            stickyTop={8}
            stickyBottom={8}
            wheelPassthrough
          />
        </div>

        {#if detailError}
          <Notice class="shrink-0 border-t border-border px-5 py-2 text-[0.8rem]" message={detailError} />
        {/if}

        {#if detailAccess.tasks}
          <ProjectTaskDetailFooter
            task={selectedTask ?? null}
            saving={detailSaving}
            dirty={detailCanSubmit}
            onArchive={archiveTaskFromDetail}
            onRestore={restoreTaskFromDetail}
            onMove={selectedTask && !selectedTask.parentTaskId ? (task) => { void openTaskMove(task); } : undefined}
          />
        {/if}
      </form>
    </div>
    </div>
    {#if taskMove?.load.status === "ready"}
      {@const ProjectTaskMoveDialog = taskMove.load.component}
      <ProjectTaskMoveDialog task={taskMove.task} onClose={() => { taskMove = null; }} />
    {:else if taskMove?.load.status === "failed"}
      {@const failedMove = taskMove}
      <div class="pointer-events-none fixed inset-x-0 bottom-4 z-90 flex justify-center px-3">
        <Notice
          class="pointer-events-auto surface-floating w-[min(32rem,100%)] px-3 py-2.5"
          message={t("common.viewLoadFailed", t("projects.move.title"))}
          copy={false}
          onRetry={() => openTaskMove(failedMove.task, true)}
          onDismiss={() => { taskMove = null; }}
        />
      </div>
    {:else if taskMove?.load.status === "loading"}
      <span class="sr-only" aria-busy="true">{t("common.loading")}</span>
    {/if}
    {#if discardCloseConfirmOpen}
      <ConfirmDialog
        title={draftMode ? t("projects.detail.discardDraftTitle") : t("calendar.view.discardUnsavedTitle")}
        message={draftMode ? t("projects.detail.discardDraftMessage") : t("calendar.view.changesLost")}
        confirmLabel={t("calendar.view.discard")}
        cancelLabel={t("common.cancel")}
        onConfirm={confirmDiscardTaskDetail}
        onCancel={cancelDiscardTaskDetail}
      />
    {/if}
{/if}

<style>
  .task-detail-scroll {
    container: task-detail / inline-size;
  }

  .task-detail-workspace {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(20rem, 0.65fr);
    min-height: 100%;
    align-items: start;
  }

  .task-detail-content {
    display: grid;
    min-width: 0;
    align-content: start;
    gap: 1.75rem;
    padding: 1.5rem 2rem 2rem;
  }

  .task-detail-properties {
    display: grid;
    min-width: 0;
    align-content: start;
    gap: 1rem;
    align-self: stretch;
    padding: 1.5rem;
    border-left: 1px solid var(--border);
    background: color-mix(in oklab, var(--muted) 20%, var(--card));
  }

  .task-detail-dialog :global(.task-property-row) {
    display: grid;
    grid-template-columns: minmax(6.5rem, 0.85fr) minmax(0, 1.15fr);
    gap: 0.75rem;
    align-items: center;
    min-height: 2rem;
    font-size: calc(0.8rem * var(--type-scale, 1));
    color: var(--muted-foreground);
  }

  .task-detail-dialog :global(:is(input, textarea, button, select):focus) {
    outline: none !important;
    box-shadow: none !important;
  }

  .task-detail-dialog :global(button:focus-visible) {
    background-color: var(--accent);
  }

  .task-detail-dialog :global(button:focus-visible) {
    color: var(--accent-foreground);
  }

  .task-detail-content :global(.task-detail-section + .task-detail-section) {
    border-top: 1px solid color-mix(in oklab, var(--border) 65%, transparent);
    padding-top: 1.25rem;
  }

  @container task-detail (max-width: 54rem) {
    .task-detail-workspace {
      grid-template-columns: minmax(0, 1fr);
    }
    .task-detail-content {
      display: contents;
    }
    .task-detail-workspace {
      gap: 1.5rem;
      padding: 1.25rem;
    }
    .task-detail-properties {
      grid-row: 2;
      border-left: 0;
      border-bottom: 1px solid var(--border);
    }
  }

  .task-detail-dialog[data-mobile="true"] :global(button),
  .task-detail-dialog[data-mobile="true"] :global(input:not([type="checkbox"])),
  .task-detail-dialog[data-mobile="true"] :global(select),
  .task-detail-dialog[data-mobile="true"] :global(textarea) {
    min-height: 3rem;
  }
</style>
