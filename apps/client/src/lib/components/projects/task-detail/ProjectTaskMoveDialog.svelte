<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import type { ScopeMember } from "$lib/api/collaboration";
  import { copyProjectTask } from "$lib/api/project-task-copy";
  import { isAgentParticipantId } from "$lib/chat/agents/agent-participant-id";
  import Notice from "$lib/components/ui/Notice.svelte";
  import Select from "$lib/components/ui/Select.svelte";
  import { formatList } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { userErrorMessage } from "$lib/i18n/user-errors";
  import { activateModalFocus, activateModalKeyboardLayer, trapModalTabKey } from "$lib/modal-focus";
  import { BUILD_PLATFORM_PROFILE, platformHasCapability } from "$lib/platform";
  import { assigneePeople } from "$lib/projects/assignees";
  import { projectEditAccess } from "$lib/projects/edit-access";
  import {
    CLOSED_TASK_MOVE,
    predictedDroppedPeople,
    taskMoveAudience,
    taskMoveDestinations,
    taskMovePeople,
    transitionTaskMove,
    type TaskMoveEvent,
    type TaskMoveState,
  } from "$lib/projects/task-move";
  import type { ProjectTask } from "$lib/projects/types";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { getProjectPeople } from "$lib/stores/project-people.svelte";
  import { useProjects } from "$lib/stores/projects.svelte";

  /**
   * Moves a top-level task into another project: it names who gains and loses the task and what stays behind, copies the
   * task there, and archives the original once the copy commits, with a retry of the archive alone when that fails.
   */
  let { task, onClose }: { task: ProjectTask; onClose: () => void } = $props();

  const localization = getLocalization();
  const { t } = localization;
  const projects = useProjects();
  const projectPeople = getProjectPeople();
  /** The move keeps the task and project it opened for, so a later selection change cannot retarget it mid-flight. */
  const target = untrack(() => ({ taskId: task.id, sourceProjectId: task.projectId }));
  const sourceProjectId = target.sourceProjectId;

  let move = $state<TaskMoveState>(transitionTaskMove(CLOSED_TASK_MOVE, { type: "open", target }));
  let nextToken = 0;
  let dialog = $state<HTMLDivElement | null>(null);

  const destinations = $derived(taskMoveDestinations(
    projects.projects,
    sourceProjectId,
    (projectId) => projectEditAccess(projectPeople.read(projectId)).tasks,
  ));
  const destinationId = $derived(move.phase === "closed" ? null : move.destinationProjectId);
  const busy = $derived(move.phase === "copying" || move.phase === "archiving");
  const people = $derived(destinationId === null ? null : taskMovePeople(projectPeople.read(sourceProjectId), projectPeople.read(destinationId)));
  const ownPersonId = $derived.by(() => {
    const own = projectPeople.ownPerson();
    return own.phase === "ready" ? (own.person?.personId ?? null) : null;
  });
  const audience = $derived(people?.phase === "ready" && people.source !== null && people.destination !== null
    ? taskMoveAudience(people.source, people.destination, ownPersonId)
    : null);
  const destinationAcceptsTasks = $derived(destinationId !== null && projectEditAccess(projectPeople.read(destinationId)).tasks);
  const predictedDropped = $derived.by(() => {
    const none: { assignees: string[]; reviewers: string[] } = { assignees: [], reviewers: [] };
    if (destinationId === null) return none;
    const assignable = assigneePeople(projectPeople.read(destinationId), projectPeople.ownPerson(), projectPeople.agents(destinationId));
    if (assignable.phase !== "ready") return none;
    const copied = [target.taskId, ...projects.tasks
      .filter((candidate) => candidate.parentTaskId === target.taskId && !candidate.archivedAt)
      .map((candidate) => candidate.id)];
    const assignableIds = [
      ...assignable.candidates.people.map((person) => person.personId),
      ...assignable.candidates.agents.filter((agent) => agent.assignable).map((agent) => agent.participantId),
    ];
    const assignees = copied.flatMap((taskId) => projects.taskPeopleForTask(taskId, "assignee").map((row) => row.participantId));
    const reviewers = copied.flatMap((taskId) => projects.taskPeopleForTask(taskId, "reviewer").map((row) => row.participantId));
    return {
      assignees: predictedDroppedPeople(assignees, assignableIds),
      reviewers: predictedDroppedPeople(reviewers, assignableIds),
    };
  });
  const dropped = $derived(move.phase === "archiving" || move.phase === "archiveFailed" || move.phase === "done"
    ? { assignees: move.copy.droppedAssignees, reviewers: move.copy.droppedReviewers }
    : predictedDropped);
  const dropPredicted = $derived(move.phase === "choosing" || move.phase === "copying");
  const canConfirm = $derived(move.phase === "choosing" && destinationId !== null && people?.phase === "ready" && destinationAcceptsTasks);

  $effect(() => {
    projectPeople.ensureAgents(sourceProjectId);
    if (destinationId !== null) projectPeople.ensureAgents(destinationId);
  });

  function apply(event: TaskMoveEvent): void {
    move = transitionTaskMove(move, event);
    if (move.phase === "closed" || move.phase === "done") onClose();
  }

  function personName(personId: string): string {
    const label = projectPeople.labels(destinationId ?? sourceProjectId)(personId) ?? projectPeople.labels(sourceProjectId)(personId);
    if (label?.isSelf && label.name === null) return t("collaboration.share.you");
    if (label?.name) return label.name;
    return isAgentParticipantId(personId) ? t("projects.assignees.removedAgent") : t("collaboration.share.unknownPerson");
  }

  function memberNames(members: readonly ScopeMember[]): string {
    return formatList(localization.locale, members.map((member) => member.name ?? personName(member.personId)));
  }

  async function archiveOriginal(token: number): Promise<void> {
    const original = projects.tasks.find((candidate) => candidate.id === target.taskId) ?? task;
    try {
      await projects.archiveTasks([original]);
      apply({ type: "archived", token });
    } catch (error) {
      apply({ type: "archiveFailed", token, error: userErrorMessage(error, t("projects.move.archiveFailed")) });
    }
  }

  async function confirm(): Promise<void> {
    if (!canConfirm || destinationId === null) return;
    const token = ++nextToken;
    apply({ type: "confirm", token });
    if (move.phase !== "copying") return;
    const projectIds = [sourceProjectId, destinationId];
    try {
      const copy = await copyProjectTask({ taskId: target.taskId, projectId: destinationId });
      apply({ type: "copied", token, copy });
    } catch (error) {
      apply({ type: "copyFailed", token, error: userErrorMessage(error, t("projects.move.copyFailed")) });
      return;
    }
    // The copy has committed, so a failed reload must not read as a failed copy, which a retry would copy again.
    try {
      await projects.reloadChangedProjects(projectIds);
    } catch (error) {
      console.error("Reload the projects after a task copy failed", error);
    }
    await archiveOriginal(token);
  }

  function retryArchive(): Promise<void> {
    const token = ++nextToken;
    apply({ type: "retryArchive", token });
    return archiveOriginal(token);
  }

  function retryPeople(): Promise<boolean> {
    const reloads = [projectPeople.reload(sourceProjectId)];
    if (destinationId !== null) reloads.push(projectPeople.reload(destinationId));
    return Promise.all(reloads).then((answers) => answers.every(Boolean));
  }

  function close(): void {
    apply({ type: "close" });
  }

  function handleKeydown(event: KeyboardEvent): void {
    if (event.key === "Tab" && dialog) trapModalTabKey(dialog, event);
    if (event.key === "Escape") {
      event.preventDefault();
      close();
    }
    event.stopPropagation();
  }

  const mobileBackStack = getMobileBackStack();

  onMount(() => {
    const deactivateBack = platformHasCapability(BUILD_PLATFORM_PROFILE, "system.android-back")
      ? mobileBackStack.activate({ handle: close })
      : () => undefined;
    const deactivateKeyboard = activateModalKeyboardLayer(handleKeydown);
    let deactivateFocus = (): void => undefined;
    void tick().then(() => {
      if (dialog) deactivateFocus = activateModalFocus(dialog, null);
    });
    return () => {
      deactivateBack();
      deactivateKeyboard();
      deactivateFocus();
    };
  });
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="fixed z-90 flex items-center justify-center" style="left: var(--visual-viewport-offset-left); top: var(--visual-viewport-offset-top); width: var(--visual-viewport-width); height: var(--visual-viewport-height); padding: calc(var(--safe-area-top) + 1rem) calc(var(--safe-area-right) + 1rem) calc(var(--safe-area-bottom) + 1rem) calc(var(--safe-area-left) + 1rem);" onclick={close}>
  <div class="surface-backdrop absolute inset-0"></div>
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <div bind:this={dialog} role="dialog" aria-modal="true" aria-label={t("projects.move.title")} tabindex="-1" data-floating-root class="surface-dialog relative z-10 flex max-h-full w-full max-w-md flex-col gap-4 overflow-y-auto px-5 py-5 outline-none sm:px-8" style="--foreground: var(--card-foreground);" onclick={(event) => event.stopPropagation()} onkeydown={handleKeydown}>
    <h2 class="text-[1rem] font-semibold text-foreground">{t("projects.move.title")}</h2>

    {#if destinations.length === 0}
      <p class="text-[0.866667rem] text-muted-foreground">{t("projects.move.noDestinations")}</p>
    {:else}
      <Select
        label={t("projects.move.destination")}
        value={destinationId ?? ""}
        triggerLabel={destinationId === null ? t("projects.move.chooseDestination") : undefined}
        options={destinations.map((project) => ({ value: project.id, label: project.name }))}
        disabled={busy || move.phase === "archiveFailed"}
        onChange={(value) => apply({ type: "choose", destinationProjectId: value })}
      />
    {/if}

    {#if destinationId !== null}
      <div class="flex flex-col gap-2 text-[0.866667rem] text-foreground" aria-live="polite">
        {#if people?.phase === "loading"}
          <p class="text-muted-foreground">{t("projects.move.loadingPeople")}</p>
        {:else if people?.phase === "failed"}
          <Notice message={t("projects.move.peopleFailed")} onRetry={retryPeople} retryLabel={t("common.retry")} />
        {:else if people?.phase === "ready"}
          {#if !destinationAcceptsTasks}
            <p>{t("projects.access.refusals.notPermitted")}</p>
          {/if}
          {#if audience !== null}
            {#if audience.gains.length > 0}
              <p>{t("projects.move.gains", memberNames(audience.gains))}</p>
            {/if}
            {#if audience.loses.length > 0}
              <p>{t("projects.move.loses", memberNames(audience.loses))}</p>
            {/if}
            {#if audience.gains.length === 0 && audience.loses.length === 0}
              <p>{t("projects.move.sameAudience")}</p>
            {/if}
          {/if}
          {#if dropped.assignees.length > 0}
            {@const names = formatList(localization.locale, dropped.assignees.map(personName))}
            <p>{dropPredicted ? t("projects.move.dropsAssignees", names) : t("projects.move.droppedAssignees", names)}</p>
          {/if}
          {#if dropped.reviewers.length > 0}
            {@const names = formatList(localization.locale, dropped.reviewers.map(personName))}
            <p>{dropPredicted ? t("projects.move.dropsReviewers", names) : t("projects.move.droppedReviewers", names)}</p>
          {/if}
          <p class="text-muted-foreground">{t("projects.move.leftBehind")}</p>
        {/if}
      </div>
    {/if}

    {#if move.phase === "choosing" && move.error !== null}
      <Notice message={move.error} />
    {:else if move.phase === "archiveFailed"}
      <Notice message={move.error} onRetry={retryArchive} retryLabel={t("projects.move.retryArchive")} />
    {/if}

    <div class="flex flex-wrap items-center justify-start gap-2">
      <button type="button" disabled={busy} onclick={close} class="min-h-12 rounded-md border border-border bg-card px-3.5 py-2 text-[0.866667rem] font-medium text-foreground transition-colors hover:bg-accent disabled:cursor-not-allowed">
        {move.phase === "archiveFailed" ? t("common.close") : t("common.cancel")}
      </button>
      {#if move.phase !== "archiveFailed"}
        <button type="button" disabled={!canConfirm} onclick={() => { void confirm(); }} class="min-h-12 rounded-md border border-border bg-primary px-3.5 py-2 text-[0.866667rem] font-medium text-primary-foreground transition-colors hover:bg-primary/90 disabled:cursor-not-allowed disabled:opacity-60">
          {busy ? t("projects.move.moving") : t("projects.move.confirm")}
        </button>
      {/if}
    </div>
  </div>
</div>
