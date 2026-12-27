import type { EventColor } from "$lib/calendar/types";
import type {
  ProjectDefaultIdleSettingsSource,
  ProjectDefaultPomodoroMode,
} from "./default-pomodoro";
import { DEFAULT_POMODORO_PRESET_KEY, type PomodoroPresetKey } from "$lib/pomodoro/rhythm";
import {
  DEFAULT_FOCUS_IDLE_PAUSE_ON_EVENT_CREATE,
  DEFAULT_FOCUS_IDLE_THRESHOLD_MINUTES,
  type FocusIdleThresholdMinutes,
} from "$lib/stores/preference-options";
import type { MusicContextAssignmentDraft } from "$lib/music/context-assignment";
import type { ProjectDefaultEventTimeMode } from "$lib/projects/settings/duration";
import type { NotesPageOpenMode } from "$lib/notes/pages/open-mode";
import type { NotesHistoryRetentionDays } from "$lib/notes/history/retention";
import type { ProfileImageCrop } from "$lib/profile/identity";
import type { PictureIcon } from "$lib/profile/picture-icon";

/** One step toward the start (-1) or the end (1) of a manual order. */
export type MoveDirection = -1 | 1;

/**
 * Where a created or moved row goes among its ordered siblings. Native code computes the order key, so callers name
 * a neighbour instead of a number; an omitted placement creates at the end and keeps an updated row in place.
 */
export type ProjectOrderPlacement =
  | { kind: "before"; id: string }
  | { kind: "after"; id: string }
  | { kind: "end" };

/** The identity a settings draft allocated for a new row, and where the row goes among its saved siblings. */
export interface ProjectDraftIdentity {
  id: string;
  placement?: ProjectOrderPlacement;
}

/** View types that show the project's tasks. */
export const PROJECT_VIEW_IDS = ["dashboard", "list", "kanban", "calendar", "gantt"] as const;
export type ProjectViewId = (typeof PROJECT_VIEW_IDS)[number];

/** View types that show the project's Notes or Chat instead of its tasks; commands add at most one of each per project. */
export const PROJECT_CONTENT_VIEW_TYPES = ["notes", "chat"] as const;
export type ProjectContentViewType = (typeof PROJECT_CONTENT_VIEW_TYPES)[number];

/** Every type a project view can have, in the order the add menu offers them. */
export const PROJECT_VIEW_TYPES = [...PROJECT_VIEW_IDS, ...PROJECT_CONTENT_VIEW_TYPES] as const;
export type ProjectViewType = (typeof PROJECT_VIEW_TYPES)[number];

/** One entry in a project's sidebar. A missing name shows the localized label of its type. */
export interface ProjectView {
  id: string;
  projectId: string;
  viewType: ProjectViewType;
  name?: string;
  orderKey: string;
  createdAt: string;
  updatedAt: string;
}

export interface ProjectViewCreate {
  id: string;
  projectId: string;
  viewType: ProjectViewType;
  name: string | null;
}

export type ProjectPriority = string;
export const PROJECT_TAG_DEFAULT_COLOR: EventColor = 13;

export type ProjectTaskStatusFilter = "all" | "open" | "blocked" | "done";
export type ProjectTaskDueFilter = "all" | "overdue" | "today" | "week" | "none" | "range";
export type ProjectTaskScheduleFilter = "all" | "scheduled" | "unscheduled";
export type ProjectTaskDependencyFilter = "all" | "linked" | "blocked_by" | "blocking" | "none";
export type ProjectTaskTagFilter = string | "all" | "none";
export type ProjectCustomFieldReference = `custom:${string}`;
export const PROJECT_TASK_SORT_MODES = [
  "manual",
  "title",
  "status",
  "section",
  "priority",
  "due",
  "start",
  "scheduled",
  "created",
  "updated",
  "estimate",
] as const;
export type ProjectCoreTaskSortMode = (typeof PROJECT_TASK_SORT_MODES)[number];
export type ProjectTaskSortMode = ProjectCoreTaskSortMode | ProjectCustomFieldReference;
export type ProjectTaskSortDirection = "asc" | "desc";
export const PROJECT_TASK_LIST_COLUMNS = [
  "status",
  "start",
  "due",
  "priority",
  "assignee",
  "reviewer",
  "estimate",
  "scheduled",
  "dependencies",
] as const;
export type ProjectCoreTaskListColumn = (typeof PROJECT_TASK_LIST_COLUMNS)[number];
export type ProjectTaskListColumn = ProjectCoreTaskListColumn | ProjectCustomFieldReference;
export const PROJECT_TASK_GROUP_MODES = ["section", "status", "priority", "due", "scheduled"] as const;
export type ProjectTaskGroupMode = (typeof PROJECT_TASK_GROUP_MODES)[number];
export type ProjectCustomFieldFilter =
  | { fieldId: string; mode: "filled" | "empty" }
  | { fieldId: string; mode: "checkbox"; checked: boolean }
  | { fieldId: string; mode: "option"; optionId: string };

export const PROJECT_TASK_TYPES = ["task", "milestone", "bug", "habit"] as const;
export type ProjectTaskType = (typeof PROJECT_TASK_TYPES)[number];
export const PROJECT_CUSTOM_FIELD_TYPES = [
  "text",
  "number",
  "select",
  "multi_select",
  "status",
  "date",
  "person",
  "files",
  "checkbox",
  "url",
  "phone",
  "email",
] as const;
export type ProjectCustomFieldType = (typeof PROJECT_CUSTOM_FIELD_TYPES)[number];

export type ProjectStatusCategory = "not_started" | "active" | "blocked" | "done";
export const PROJECT_LIFECYCLE_STATUSES = ["active", "hidden", "archived"] as const;
export type ProjectLifecycleStatus = (typeof PROJECT_LIFECYCLE_STATUSES)[number];

export interface ProjectChatWorkingFolderOption {
  id: string;
  displayName: string;
}

export interface ProjectChatIntegration {
  listWorkingFolders: (projectId: string) => readonly ProjectChatWorkingFolderOption[];
  ensureLoaded: () => Promise<void>;
  openProject: (projectId: string, workingFolderId?: string) => Promise<void>;
}

/**
 * The image that stands for a project or a project group. Without one, or while it is not shown, its icon or the initials
 * of the name stand on its color.
 */
export interface ProjectImage {
  /** Managed path, `project-icons/{file}`. */
  path: string;
  crop: ProfileImageCrop;
  /** Whether the image shows instead of the icon or the initials. */
  shown: boolean;
}

/** An image as Rust stores it, with the crop in ten thousandths; `path` is `null` for no image. */
export interface ProjectImageUpdate {
  path: string | null;
  centerX: number;
  centerY: number;
  zoom: number;
  enabled: boolean;
}

/** An icon as Rust stores it; `name` is `null` for no icon. */
export interface ProjectIconUpdate {
  name: string | null;
  enabled: boolean;
}

export interface ProjectGroup {
  id: string;
  name: string;
  image?: ProjectImage;
  icon?: PictureIcon;
  color?: EventColor;
  orderKey: string;
  collapsed: boolean;
  createdAt: string;
  updatedAt: string;
}

export interface Project {
  id: string;
  /** The group the project belongs to, or `null` when it is outside every group. */
  groupId: string | null;
  name: string;
  image?: ProjectImage;
  icon?: PictureIcon;
  color?: EventColor;
  orderKey: string;
  /** False while the person has not arranged the project, which sorts it after every arranged one; absent means arranged. */
  placed?: boolean;
  status: ProjectLifecycleStatus;
  defaultEventName: string | null;
  defaultEventTimeMode: ProjectDefaultEventTimeMode;
  defaultEventDurationMinutes: number | null;
  defaultPomodoroMode: ProjectDefaultPomodoroMode;
  defaultPomodoroPresetKey?: PomodoroPresetKey;
  defaultPomodoroFocusMinutes?: number;
  defaultPomodoroShortBreakMinutes?: number;
  defaultPomodoroLongBreakMinutes?: number;
  defaultPomodoroLongBreakAfterFocusCount?: number;
  defaultIdleSettingsSource: ProjectDefaultIdleSettingsSource;
  defaultIdlePauseEnabled: boolean;
  defaultIdleThresholdMinutes: FocusIdleThresholdMinutes;
  focusPlaylistId?: string;
  breakPlaylistId?: string;
  workEnvironmentId?: string;
  blockerRulesetId?: string;
  notesDefaultOpenMode?: NotesPageOpenMode;
  notesHistoryRetentionDays?: NotesHistoryRetentionDays;
  createdAt: string;
  updatedAt: string;
}

/** Settings a new event copies from the project, the group, or the lack of a project it belongs to. */
export type EventDefaultValues = Pick<
  Project,
  | "defaultEventName"
  | "defaultEventTimeMode"
  | "defaultEventDurationMinutes"
  | "defaultPomodoroMode"
  | "defaultPomodoroPresetKey"
  | "defaultPomodoroFocusMinutes"
  | "defaultPomodoroShortBreakMinutes"
  | "defaultPomodoroLongBreakMinutes"
  | "defaultPomodoroLongBreakAfterFocusCount"
  | "defaultIdleSettingsSource"
  | "defaultIdlePauseEnabled"
  | "defaultIdleThresholdMinutes"
>;

/** Id of the event defaults that events without a project use; every other row is keyed by its group. */
export const NO_PROJECT_EVENT_DEFAULTS_ID = "no-project";

/** Saved event defaults of a project group, or of events without a project. */
export interface EventDefaults extends EventDefaultValues {
  id: string;
  createdAt: string;
  updatedAt: string;
}

/** Settings every new project starts with; the person chooses only its name, picture, and color at creation. */
export const PROJECT_CREATE_DEFAULTS = {
  color: null,
  defaultEventName: null,
  defaultEventTimeMode: "timed",
  defaultEventDurationMinutes: null,
  defaultPomodoroMode: "preset",
  defaultPomodoroPresetKey: DEFAULT_POMODORO_PRESET_KEY,
  defaultPomodoroFocusMinutes: null,
  defaultPomodoroShortBreakMinutes: null,
  defaultPomodoroLongBreakMinutes: null,
  defaultPomodoroLongBreakAfterFocusCount: null,
  defaultIdleSettingsSource: "global",
  defaultIdlePauseEnabled: DEFAULT_FOCUS_IDLE_PAUSE_ON_EVENT_CREATE,
  defaultIdleThresholdMinutes: DEFAULT_FOCUS_IDLE_THRESHOLD_MINUTES,
} satisfies Omit<ProjectCreate, "id" | "groupId" | "name" | "placement" | "image" | "icon">;

export interface ProjectSection {
  id: string;
  projectId: string;
  name: string;
  orderKey: string;
  collapsed: boolean;
  hiddenAt?: string;
  archivedAt?: string;
  createdAt: string;
  updatedAt: string;
}

export interface ProjectStatus {
  id: string;
  projectId: string;
  name: string;
  category: ProjectStatusCategory;
  color: EventColor;
  orderKey: string;
  terminal: boolean;
  /** Set when deleted; the row stays for tasks that still use it but leaves pickers, settings, and defaults. */
  deletedAt?: string;
  createdAt: string;
  updatedAt: string;
}

export interface ProjectPriorityConfig {
  id: string;
  projectId: string;
  name: string;
  color: EventColor;
  orderKey: string;
  /** Set when deleted; the row stays for tasks that still use it but leaves pickers, settings, and defaults. */
  deletedAt?: string;
  createdAt: string;
  updatedAt: string;
}

export interface ProjectTask {
  /** Native monotonic row version. Local drafts can exist before persistence. */
  revision?: number;
  id: string;
  projectId: string;
  sectionId: string;
  statusId: string;
  parentTaskId?: string;
  title: string;
  description: string;
  priority: ProjectPriority;
  taskType: ProjectTaskType;
  sectionOrderKey: string;
  statusOrderKey: string;
  estimateMinutes?: number;
  dueDate?: string;
  dueTime?: string;
  dueReminderMinutes?: number;
  startDate?: string;
  startTime?: string;
  startReminderMinutes?: number;
  targetEndDate?: string;
  completedAt?: string;
  archivedAt?: string;
  blockerReason?: string;
  milestone: boolean;
  createdAt: string;
  updatedAt: string;
  detailLoaded?: boolean;
  summaryBlocked?: boolean;
}

export interface ProjectTaskViewRequest {
  projectId: string;
  view: ProjectViewId;
  pageSize: number;
  cursor?: string;
  columnCursors: Record<string, string>;
  showArchived: boolean;
  visibleSectionIds: string[];
  search: string;
  statusFilter: ProjectTaskStatusFilter;
  sectionFilter: string;
  priorityFilter: string;
  dueFilter: ProjectTaskDueFilter;
  dueRangeStart: string;
  dueRangeEnd: string;
  today: string;
  weekEnd: string;
  /** Minutes local time is ahead of UTC, so the dashboard counts timestamps on local dates. */
  utcOffsetMinutes: number;
  scheduleFilter: ProjectTaskScheduleFilter;
  dependencyFilter: ProjectTaskDependencyFilter;
  tagFilter: ProjectTaskTagFilter;
  customFieldFilters: ProjectCustomFieldFilter[];
  sortMode: ProjectTaskSortMode;
  sortDirection: ProjectTaskSortDirection;
  candidateEventIds: string[];
  /** Dashboard cross-filters; other views leave them out. */
  dashboardSlices?: ProjectDashboardSlices;
}

export interface ProjectTaskColumnCount {
  statusId: string;
  count: number;
  nextCursor?: string;
}

/**
 * Values the dashboard narrows its tasks to on top of the view's filters, one per dimension. They live only while the
 * dashboard is open and never join a saved query.
 */
export interface ProjectDashboardSlices {
  statusId?: string;
  priority?: string;
  /** A person id, or an empty string for tasks nobody is assigned to. */
  assignee?: string;
  /** A tag id, or an empty string for tasks without tags. */
  tagId?: string;
  taskType?: ProjectTaskType;
}

/** A property the dashboard breaks tasks down by and can slice on. */
export type ProjectDashboardDimension = "status" | "priority" | "assignee" | "tag" | "type";

/** Open, completed, and overdue tasks with one value of a dimension. */
export interface ProjectDashboardBreakdownRow {
  dimension: ProjectDashboardDimension;
  /** A status, person, or tag id, a priority, or a task type; empty for no assignee or no tag. */
  key: string;
  open: number;
  completed: number;
  overdue: number;
  openEstimateMinutes: number;
}

/** Open tasks due on one local date, and how many of them are milestones. */
export interface ProjectDashboardDueDay {
  date: string;
  open: number;
  milestones: number;
}

/** Tasks created and completed on one local date. */
export interface ProjectDashboardDailyFlow {
  date: string;
  created: number;
  completed: number;
}

/** Days from creation to completion of one recently completed task. */
export interface ProjectDashboardLeadTime {
  taskId: string;
  completedDate: string;
  days: number;
}

/**
 * What the dashboard shows for the tasks a view's filters and slices match: counts over the complete result,
 * breakdowns that each ignore their own slice, bounded task lists whose tasks the page carries, and history series.
 */
export interface ProjectDashboardTaskAggregates {
  total: number;
  completed: number;
  openEstimateMinutes: number;
  /** Open tasks blocked by their status, a blocker reason, or a dependency. */
  blocked: number;
  /** Open tasks due before today. */
  overdue: number;
  /** Open tasks due from today through the request's week end. */
  dueThisWeek: number;
  unscheduledDue: number;
  missingEstimate: number;
  /** Open tasks nobody is assigned to. */
  unassigned: number;
  /** Active, unblocked tasks whose status has not changed for two weeks. */
  stalled: number;
  breakdowns: ProjectDashboardBreakdownRow[];
  /** Overdue tasks, the most recently due first. */
  overdueTaskIds: string[];
  blockedTaskIds: string[];
  /** Stalled tasks, the longest untouched first. */
  stalledTaskIds: string[];
  /** Open tasks due within the week that no Calendar event schedules. */
  unscheduledTaskIds: string[];
  /** Open tasks per due date from six days before today through five weeks ahead. */
  dueDays: ProjectDashboardDueDay[];
  /** Open tasks due in the `dueDays` window, by due date. */
  dueTaskIds: string[];
  /** Created and completed tasks per local date over the whole history, only dates with any. */
  dailyFlow: ProjectDashboardDailyFlow[];
  /** Tasks completed over the last year, the most recent first. */
  leadTimes: ProjectDashboardLeadTime[];
}

export interface ProjectTaskViewPage {
  projectId: string;
  view: ProjectViewId;
  tasks: ProjectTask[];
  totalCount: number;
  matchedCount: number;
  archivedCount: number;
  nextCursor?: string;
  columnCounts: ProjectTaskColumnCount[];
  aggregates?: ProjectDashboardTaskAggregates;
  columnCalculations?: ProjectTaskColumnCalculations[];
  matchedEventIds: string[];
  taskTagLinks: ProjectTaskTagLink[];
  taskPeople: ProjectTaskPerson[];
  customFieldValues: ProjectCustomFieldValue[];
  customFieldOptionValues: ProjectCustomFieldOptionValue[];
  dependencies: ProjectTaskDependency[];
  eventLinks: ProjectTaskEventLink[];
  tags: ProjectTag[];
  customFields: ProjectCustomField[];
  customFieldOptions: ProjectCustomFieldOption[];
}

/** Reductions over the complete filtered task set, independent of visible pages. */
export interface ProjectTaskColumnCalculations {
  column: "name" | ProjectTaskListColumn;
  total: number;
  filled: number;
  sum?: number;
  average?: number;
  minimum?: number;
  maximum?: number;
}

export interface ProjectTaskDetailData {
  task: ProjectTask;
  relatedTasks: ProjectTask[];
  checklistItems: ProjectChecklistItem[];
  tags: ProjectTag[];
  taskTagLinks: ProjectTaskTagLink[];
  taskPeople: ProjectTaskPerson[];
  customFields: ProjectCustomField[];
  customFieldOptions: ProjectCustomFieldOption[];
  customFieldValues: ProjectCustomFieldValue[];
  customFieldOptionValues: ProjectCustomFieldOptionValue[];
  dependencies: ProjectTaskDependency[];
  eventLinks: ProjectTaskEventLink[];
  taskChangeEvents: ProjectTaskChangeEvent[];
}

export interface ProjectChecklistItem {
  id: string;
  taskId: string;
  title: string;
  completedAt?: string;
  orderKey: string;
  createdAt: string;
  updatedAt: string;
}

export interface ProjectTag {
  id: string;
  projectId: string;
  name: string;
  color?: EventColor;
  orderKey: string;
  createdAt: string;
  updatedAt: string;
}

export interface ProjectTaskTagLink {
  taskId: string;
  tagId: string;
  createdAt: string;
}

/** The part a person takes on a task: doing it or reviewing it. */
export type ProjectTaskPersonRole = "assignee" | "reviewer";

/** Every task person role, in display order. */
export const PROJECT_TASK_PERSON_ROLES: readonly ProjectTaskPersonRole[] = ["assignee", "reviewer"];

/** What a task person or a person field entry names: a person by person id, or a Chat agent by participant id. */
export type ProjectParticipantKind = "person" | "agent";

/** A person or a Chat agent who takes a part on a task in one role. Naming an agent starts nothing. */
export interface ProjectTaskPerson {
  taskId: string;
  role: ProjectTaskPersonRole;
  kind: ProjectParticipantKind;
  /** A person id for a person, the agent's Chat participant id for an agent. */
  participantId: string;
  createdAt: string;
}

/** A Chat agent a project's people fields can show, from the native agent listing of the project. */
export interface ProjectTaskAgent {
  participantId: string;
  /** Null when this device no longer knows the agent. */
  name: string | null;
  /** Hue in degrees of an agent published into a shared project; null for the viewer's own agents. */
  hue: number | null;
  /** Whether a task of the project may name the agent now; an agent it no longer offers can only be taken off. */
  assignable: boolean;
}

export interface ProjectCustomField {
  /** Canonical revision is available after native persistence. */
  revision?: number;
  id: string;
  projectId: string;
  name: string;
  fieldType: ProjectCustomFieldType;
  orderKey: string;
  /** Chosen `lucide:` icon value; null shows the field type icon. */
  icon: string | null;
  createdAt: string;
  updatedAt: string;
}

export interface ProjectCustomFieldOption {
  /** Canonical revision is available after native persistence. */
  revision?: number;
  id: string;
  fieldId: string;
  name: string;
  orderKey: string;
  createdAt: string;
  updatedAt: string;
}

export interface ProjectCustomFieldValue {
  taskId: string;
  fieldId: string;
  textValue?: string;
  /** Canonical decimal string with at most six decimals, as native fixed-point storage returns it. */
  numberValue?: string;
  dateValue?: string;
  checkboxValue?: boolean;
  /** Entries of a person field, in order; empty for every other field type. */
  personEntries: ProjectCustomFieldPersonEntry[];
  updatedAt: string;
}

/** One entry of a person field: a project member by person id, a Chat agent by participant id, or a person outside the project by name. */
export type ProjectCustomFieldPersonEntry =
  | { kind: "member"; personId: string }
  | { kind: "agent"; agentId: string }
  | { kind: "outside"; name: string };

export interface ProjectCustomFieldOptionValue {
  taskId: string;
  fieldId: string;
  optionId: string;
}

export interface ProjectTaskDependency {
  id: string;
  blockingTaskId: string;
  blockedTaskId: string;
  dependencyType: "blocks";
  createdAt: string;
}

export interface ProjectTaskEventLink {
  taskId: string;
  eventId: string;
  linkKind: "scheduled" | "reference";
  createdAt: string;
}

export type ProjectTaskChangeEventType =
  | "created"
  | "updated"
  | "status_changed"
  | "scheduled"
  | "completed"
  | "reopened"
  | "archived"
  | "event_unlinked"
  | "dependency_added"
  | "dependency_removed";

export interface ProjectTaskChangeEvent {
  id: string;
  taskId: string;
  eventType: ProjectTaskChangeEventType;
  fieldName?: string;
  oldValue?: string;
  newValue?: string;
  reason?: string;
  /** Person id of whoever made the change, absent before the vault had a person identity. */
  actorPersonId?: string;
  occurredAt: string;
}

export interface ProjectLinkableEventTask {
  taskId: string;
  title: string;
  archivedAt?: string;
}

export interface ProjectLinkableEvent {
  id: string;
  projectId: string;
  title: string;
  start: string;
  end: string;
  timezone: string;
  calendarId: string;
  color?: EventColor;
  allDay: boolean;
  status: string;
  linkedTasks: ProjectLinkableEventTask[];
}

export interface ProjectViewPreference {
  projectId: string;
  viewId: string;
  preferenceKey: string;
  preferenceValue: string;
  updatedAt: string;
}

export interface ProjectViewPreferenceUpsert {
  viewId: string;
  preferenceKey: string;
  preferenceValue: string;
}

export interface ProjectCustomEmoji {
  id: string;
  name: string;
  assetPath: string;
  orderKey: string;
  createdAt: string;
  updatedAt: string;
}

export interface ProjectCustomEmojiCreate {
  id: string;
  name: string;
  assetPath: string;
  placement?: ProjectOrderPlacement;
}

export interface ProjectTaskEventLinkCreate {
  taskId: string;
  eventId: string;
  linkKind: ProjectTaskEventLink["linkKind"];
}

/** Native code derives the dependency id from the task pair, so one pair always names the same row. */
export interface ProjectTaskDependencyCreate {
  blockingTaskId: string;
  blockedTaskId: string;
  dependencyType: ProjectTaskDependency["dependencyType"];
}

export interface ProjectChecklistItemCreate {
  id: string;
  taskId: string;
  title: string;
  placement?: ProjectOrderPlacement;
}

export interface ProjectChecklistItemUpdate {
  id: string;
  title: string;
  completed: boolean;
  placement?: ProjectOrderPlacement;
}

export interface ProjectTagCreate {
  id: string;
  projectId: string;
  name: string;
  color: EventColor | null;
  placement?: ProjectOrderPlacement;
}

export interface ProjectTagUpdate {
  id: string;
  name: string;
  color: EventColor | null;
  placement?: ProjectOrderPlacement;
}

export interface ProjectTaskTagLinkCreate {
  taskId: string;
  tagId: string;
}

export interface ProjectCustomFieldCreate {
  id: string;
  projectId: string;
  name: string;
  fieldType: ProjectCustomFieldType;
  placement?: ProjectOrderPlacement;
  icon?: string | null;
  duplicateSourceId?: string;
}

/** Full replacement of a field's editable definition; a null icon resets it to the type icon. */
export interface ProjectCustomFieldUpdate {
  id: string;
  name: string;
  placement?: ProjectOrderPlacement;
  icon: string | null;
}

export interface ProjectCustomFieldOptionCreate {
  id: string;
  fieldId: string;
  name: string;
  placement?: ProjectOrderPlacement;
}

export interface ProjectCustomFieldOptionUpdate {
  id: string;
  name: string;
  placement?: ProjectOrderPlacement;
}

export interface ProjectCustomFieldValueUpdate {
  taskId: string;
  fieldId: string;
  textValue: string | null;
  /** Canonical decimal string; see `canonicalProjectCustomFieldNumber`. */
  numberValue: string | null;
  dateValue: string | null;
  checkboxValue: boolean | null;
  /** Entries of a person field, which then carries no scalar; an empty list clears it. */
  personEntries: ProjectCustomFieldPersonEntry[];
  optionIds: string[];
}

export interface ProjectsSnapshot {
  groups: ProjectGroup[];
  projects: Project[];
  eventDefaults: EventDefaults[];
  sections: ProjectSection[];
  statuses: ProjectStatus[];
  priorities: ProjectPriorityConfig[];
  tasks: ProjectTask[];
  checklistItems: ProjectChecklistItem[];
  tags: ProjectTag[];
  taskTagLinks: ProjectTaskTagLink[];
  taskPeople: ProjectTaskPerson[];
  customFields: ProjectCustomField[];
  customFieldOptions: ProjectCustomFieldOption[];
  customFieldValues: ProjectCustomFieldValue[];
  customFieldOptionValues: ProjectCustomFieldOptionValue[];
  dependencies: ProjectTaskDependency[];
  eventLinks: ProjectTaskEventLink[];
  taskChangeEvents: ProjectTaskChangeEvent[];
  viewPreferences: ProjectViewPreference[];
  views: ProjectView[];
  customEmojis: ProjectCustomEmoji[];
}

export type ProjectMutationRemoval =
  | { kind: "group"; id: string }
  | { kind: "project"; id: string }
  | { kind: "status"; id: string }
  | { kind: "priority"; id: string }
  | { kind: "checklist_item"; id: string }
  | { kind: "tag"; id: string }
  | { kind: "task_tag_link"; taskId: string; tagId: string }
  | { kind: "task_person"; taskId: string; role: ProjectTaskPersonRole; participantId: string }
  | { kind: "custom_field"; id: string }
  | { kind: "custom_field_option"; id: string }
  | { kind: "custom_field_value"; taskId: string; fieldId: string }
  | { kind: "dependency"; id: string }
  | { kind: "event_link"; taskId: string; eventId: string }
  | { kind: "custom_emoji"; id: string }
  | { kind: "view"; id: string };

export interface ProjectMutation {
  changed: ProjectsSnapshot;
  removals: ProjectMutationRemoval[];
  calendarEventProjectAssignments: Array<{ eventId: string; projectId: string }>;
}

export interface ProjectsWorkspaceSnapshot {
  resolvedProjectId: string | null;
  snapshot: ProjectsSnapshot;
}

export type ProjectOptionalDataKind =
  | "relationships"
  | "custom_fields"
  | "history"
  | "checklist"
  | "view_preferences"
  | "custom_emojis";

export interface ProjectsOptionalData {
  kind: ProjectOptionalDataKind;
  projectId: string | null;
  checklistItems: ProjectChecklistItem[];
  tags: ProjectTag[];
  taskTagLinks: ProjectTaskTagLink[];
  taskPeople: ProjectTaskPerson[];
  customFields: ProjectCustomField[];
  customFieldOptions: ProjectCustomFieldOption[];
  customFieldValues: ProjectCustomFieldValue[];
  customFieldOptionValues: ProjectCustomFieldOptionValue[];
  dependencies: ProjectTaskDependency[];
  eventLinks: ProjectTaskEventLink[];
  taskChangeEvents: ProjectTaskChangeEvent[];
  viewPreferences: ProjectViewPreference[];
  customEmojis: ProjectCustomEmoji[];
}

export interface ProjectGroupCreate {
  id: string;
  name: string;
  image: ProjectImageUpdate;
  icon: ProjectIconUpdate;
  color: EventColor | null;
  placement?: ProjectOrderPlacement;
}

export interface ProjectGroupUpdate {
  id: string;
  name: string;
  image: ProjectImageUpdate;
  icon: ProjectIconUpdate;
  color: EventColor | null;
  placement?: ProjectOrderPlacement;
  collapsed: boolean;
}

/** The event defaults a save writes, with null for a value that is not set. */
export interface EventDefaultFields {
  defaultEventName: string | null;
  defaultEventTimeMode: ProjectDefaultEventTimeMode;
  defaultEventDurationMinutes: number | null;
  defaultPomodoroMode: ProjectDefaultPomodoroMode;
  defaultPomodoroPresetKey: PomodoroPresetKey | null;
  defaultPomodoroFocusMinutes: number | null;
  defaultPomodoroShortBreakMinutes: number | null;
  defaultPomodoroLongBreakMinutes: number | null;
  defaultPomodoroLongBreakAfterFocusCount: number | null;
  defaultIdleSettingsSource: ProjectDefaultIdleSettingsSource;
  defaultIdlePauseEnabled: boolean;
  defaultIdleThresholdMinutes: FocusIdleThresholdMinutes;
}

export interface ProjectCreate extends EventDefaultFields {
  id: string;
  /** The group to create the project in, or `null` to create it outside every group. */
  groupId: string | null;
  name: string;
  image: ProjectImageUpdate;
  icon: ProjectIconUpdate;
  color: EventColor | null;
  placement?: ProjectOrderPlacement;
}

/** New event defaults of a project group, or of events without a project when `groupId` is null. */
export interface EventDefaultsSave extends EventDefaultFields {
  groupId: string | null;
  musicAssignments?: MusicContextAssignmentDraft[];
  /** Unix milliseconds the music choice was made; required with `musicAssignments`. */
  musicAssignmentsUpdatedAt?: number;
}

/** A project lifecycle move, refused by Rust when the project no longer has `expected`. */
export interface ProjectLifecycleChange {
  projectId: string;
  expected: ProjectLifecycleStatus;
  next: ProjectLifecycleStatus;
}

export interface ProjectUpdate {
  id: string;
  /** The group the project moves to or stays in, or `null` for outside every group. */
  groupId: string | null;
  name: string;
  image: ProjectImageUpdate;
  icon: ProjectIconUpdate;
  color: EventColor | null;
  placement?: ProjectOrderPlacement;
  defaultEventName: string | null;
  defaultEventTimeMode: ProjectDefaultEventTimeMode;
  defaultEventDurationMinutes: number | null;
  defaultPomodoroMode: ProjectDefaultPomodoroMode;
  defaultPomodoroPresetKey: PomodoroPresetKey | null;
  defaultPomodoroFocusMinutes: number | null;
  defaultPomodoroShortBreakMinutes: number | null;
  defaultPomodoroLongBreakMinutes: number | null;
  defaultPomodoroLongBreakAfterFocusCount: number | null;
  defaultIdleSettingsSource: ProjectDefaultIdleSettingsSource;
  defaultIdlePauseEnabled: boolean;
  defaultIdleThresholdMinutes: FocusIdleThresholdMinutes;
  focusPlaylistId: string | null;
  breakPlaylistId: string | null;
  workEnvironmentId: string | null;
  blockerRulesetId: string | null;
  musicAssignments?: MusicContextAssignmentDraft[];
  musicAssignmentsUpdatedAt?: number;
}

export interface ProjectSectionCreate {
  id: string;
  projectId: string;
  name: string;
  placement?: ProjectOrderPlacement;
}

/** A section field edit; hiding, archiving, and restoring use {@link SectionLifecycleChange}. */
export interface ProjectSectionUpdate {
  id: string;
  name: string;
  placement?: ProjectOrderPlacement;
  collapsed: boolean;
}

/** A section lifecycle move, refused by Rust when the section no longer has `expected`. */
export interface SectionLifecycleChange {
  sectionId: string;
  expected: ProjectLifecycleStatus;
  next: ProjectLifecycleStatus;
}

export interface ProjectStatusCreate {
  id: string;
  projectId: string;
  name: string;
  category: ProjectStatusCategory;
  color: EventColor;
  placement?: ProjectOrderPlacement;
  terminal: boolean;
}

export interface ProjectStatusUpdate {
  id: string;
  name: string;
  category: ProjectStatusCategory;
  color: EventColor;
  placement?: ProjectOrderPlacement;
  terminal: boolean;
}

export interface ProjectPriorityCreate {
  id: string;
  projectId: string;
  name: string;
  color: EventColor;
  placement?: ProjectOrderPlacement;
}

export interface ProjectPriorityUpdate {
  id: string;
  projectId: string;
  name: string;
  color: EventColor;
  placement?: ProjectOrderPlacement;
}

export interface ProjectTaskCreate {
  id: string;
  projectId: string;
  sectionId: string;
  statusId: string;
  parentTaskId: string | null;
  title: string;
}

export interface ProjectTaskUpdate {
  id: string;
  sectionId: string;
  statusId: string;
  parentTaskId: string | null;
  title: string;
  description: string;
  priority: ProjectPriority;
  taskType: ProjectTaskType;
  sectionPlacement?: ProjectOrderPlacement;
  statusPlacement?: ProjectOrderPlacement;
  estimateMinutes: number | null;
  dueDate: string | null;
  dueTime: string | null;
  dueReminderMinutes: number | null;
  startDate: string | null;
  startTime: string | null;
  startReminderMinutes: number | null;
  targetEndDate: string | null;
  blockerReason: string | null;
  milestone: boolean;
  changeReason: string | null;
  /** Revision the edit was based on; Rust refuses the update when the task changed since. */
  expectedRevision: number | null;
}
