<!--
  @component
  The people a task names, on a task detail row, a list cell, or a board card, through the shared people picker. It
  edits a built-in role (assignees or reviewers) or a person custom field, from the people with access to the task's
  project and the Chat agents it can use. A person field also names people outside the project by a typed name.
-->
<script lang="ts">
  import PeoplePicker from "$lib/components/people/PeoplePicker.svelte";
  import type { PeoplePickerText } from "$lib/components/people/people-picker";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import {
    applyPeopleEdit,
    assigneeFailureReason,
    assigneePeople,
    PERSON_FIELD_NAME_MAX_CHARS,
    personFieldMembers,
    personFieldOutsideNames,
    personFieldValueUpdate,
    type PeopleEdit,
    type PeopleTarget,
    type PersonHolder,
  } from "$lib/projects/assignees";
  import { getProjectPeople } from "$lib/stores/project-people.svelte";
  import { useProjects } from "$lib/stores/projects.svelte";

  let {
    projectId,
    taskId,
    target,
    appearance = "property",
    disabled = false,
  }: {
    projectId: string;
    /** Null for a task draft, which can take people once it exists. */
    taskId: string | null;
    /** The role or person field the picker names people for. */
    target: PeopleTarget;
    /** `property` is a task detail row, `cell` fills a list cell, and `card` sits on a board card. */
    appearance?: "property" | "cell" | "card";
    disabled?: boolean;
  } = $props();

  const { t } = getLocalization();
  const projects = useProjects();
  const people = getProjectPeople();

  $effect(() => {
    people.ensureAgents(projectId);
  });

  const peopleView = $derived(assigneePeople(people.read(projectId), people.ownPerson(), people.agents(projectId)));
  const text = $derived.by((): PeoplePickerText => {
    const shared = {
      loading: t("projects.assignees.loading"),
      readFailed: t("projects.assignees.readFailed"),
      identityFailed: t("projects.assignees.identityFailed"),
      agentsFailed: t("projects.assignees.agentsFailed"),
      outsidePeople: t("projects.customFields.outsidePeople"),
      outsidePerson: t("projects.customFields.outsidePerson"),
      addOutsidePerson: t("projects.customFields.addOutsidePerson"),
      removeOutsidePerson: (name: string) => t("projects.customFields.removeOutsidePerson", name),
    };
    if (target.kind === "field") {
      const fieldName = target.field.name;
      return {
        ...shared,
        label: fieldName,
        none: t("projects.customFields.personNone"),
        noneLabel: t("projects.customFields.personNoneLabel", fieldName),
        holders: (names) => t("projects.customFields.personHolders", fieldName, names),
        changeFailed: t("projects.customFields.valueSaveFailed"),
        notAllowed: t("projects.customFields.personNotAssignable"),
        loadingPeople: t("projects.customFields.personLoading", fieldName),
        peopleFailed: t("projects.customFields.personFailed", fieldName),
        noEditAccess: t("projects.customFields.personNoEditAccess"),
        noIdentity: t("projects.customFields.personNoIdentity"),
        saveFirst: t("projects.customFields.personSaveFirst"),
      };
    }
    return target.role === "assignee"
      ? {
          ...shared,
          label: t("projects.assignees.label"),
          none: t("projects.assignees.none"),
          noneLabel: t("projects.assignees.noneLabel"),
          holders: (names) => t("projects.assignees.assignedTo", names),
          changeFailed: t("projects.assignees.changeFailed"),
          notAllowed: t("projects.assignees.notAssignable"),
          loadingPeople: t("projects.assignees.loadingAssignees"),
          peopleFailed: t("projects.assignees.assigneesFailed"),
          noEditAccess: t("projects.assignees.noEditAccess"),
          noIdentity: t("projects.assignees.noIdentity"),
          saveFirst: t("projects.assignees.saveFirst"),
        }
      : {
          ...shared,
          label: t("projects.reviewers.label"),
          none: t("projects.reviewers.none"),
          noneLabel: t("projects.reviewers.noneLabel"),
          holders: (names) => t("projects.reviewers.reviewedBy", names),
          changeFailed: t("projects.reviewers.changeFailed"),
          notAllowed: t("projects.reviewers.notReviewable"),
          loadingPeople: t("projects.reviewers.loadingReviewers"),
          peopleFailed: t("projects.reviewers.reviewersFailed"),
          noEditAccess: t("projects.reviewers.noEditAccess"),
          noIdentity: t("projects.reviewers.noIdentity"),
          saveFirst: t("projects.reviewers.saveFirst"),
        };
  });
  const fieldEntries = $derived(
    target.kind === "field" && taskId !== null ? (projects.customFieldValueForTask(taskId, target.field.id)?.personEntries ?? []) : [],
  );
  const holders = $derived<PersonHolder[]>(
    taskId === null ? [] : target.kind === "role" ? projects.taskPeopleForTask(taskId, target.role) : personFieldMembers(fieldEntries),
  );
  const outsideNames = $derived(personFieldOutsideNames(fieldEntries));

  /** Saves one people change on task `task`; a person field reads its latest entries so concurrent edits are kept. */
  function writeEdit(task: string, edit: PeopleEdit): Promise<void> {
    if (target.kind === "field") {
      const current = projects.customFieldValueForTask(task, target.field.id)?.personEntries ?? [];
      return projects.saveCustomFieldValue(personFieldValueUpdate(task, target.field.id, applyPeopleEdit(current, edit)));
    }
    if (edit.kind === "outside") return Promise.resolve();
    const participantId = edit.kind === "member" ? edit.personId : edit.agentId;
    return edit.action === "assign"
      ? projects.addTaskPerson(task, target.role, participantId)
      : projects.removeTaskPerson(task, target.role, participantId);
  }
</script>

<PeoplePicker
  {peopleView}
  {holders}
  {outsideNames}
  allowOutside={target.kind === "field"}
  outsideMaxChars={PERSON_FIELD_NAME_MAX_CHARS}
  {text}
  recordKey={taskId}
  write={writeEdit}
  failureReason={assigneeFailureReason}
  onOpen={() => people.refreshAgents(projectId)}
  onRetryLoad={() => people.reload(projectId)}
  marker={target.kind === "role" ? target.role : "field"}
  {appearance}
  {disabled}
/>
