import { getEventColor } from "$lib/calendar/utils";
import type { EventColor } from "$lib/calendar/types";
import {
  blendHex,
  contrastRatio,
  pickReadableForeground,
  relativeLuminance,
} from "$lib/color/math";
import { isAgentParticipantId } from "$lib/chat/agents/agent-participant-id";
import { isPersonId } from "$lib/contacts/person-id";
import type { Translate } from "$lib/i18n/translator.svelte";
import { resolveAppTokens, type Theme } from "$lib/themes";
import type {
  ProjectCustomFieldType,
  ProjectLifecycleStatus,
  ProjectPriority,
  ProjectPriorityConfig,
  ProjectStatus,
  ProjectTask,
  ProjectTaskChangeEvent,
  ProjectTaskType,
} from "./types";
import type { PersonLabel } from "./assignees";

export function projectPriorityLabel(priority: ProjectPriority, t: Translate): string {
  if (priority === "low") return t("projects.priority.low");
  if (priority === "high") return t("projects.priority.high");
  if (priority === "urgent") return t("projects.priority.urgent");
  return t("projects.priority.normal");
}

export function projectPriorityById(
  priorities: readonly ProjectPriorityConfig[],
  priorityId: ProjectPriority,
): ProjectPriorityConfig | undefined {
  return priorities.find((priority) => priority.id === priorityId);
}

export function projectPriorityDisplayLabel(
  priorityId: ProjectPriority,
  priorities: readonly ProjectPriorityConfig[],
  t: Translate,
): string {
  return projectPriorityById(priorities, priorityId)?.name ?? projectPriorityLabel(priorityId, t);
}

export function projectPriorityDisplayColor(
  priorityId: ProjectPriority,
  priorities: readonly ProjectPriorityConfig[],
): EventColor {
  const priority = projectPriorityById(priorities, priorityId);
  if (priority) return priority.color;
  if (priorityId === "urgent") return 2;
  if (priorityId === "high") return 7;
  if (priorityId === "normal") return 19;
  return 30;
}

export function projectLifecycleLabel(status: ProjectLifecycleStatus, t: Translate): string {
  if (status === "hidden") return t("projects.lifecycle.hidden");
  if (status === "archived") return t("projects.lifecycle.archived");
  return t("projects.lifecycle.active");
}

export function projectStatusBadgeClass(status: ProjectStatus | undefined): string {
  return status === undefined
    ? "bg-muted/50 text-muted-foreground"
    : "";
}

const STATUS_TEXT_CONTRAST_TARGET = 4.5;
const STATUS_DARK_TEXT_COLOR_WEIGHT = 0.22;
const STATUS_LIGHT_TEXT_COLOR_WEIGHT = 0.28;

function projectStatusForeground(
  background: string,
  color: string,
  appFg: string,
  darkSurface: boolean,
): string {
  const textAnchor = blendHex(
    color,
    appFg,
    darkSurface ? STATUS_DARK_TEXT_COLOR_WEIGHT : STATUS_LIGHT_TEXT_COLOR_WEIGHT,
  );
  if (contrastRatio(background, textAnchor) >= STATUS_TEXT_CONTRAST_TARGET) {
    return textAnchor;
  }

  return pickReadableForeground(background, {
    ink: textAnchor,
    canvas: appFg,
    target: STATUS_TEXT_CONTRAST_TARGET,
  });
}

function projectStatusPalette(color: EventColor, theme: Theme): {
  background: string;
  foreground: string;
  dot: string;
} {
  const tokens = resolveAppTokens(theme);
  const appBg = tokens["--background"];
  const appFg = tokens["--foreground"];
  const entry = getEventColor(color, theme);
  const darkSurface = relativeLuminance(appBg) < 0.45;
  const background = blendHex(entry.bg, appBg, darkSurface ? 0.48 : 0.18);
  const foreground = projectStatusForeground(background, entry.bg, appFg, darkSurface);
  return { background, foreground, dot: entry.bg };
}

export function projectStatusBadgeStyle(
  status: ProjectStatus | undefined,
  theme: Theme,
): string {
  if (!status) return "";
  const palette = projectStatusPalette(status.color, theme);
  return `background-color: ${palette.background}; color: ${palette.foreground};`;
}

export function projectStatusBadgeDotStyle(
  status: ProjectStatus | undefined,
  theme: Theme,
): string {
  if (!status) return "";
  const palette = projectStatusPalette(status.color, theme);
  return `background-color: ${palette.dot};`;
}

export function projectTaskArchivedBadgeClass(task: Pick<ProjectTask, "archivedAt">): string {
  return task.archivedAt
    ? "border-muted-foreground/30 bg-muted/50 text-muted-foreground"
    : "border-emerald-500/40 bg-emerald-500/10 text-emerald-700 dark:text-emerald-300";
}

export function projectPriorityBadgeClass(priority: ProjectPriority): string {
  if (priority === "urgent") return "border-destructive/40 bg-destructive/10 text-destructive";
  if (priority === "high") return "border-amber-500/40 bg-amber-500/10 text-amber-700 dark:text-amber-300";
  if (priority === "low") return "border-muted-foreground/20 bg-muted/30 text-muted-foreground";
  return "border-border bg-background/70 text-foreground";
}

export function projectTagColorDotStyle(color: EventColor | undefined, theme: Theme): string {
  if (color === undefined) return "";
  return `background-color: ${getEventColor(color, theme).bg};`;
}

export function projectTagColorSwatchClass(color: EventColor | undefined): string {
  return color === undefined ? "border-border bg-muted/50" : "border-transparent";
}

export function projectTaskTypeLabel(taskType: ProjectTaskType, t: Translate): string {
  if (taskType === "milestone") return t("projects.taskType.milestone");
  if (taskType === "bug") return t("projects.taskType.bug");
  if (taskType === "habit") return t("projects.taskType.habit");
  return t("projects.taskType.task");
}

export function projectCustomFieldTypeLabel(fieldType: ProjectCustomFieldType, t: Translate): string {
  if (fieldType === "number") return t("projects.customFields.typeNumber");
  if (fieldType === "select") return t("projects.customFields.typeSelect");
  if (fieldType === "multi_select") return t("projects.customFields.typeMultiSelect");
  if (fieldType === "status") return t("projects.customFields.typeStatus");
  if (fieldType === "date") return t("projects.customFields.typeDate");
  if (fieldType === "person") return t("projects.customFields.typePerson");
  if (fieldType === "files") return t("projects.customFields.typeFiles");
  if (fieldType === "checkbox") return t("projects.customFields.typeCheckbox");
  if (fieldType === "url") return t("projects.customFields.typeUrl");
  if (fieldType === "phone") return t("projects.customFields.typePhone");
  if (fieldType === "email") return t("projects.customFields.typeEmail");
  return t("projects.customFields.typeText");
}

export function projectTaskHistoryFieldLabel(fieldName: string, t: Translate): string {
  if (fieldName.startsWith("custom_field:")) return fieldName.slice("custom_field:".length);
  if (fieldName === "title") return t("projects.history.fields.title");
  if (fieldName === "description") return t("projects.history.fields.description");
  if (fieldName === "status") return t("projects.history.fields.status");
  if (fieldName === "section") return t("projects.history.fields.section");
  if (fieldName === "parent") return t("projects.history.fields.parent");
  if (fieldName === "priority") return t("projects.history.fields.priority");
  if (fieldName === "type") return t("projects.history.fields.type");
  if (fieldName === "estimate") return t("projects.history.fields.estimate");
  if (fieldName === "due_date") return t("projects.history.fields.dueDate");
  if (fieldName === "due_time") return t("projects.history.fields.dueTime");
  if (fieldName === "start_date") return t("projects.history.fields.startDate");
  if (fieldName === "start_time") return t("projects.history.fields.startTime");
  if (fieldName === "target_date") return t("projects.history.fields.targetDate");
  if (fieldName === "archived_at") return t("projects.history.fields.archiveState");
  if (fieldName === "blocker_reason") return t("projects.history.fields.blockerReason");
  if (fieldName === "milestone") return t("projects.history.fields.milestone");
  if (fieldName === "tags") return t("projects.history.fields.tags");
  if (fieldName === "checklist") return t("projects.history.fields.checklist");
  if (fieldName === "event_id") return t("projects.history.fields.event");
  if (fieldName === "blocking_task_id") return t("projects.history.fields.dependency");
  if (fieldName === "assignees") return t("projects.history.fields.assignees");
  if (fieldName === "reviewers") return t("projects.history.fields.reviewers");
  return fieldName;
}

/** Resolves a person or agent id from task history to how the interface names them; null when no source names them. */
export type PersonLabelLookup = (personId: string) => PersonLabel | null;

const NO_PERSON_LABELS: PersonLabelLookup = () => null;

/**
 * The name of person or agent `participantId` inside a history sentence, or the localized fallback when nothing names
 * them.
 */
function historyPersonName(participantId: string, people: PersonLabelLookup, t: Translate): string {
  const name = people(participantId)?.name;
  if (name) return name;
  return isAgentParticipantId(participantId) ? t("projects.history.removedAgent") : t("projects.history.someone");
}

/**
 * A custom field value inside a history sentence. A person field records its entries as a list of person ids, agent
 * ids, and outside names, so each person id reads as that person's name, or as you, and each agent id as the agent's
 * name.
 */
function historyCustomFieldValue(value: string, people: PersonLabelLookup, t: Translate): string {
  return value
    .split(", ")
    .map((part) => {
      if (!isPersonId(part) && !isAgentParticipantId(part)) return part;
      return people(part)?.isSelf ? t("contacts.you") : historyPersonName(part, people, t);
    })
    .join(", ");
}

function assigneeEventLabel(event: ProjectTaskChangeEvent, t: Translate, people: PersonLabelLookup): string | null {
  if (event.fieldName !== "assignees") return null;
  const assigned = event.newValue;
  const unassigned = event.oldValue;
  if (assigned) {
    return people(assigned)?.isSelf ? t("projects.history.assignedSelf") : t("projects.history.assigned", historyPersonName(assigned, people, t));
  }
  if (unassigned) {
    return people(unassigned)?.isSelf ? t("projects.history.unassignedSelf") : t("projects.history.unassigned", historyPersonName(unassigned, people, t));
  }
  return null;
}

function reviewerEventLabel(event: ProjectTaskChangeEvent, t: Translate, people: PersonLabelLookup): string | null {
  if (event.fieldName !== "reviewers") return null;
  const added = event.newValue;
  const removed = event.oldValue;
  if (added) {
    return people(added)?.isSelf ? t("projects.history.reviewerAddedSelf") : t("projects.history.reviewerAdded", historyPersonName(added, people, t));
  }
  if (removed) {
    return people(removed)?.isSelf ? t("projects.history.reviewerRemovedSelf") : t("projects.history.reviewerRemoved", historyPersonName(removed, people, t));
  }
  return null;
}

/**
 * One sentence for a task change. Assignee and reviewer changes name the person through `people`, and the viewer reads
 * as you.
 */
export function projectTaskHistoryEventLabel(
  event: ProjectTaskChangeEvent,
  t: Translate,
  people: PersonLabelLookup = NO_PERSON_LABELS,
): string {
  const assignee = assigneeEventLabel(event, t, people);
  if (assignee !== null) return assignee;
  const reviewer = reviewerEventLabel(event, t, people);
  if (reviewer !== null) return reviewer;
  const field = event.fieldName ? projectTaskHistoryFieldLabel(event.fieldName, t) : "";
  const customField = event.fieldName?.startsWith("custom_field:") ?? false;
  const named = (value: string): string => (customField ? historyCustomFieldValue(value, people, t) : value);
  const oldValue = event.oldValue === undefined ? t("projects.history.emptyValue") : named(event.oldValue);
  const newValue = event.newValue === undefined ? t("projects.history.emptyValue") : named(event.newValue);
  if (event.eventType === "created") return t("projects.history.created");
  if (event.eventType === "scheduled") return t("projects.history.scheduled");
  if (event.eventType === "event_unlinked") return t("projects.history.eventUnlinked");
  if (event.eventType === "dependency_added") return t("projects.history.dependencyAdded", newValue);
  if (event.eventType === "dependency_removed") return t("projects.history.dependencyRemoved", oldValue);
  if (event.eventType === "completed") return t("projects.history.completed", oldValue, newValue);
  if (event.eventType === "reopened") return t("projects.history.reopened", oldValue, newValue);
  if (event.eventType === "archived") return t("projects.history.archived");
  if (event.fieldName) return t("projects.history.fieldChanged", field, oldValue, newValue);
  return t("projects.history.updated");
}

/**
 * When a task change happened and who made it: the time alone when the change names nobody, as changes made before
 * the vault had a person identity do.
 */
export function projectTaskHistoryMeta(
  event: ProjectTaskChangeEvent,
  when: string,
  t: Translate,
  people: PersonLabelLookup = NO_PERSON_LABELS,
): string {
  const actor = event.actorPersonId;
  if (!actor) return when;
  if (people(actor)?.isSelf) return t("projects.history.byYou", when);
  return t("projects.history.by", when, historyPersonName(actor, people, t));
}
