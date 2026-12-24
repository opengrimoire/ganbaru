<script lang="ts">
  import { Temporal } from "@js-temporal/polyfill";
  import { projectDefaultScheduleStart } from "$lib/projects/scheduling/schedule";
  import { getProjectSchedulingController } from "$lib/projects/scheduling/controller";
  import { localTimezone } from "$lib/stores/calendar/event-payloads";
  import { requireActiveVaultIdentity } from "$lib/vault/active-vault";
  import { PROJECT_MAX_DURATION_MINUTES, projectEffectiveDurationMinutes } from "$lib/projects/settings/duration";
  import type {
    Project,
    ProjectPriority,
    ProjectPriorityConfig,
    ProjectStatus,
    ProjectTask,
  } from "$lib/projects/types";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { LocalizedError, userErrorMessage } from "$lib/i18n/user-errors";
  import { getCalendar } from "$lib/stores/calendar.svelte";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { useProjects } from "$lib/stores/projects.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import ProjectBulkActionBar from "./ProjectBulkActionBar.svelte";
  import { getProjectEditAccessContext } from "./edit-access-context";

  let {
    selectedProject,
    priorities,
    selectedTasks,
    selectableTasks,
    selectedActiveTaskCount,
    selectedArchivedTaskCount,
    statuses,
    selectedTaskIds = $bindable<string[]>(),
    showArchivedTasks = $bindable<boolean>(),
    placement = "top",
  }: {
    selectedProject: Project;
    priorities: ProjectPriorityConfig[];
    selectedTasks: ProjectTask[];
    selectableTasks: ProjectTask[];
    selectedActiveTaskCount: number;
    selectedArchivedTaskCount: number;
    statuses: ProjectStatus[];
    selectedTaskIds: string[];
    showArchivedTasks: boolean;
    /** Where the toolbar floats: over the bottom of the header, or centered over the bottom of the view. Notices open toward the view. */
    placement?: "top" | "bottom";
  } = $props();

  const projects = useProjects();
  const editAccess = getProjectEditAccessContext();
  const calendar = getCalendar();
  const preferences = getPreferences();
  const scheduling = getProjectSchedulingController();
  const { t } = getLocalization();

  /** A bulk action error belongs to the project whose tasks the action targeted. */
  type ProjectBulkTaskError = { projectId: string; message: string };

  let bulkTaskActionPending = $state(false);
  let bulkTaskFailure = $state<ProjectBulkTaskError | null>(null);
  let bulkScheduleOpen = $state(false);
  let bulkScheduleDate = $state("");
  let bulkScheduleStartTime = $state("");
  let bulkScheduleDurationMinutes = $state(60);
  let scheduleRecovery = $state(scheduling.recoverable);

  const selectedSchedulableTasks = $derived(selectedTasks.filter((task) => !task.archivedAt));
  const bulkTaskError = $derived(
    bulkTaskFailure?.projectId === selectedProject.id ? bulkTaskFailure.message : null,
  );
  const sharedStatusId = $derived(sharedTaskValue((task) => task.statusId));
  const sharedPriority = $derived(sharedTaskValue((task) => task.priority));

  /** Read a value every selected task shares, or null when they differ. */
  function sharedTaskValue<T>(read: (task: ProjectTask) => T): T | null {
    const first = selectedTasks[0];
    if (!first) return null;
    const value = read(first);
    return selectedTasks.every((task) => read(task) === value) ? value : null;
  }

  function selectFilteredTasks(): void {
    const nextIds = new Set(selectedTaskIds);
    for (const task of selectableTasks) {
      nextIds.add(task.id);
    }
    selectedTaskIds = Array.from(nextIds);
  }

  /** Record an error for the project an action targeted, so it never shows in another project. */
  function setBulkTaskError(projectId: string, message: string): void {
    bulkTaskFailure = { projectId, message };
  }

  function clearBulkTaskError(): void {
    bulkTaskFailure = null;
  }

  function clearTaskSelection(): void {
    selectedTaskIds = [];
    clearBulkTaskError();
    bulkScheduleOpen = false;
  }

  /** Whether the user still shows the project an action started in. */
  function stillShowingProject(projectId: string): boolean {
    return selectedProject.id === projectId;
  }

  async function runBulkTaskAction(action: () => Promise<void>): Promise<void> {
    if (selectedTasks.length === 0) return;
    const projectId = selectedProject.id;
    bulkTaskActionPending = true;
    clearBulkTaskError();
    try {
      await action();
      if (stillShowingProject(projectId)) selectedTaskIds = [];
    } catch (error) {
      setBulkTaskError(projectId, userErrorMessage(error, t("projects.bulk.actionFailed")));
    } finally {
      bulkTaskActionPending = false;
    }
  }

  async function bulkSetSelectedStatus(status: ProjectStatus): Promise<void> {
    await runBulkTaskAction(() => projects.setTasksStatus(selectedTasks, status.id));
  }

  async function bulkSetSelectedPriority(priority: ProjectPriority): Promise<void> {
    await runBulkTaskAction(() => projects.setTasksPriority(selectedTasks, priority));
  }

  async function bulkArchiveSelectedTasks(): Promise<void> {
    await runBulkTaskAction(() => projects.archiveTasks(selectedTasks));
  }

  async function bulkRestoreSelectedTasks(): Promise<void> {
    showArchivedTasks = true;
    await runBulkTaskAction(() => projects.restoreTasks(selectedTasks));
  }

  function openBulkScheduleForm(): void {
    const start = projectDefaultScheduleStart();
    bulkScheduleOpen = true;
    bulkScheduleDate = start.date;
    bulkScheduleStartTime = start.time;
    bulkScheduleDurationMinutes = projectEffectiveDurationMinutes(selectedProject.defaultEventDurationMinutes);
    clearBulkTaskError();
  }

  function closeBulkScheduleForm(): void {
    bulkScheduleOpen = false;
    clearBulkTaskError();
  }

  /**
   * Reconcile both projections before acknowledging an accepted scheduling receipt. The selection and the Calendar
   * view change only when the user still shows the project the batch started in.
   */
  async function refreshScheduledTasks(vaultId: string, commandId: string, projectId: string): Promise<void> {
    if (requireActiveVaultIdentity() !== vaultId) throw new Error("Scheduling vault changed before refresh");
    calendar.acceptNativeEdit();
    await projects.load();
    if (projects.loadError) throw new Error(projects.loadError);
    if (requireActiveVaultIdentity() !== vaultId) throw new Error("Scheduling vault changed during refresh");
    await calendar.refreshCurrentWindow();
    if (requireActiveVaultIdentity() !== vaultId) throw new Error("Scheduling vault changed during refresh");
    scheduling.acknowledge(commandId);
    scheduleRecovery = false;
    if (!stillShowingProject(projectId)) return;
    clearTaskSelection();
    projects.activeView = "calendar";
  }

  /** Resolve the retained batch even after its original selection or view disappeared. */
  async function retryScheduledTasks(): Promise<void> {
    if (bulkTaskActionPending) return;
    const projectId = selectedProject.id;
    bulkTaskActionPending = true;
    clearBulkTaskError();
    try {
      const vaultId = requireActiveVaultIdentity();
      const receipt = await scheduling.retry();
      await refreshScheduledTasks(vaultId, receipt.commandId, projectId);
    } catch (error) {
      setBulkTaskError(projectId, userErrorMessage(error, t("projects.bulk.actionFailed")));
      throw error;
    } finally {
      scheduleRecovery = scheduling.recoverable;
      bulkTaskActionPending = false;
    }
  }

  /** Submit semantic selection and authored timing through the shared native owner. */
  async function bulkScheduleSelectedTasks(): Promise<void> {
    const duration = Math.round(Number(bulkScheduleDurationMinutes));
    if (selectedSchedulableTasks.length === 0 || !Number.isSafeInteger(duration) || duration <= 0
      || duration > PROJECT_MAX_DURATION_MINUTES || !bulkScheduleDate || !bulkScheduleStartTime) {
      setBulkTaskError(selectedProject.id, t("projects.schedule.invalid"));
      return;
    }
    if (bulkTaskActionPending || scheduling.recoverable) return;
    let start: Temporal.PlainDateTime;
    try {
      start = Temporal.PlainDateTime.from(`${bulkScheduleDate}T${bulkScheduleStartTime}`);
    } catch {
      setBulkTaskError(selectedProject.id, t("projects.schedule.invalid"));
      return;
    }

    const projectId = selectedProject.id;
    bulkTaskActionPending = true;
    clearBulkTaskError();
    try {
      const vaultId = requireActiveVaultIdentity();
      const timezone = localTimezone();
      const receipt = await scheduling.schedule({
        kind: "schedule_tasks", projectId,
        tasks: selectedSchedulableTasks.map((task) => {
          if (task.revision === undefined) throw new LocalizedError(t("projects.bulk.refreshSelection"));
          return { id: task.id, revision: task.revision };
        }),
        startTime: start.toString(), timezone, durationMinutes: duration,
        globalIdleTimeoutMinutes: preferences.focusIdlePauseOnEventCreate ? preferences.focusIdleThresholdMinutes : null,
      }, { windowStartDate: bulkScheduleDate, windowEndDate: bulkScheduleDate, renderZone: timezone, includeTotalEventCount: false });
      await refreshScheduledTasks(vaultId, receipt.commandId, projectId);
    } catch (error) {
      setBulkTaskError(projectId, userErrorMessage(error, t("projects.bulk.actionFailed")));
    } finally {
      bulkTaskActionPending = false;
      scheduleRecovery = scheduling.recoverable;
    }
  }
</script>

{#if selectedTasks.length > 0}
  <ProjectBulkActionBar
    selectedTaskCount={selectedTasks.length}
    selectableTaskCount={selectableTasks.length}
    {selectedActiveTaskCount}
    {selectedArchivedTaskCount}
    editable={editAccess.of(selectedProject.id).tasks}
    bulkSchedulableCount={selectedSchedulableTasks.length}
    bulkTaskActionPending={bulkTaskActionPending || scheduleRecovery}
    {bulkScheduleDate}
    {bulkScheduleStartTime}
    {bulkScheduleDurationMinutes}
    bulkTaskError={bulkScheduleOpen ? bulkTaskError : null}
    {statuses}
    {priorities}
    {sharedStatusId}
    {sharedPriority}
    onSelectFiltered={selectFilteredTasks}
    onSetStatus={(status) => { void bulkSetSelectedStatus(status); }}
    onScheduleOpenChange={(open) => {
      if (open) openBulkScheduleForm();
      else closeBulkScheduleForm();
    }}
    onSetPriority={(priority) => { void bulkSetSelectedPriority(priority); }}
    onArchive={() => { void bulkArchiveSelectedTasks(); }}
    onRestore={() => { void bulkRestoreSelectedTasks(); }}
    onClear={clearTaskSelection}
    onBulkScheduleDateChange={(value) => {
      bulkScheduleDate = value;
    }}
    onBulkScheduleStartTimeChange={(value) => {
      bulkScheduleStartTime = value;
    }}
    onBulkScheduleDurationMinutesChange={(value) => {
      if (Number.isFinite(value)) bulkScheduleDurationMinutes = value;
    }}
    onBulkScheduleSubmit={() => { void bulkScheduleSelectedTasks(); }}
  />
{/if}

<!-- Notices float on the view side of the toolbar so the toolbar stays one row tall. -->
{#if scheduleRecovery || (bulkTaskError && !bulkScheduleOpen)}
  <div class={placement === "top"
    ? "absolute top-full left-0 mt-3 flex max-w-full flex-col items-start gap-1"
    : "absolute inset-x-0 bottom-full mb-3 flex flex-col items-center gap-1"}>
    {#if scheduleRecovery}
      <Notice
        class="surface-floating px-2.5 py-1.5"
        message={bulkTaskError ?? t("projects.bulk.scheduleUnfinished")}
        tone={bulkTaskError ? "neutral" : "warning"}
        role={bulkTaskError ? "alert" : "status"}
        copy={bulkTaskError ?? false}
        onRetry={retryScheduledTasks}
      />
    {:else if bulkTaskError}
      <Notice class="surface-floating px-2.5 py-1.5" message={bulkTaskError} />
    {/if}
  </div>
{/if}
