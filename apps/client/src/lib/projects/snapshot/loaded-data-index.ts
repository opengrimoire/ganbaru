import type {
  Project,
  ProjectChecklistItem,
  ProjectCustomEmoji,
  ProjectCustomField,
  ProjectCustomFieldOption,
  ProjectCustomFieldOptionValue,
  ProjectCustomFieldValue,
  ProjectGroup,
  ProjectPriorityConfig,
  ProjectSection,
  ProjectsSnapshot,
  ProjectStatus,
  ProjectTag,
  ProjectTask,
  ProjectTaskChangeEvent,
  ProjectTaskDependency,
  ProjectTaskEventLink,
  ProjectTaskPerson,
  ProjectTaskTagLink,
  ProjectViewPreference,
} from "$lib/projects/types";
import { compareProjectOrder, compareTaskSectionOrder, compareTaskStatusOrder } from "$lib/projects/order";

export type ProjectLoadedDataIndexSource = ProjectsSnapshot | ProjectLoadedDataIndex;

export interface ProjectLoadedDataIndex {
  readonly source: ProjectsSnapshot;
  readonly activeProjects: readonly Project[];
  readonly visibleGroups: readonly ProjectGroup[];
  readonly projectById: ReadonlyMap<string, Project>;
  readonly groupById: ReadonlyMap<string, ProjectGroup>;
  /** Projects by group id, with the projects outside every group under `null`. */
  readonly projectsByGroup: ReadonlyMap<string | null, readonly Project[]>;
  /** Active projects by group id, with the active projects outside every group under `null`. */
  readonly activeProjectsByGroup: ReadonlyMap<string | null, readonly Project[]>;
  readonly sectionById: ReadonlyMap<string, ProjectSection>;
  readonly sectionsByProject: ReadonlyMap<string, readonly ProjectSection[]>;
  readonly activeSectionsByProject: ReadonlyMap<string, readonly ProjectSection[]>;
  readonly statusById: ReadonlyMap<string, ProjectStatus>;
  /** Live statuses only, for pickers, settings, and defaults. */
  readonly statusesByProject: ReadonlyMap<string, readonly ProjectStatus[]>;
  /** Live statuses plus deleted ones that a task still uses, for task views and labels. */
  readonly taskStatusesByProject: ReadonlyMap<string, readonly ProjectStatus[]>;
  readonly defaultStatusByProject: ReadonlyMap<string, ProjectStatus>;
  readonly doneStatusByProject: ReadonlyMap<string, ProjectStatus>;
  readonly reopenStatusByProject: ReadonlyMap<string, ProjectStatus>;
  /** Live priorities only, for pickers, settings, and defaults. */
  readonly prioritiesByProject: ReadonlyMap<string, readonly ProjectPriorityConfig[]>;
  /** Live priorities plus deleted ones that a task still uses, for task views and labels. */
  readonly taskPrioritiesByProject: ReadonlyMap<string, readonly ProjectPriorityConfig[]>;
  readonly priorityById: ReadonlyMap<string, ProjectPriorityConfig>;
  readonly taskById: ReadonlyMap<string, ProjectTask>;
  readonly taskIdsByProject: ReadonlyMap<string, ReadonlySet<string>>;
  readonly tasksByProject: ReadonlyMap<string, readonly ProjectTask[]>;
  readonly activeTasksByProject: ReadonlyMap<string, readonly ProjectTask[]>;
  readonly tasksByParent: ReadonlyMap<string, readonly ProjectTask[]>;
  readonly activeTasksByParent: ReadonlyMap<string, readonly ProjectTask[]>;
  readonly activeTopLevelTasksBySection: ReadonlyMap<string, readonly ProjectTask[]>;
  readonly activeTopLevelTasksByStatus: ReadonlyMap<string, readonly ProjectTask[]>;
  readonly checklistItemsByTask: ReadonlyMap<string, readonly ProjectChecklistItem[]>;
  readonly checklistItemById: ReadonlyMap<string, ProjectChecklistItem>;
  readonly tagById: ReadonlyMap<string, ProjectTag>;
  readonly tagsByProject: ReadonlyMap<string, readonly ProjectTag[]>;
  readonly tagByProjectAndName: ReadonlyMap<string, ProjectTag>;
  readonly taskTagLinksByTask: ReadonlyMap<string, readonly ProjectTaskTagLink[]>;
  readonly taskTagLinkByKey: ReadonlyMap<string, ProjectTaskTagLink>;
  readonly tagsByTask: ReadonlyMap<string, readonly ProjectTag[]>;
  /** People by task and role, keyed by `projectPairKey` of the task id and role, oldest first. */
  readonly taskPeopleByTaskRole: ReadonlyMap<string, readonly ProjectTaskPerson[]>;
  unlinkedTagsForTask(task: ProjectTask): readonly ProjectTag[];
  readonly customFieldById: ReadonlyMap<string, ProjectCustomField>;
  readonly customFieldsByProject: ReadonlyMap<string, readonly ProjectCustomField[]>;
  readonly customFieldByProjectAndName: ReadonlyMap<string, ProjectCustomField>;
  readonly customFieldOptionsByField: ReadonlyMap<string, readonly ProjectCustomFieldOption[]>;
  readonly customFieldOptionById: ReadonlyMap<string, ProjectCustomFieldOption>;
  readonly customFieldOptionByFieldAndName: ReadonlyMap<string, ProjectCustomFieldOption>;
  readonly customFieldValueByTaskAndField: ReadonlyMap<string, ProjectCustomFieldValue>;
  readonly customFieldOptionIdsByTaskAndField: ReadonlyMap<string, ReadonlySet<string>>;
  readonly customFieldOptionValueByKey: ReadonlyMap<string, ProjectCustomFieldOptionValue>;
  readonly customFieldOptionsByTaskAndField: ReadonlyMap<string, readonly ProjectCustomFieldOption[]>;
  readonly dependenciesBlockingTask: ReadonlyMap<string, readonly ProjectTaskDependency[]>;
  readonly dependenciesBlockedByTask: ReadonlyMap<string, readonly ProjectTaskDependency[]>;
  readonly dependencyById: ReadonlyMap<string, ProjectTaskDependency>;
  readonly eventLinksByTask: ReadonlyMap<string, readonly ProjectTaskEventLink[]>;
  readonly eventLinksByEvent: ReadonlyMap<string, readonly ProjectTaskEventLink[]>;
  readonly eventLinkByKey: ReadonlyMap<string, ProjectTaskEventLink>;
  readonly taskChangeEventsByTask: ReadonlyMap<string, readonly ProjectTaskChangeEvent[]>;
  readonly taskChangeEventById: ReadonlyMap<string, ProjectTaskChangeEvent>;
  readonly viewPreferencesByProject: ReadonlyMap<string, readonly ProjectViewPreference[]>;
  readonly viewPreferenceByKey: ReadonlyMap<string, ProjectViewPreference>;
  readonly customEmojis: readonly ProjectCustomEmoji[];
  readonly customEmojiById: ReadonlyMap<string, ProjectCustomEmoji>;
}

const sortByOrder = compareProjectOrder;
const sortTasksBySectionOrder = compareTaskSectionOrder;
const sortTasksByStatusOrder = compareTaskStatusOrder;

/** Live rows, plus deleted rows that a task in the project still uses. */
function rowsInUse<T extends { id: string; deletedAt?: string }>(
  rows: readonly T[],
  usedIds: ReadonlyMap<string, number> | undefined,
): T[] {
  return rows.filter((row) => !row.deletedAt || usedIds?.has(row.id));
}

function append<K, V>(map: Map<K, V[]>, key: K, value: V): void {
  const values = map.get(key);
  if (values) values.push(value);
  else map.set(key, [value]);
}

function sortGroups<K, V>(map: Map<K, V[]>, compare: (a: V, b: V) => number): void {
  for (const values of map.values()) values.sort(compare);
}

export function projectPairKey(first: string, second: string): string {
  return `${first}\u0000${second}`;
}

/** Whether two input lists hold the same arrays, so a part built from them can be reused. */
function sameInputs(left: readonly unknown[], right: readonly unknown[]): boolean {
  return left.length === right.length && left.every((value, index) => value === right[index]);
}

/** Index maps built from one or more snapshot collections, rebuilt only when one of them changes. */
interface IndexPart {
  readonly inputs: readonly unknown[];
}

interface ProjectPart extends IndexPart {
  readonly activeProjects: readonly Project[];
  readonly visibleGroups: readonly ProjectGroup[];
  readonly projectById: ReadonlyMap<string, Project>;
  readonly groupById: ReadonlyMap<string, ProjectGroup>;
  readonly projectsByGroup: ReadonlyMap<string | null, readonly Project[]>;
  readonly activeProjectsByGroup: ReadonlyMap<string | null, readonly Project[]>;
}

function buildProjectPart(projects: readonly Project[], groups: readonly ProjectGroup[]): ProjectPart {
  const projectsByGroup = new Map<string | null, Project[]>();
  const activeProjectsByGroup = new Map<string | null, Project[]>();
  for (const project of projects) {
    append(projectsByGroup, project.groupId, project);
    if (project.status === "active") append(activeProjectsByGroup, project.groupId, project);
  }
  sortGroups(projectsByGroup, sortByOrder);
  sortGroups(activeProjectsByGroup, sortByOrder);
  return {
    inputs: [projects, groups],
    activeProjects: projects.filter((project) => project.status === "active").sort(sortByOrder),
    visibleGroups: [...groups].sort(sortByOrder),
    projectById: new Map(projects.map((project) => [project.id, project])),
    groupById: new Map(groups.map((group) => [group.id, group])),
    projectsByGroup,
    activeProjectsByGroup,
  };
}

interface SectionPart extends IndexPart {
  readonly sectionById: ReadonlyMap<string, ProjectSection>;
  readonly sectionsByProject: ReadonlyMap<string, readonly ProjectSection[]>;
  readonly activeSectionsByProject: ReadonlyMap<string, readonly ProjectSection[]>;
}

function buildSectionPart(sections: readonly ProjectSection[]): SectionPart {
  const sectionById = new Map<string, ProjectSection>();
  const sectionsByProject = new Map<string, ProjectSection[]>();
  const activeSectionsByProject = new Map<string, ProjectSection[]>();
  for (const section of sections) {
    sectionById.set(section.id, section);
    append(sectionsByProject, section.projectId, section);
    if (!section.archivedAt && !section.hiddenAt) append(activeSectionsByProject, section.projectId, section);
  }
  sortGroups(sectionsByProject, sortByOrder);
  sortGroups(activeSectionsByProject, sortByOrder);
  return { inputs: [sections], sectionById, sectionsByProject, activeSectionsByProject };
}

type TaskGroupField =
  | "tasksByProject"
  | "activeTasksByProject"
  | "tasksByParent"
  | "activeTasksByParent"
  | "activeTopLevelTasksBySection"
  | "activeTopLevelTasksByStatus";

/** One task grouping: the group a task belongs to, if any, and the order inside each group. */
interface TaskGrouping {
  readonly field: TaskGroupField;
  key(task: ProjectTask): string | undefined;
  readonly compare: (left: ProjectTask, right: ProjectTask) => number;
}

const TASK_GROUPINGS: readonly TaskGrouping[] = [
  { field: "tasksByProject", key: (task) => task.projectId, compare: sortTasksBySectionOrder },
  {
    field: "activeTasksByProject",
    key: (task) => (task.archivedAt ? undefined : task.projectId),
    compare: sortTasksBySectionOrder,
  },
  { field: "tasksByParent", key: (task) => task.parentTaskId || undefined, compare: sortTasksBySectionOrder },
  {
    field: "activeTasksByParent",
    key: (task) => (task.archivedAt ? undefined : task.parentTaskId || undefined),
    compare: sortTasksBySectionOrder,
  },
  {
    field: "activeTopLevelTasksBySection",
    key: (task) => (task.archivedAt || task.parentTaskId ? undefined : projectPairKey(task.projectId, task.sectionId)),
    compare: sortTasksBySectionOrder,
  },
  {
    field: "activeTopLevelTasksByStatus",
    key: (task) => (task.archivedAt || task.parentTaskId ? undefined : projectPairKey(task.projectId, task.statusId)),
    compare: sortTasksByStatusOrder,
  },
];

/**
 * Task maps, updated in place for the tasks that change between snapshots. A reader owns its part, and the previous
 * index it shared these maps with is discarded at the same time.
 */
interface TaskPart extends IndexPart, Record<TaskGroupField, Map<string, ProjectTask[]>> {
  readonly taskById: Map<string, ProjectTask>;
  readonly taskIdsByProject: Map<string, ReadonlySet<string>>;
  /** How many tasks use each status, by project. */
  readonly usedStatusIdsByProject: Map<string, Map<string, number>>;
  /** How many tasks use each priority, by project. */
  readonly usedPriorityIdsByProject: Map<string, Map<string, number>>;
  /** Changes whenever a status or priority starts or stops being used, so the status part knows to rebuild. */
  readonly usedRevision: number;
}

/** Adds `delta` uses of `id` in `projectId`, and reports whether the id started or stopped being used. */
function countUse(
  counts: Map<string, Map<string, number>>,
  projectId: string,
  id: string,
  delta: number,
): boolean {
  let projectCounts = counts.get(projectId);
  if (!projectCounts) {
    projectCounts = new Map();
    counts.set(projectId, projectCounts);
  }
  const before = projectCounts.get(id) ?? 0;
  const after = before + delta;
  if (after > 0) projectCounts.set(id, after);
  else projectCounts.delete(id);
  if (projectCounts.size === 0) counts.delete(projectId);
  return (before > 0) !== (after > 0);
}

function buildTaskPart(tasks: readonly ProjectTask[], usedRevision: number): TaskPart {
  const groups: Record<TaskGroupField, Map<string, ProjectTask[]>> = {
    tasksByProject: new Map(),
    activeTasksByProject: new Map(),
    tasksByParent: new Map(),
    activeTasksByParent: new Map(),
    activeTopLevelTasksBySection: new Map(),
    activeTopLevelTasksByStatus: new Map(),
  };
  const taskById = new Map<string, ProjectTask>();
  const taskIdsByProject = new Map<string, Set<string>>();
  const usedStatusIdsByProject = new Map<string, Map<string, number>>();
  const usedPriorityIdsByProject = new Map<string, Map<string, number>>();
  for (const task of tasks) {
    taskById.set(task.id, task);
    const projectTaskIds = taskIdsByProject.get(task.projectId);
    if (projectTaskIds) projectTaskIds.add(task.id);
    else taskIdsByProject.set(task.projectId, new Set([task.id]));
    countUse(usedStatusIdsByProject, task.projectId, task.statusId, 1);
    countUse(usedPriorityIdsByProject, task.projectId, task.priority, 1);
    for (const grouping of TASK_GROUPINGS) {
      const key = grouping.key(task);
      if (key !== undefined) append(groups[grouping.field], key, task);
    }
  }
  for (const grouping of TASK_GROUPINGS) sortGroups(groups[grouping.field], grouping.compare);
  return {
    inputs: [tasks],
    ...groups,
    taskById,
    taskIdsByProject,
    usedStatusIdsByProject,
    usedPriorityIdsByProject,
    usedRevision,
  };
}

/** Above this share of changed tasks, rebuilding the task part is cheaper than updating it. */
const TASK_REBUILD_DIVISOR = 8;
/** Below this many changed tasks, an update is always cheaper than a rebuild. */
const TASK_UPDATE_MINIMUM = 64;

/**
 * Updates the task maps for the tasks whose row changed, was added, or was removed. Unchanged rows keep their
 * identity across snapshots, so finding the changed ones compares references only, and each changed task touches a
 * constant number of map entries.
 */
function updateTaskPart(part: TaskPart, tasks: readonly ProjectTask[]): TaskPart {
  const [previousTasks] = part.inputs;
  if (previousTasks === tasks) return part;
  const updateLimit = Math.max(TASK_UPDATE_MINIMUM, tasks.length / TASK_REBUILD_DIVISOR);
  const before: ProjectTask[] = [];
  const after: ProjectTask[] = [];
  let kept = 0;
  for (const task of tasks) {
    const previous = part.taskById.get(task.id);
    if (previous) kept += 1;
    if (previous === task) continue;
    if (previous) before.push(previous);
    after.push(task);
    if (after.length > updateLimit) return buildTaskPart(tasks, part.usedRevision + 1);
  }
  // Snapshots hold each task id once, so fewer kept ids than before means some were removed.
  if (kept !== part.taskById.size) {
    const ids = new Set(tasks.map((task) => task.id));
    if (ids.size !== tasks.length) return buildTaskPart(tasks, part.usedRevision + 1);
    for (const [id, task] of part.taskById) {
      if (!ids.has(id)) before.push(task);
    }
    if (before.length > updateLimit) return buildTaskPart(tasks, part.usedRevision + 1);
  }
  if (before.length === 0 && after.length === 0) return { ...part, inputs: [tasks] };

  const changedIds = new Set([...before, ...after].map((task) => task.id));
  for (const task of before) part.taskById.delete(task.id);
  for (const task of after) part.taskById.set(task.id, task);

  const touchedProjects = new Set([...before, ...after].map((task) => task.projectId));
  for (const projectId of touchedProjects) {
    const ids = new Set(part.taskIdsByProject.get(projectId));
    for (const id of changedIds) ids.delete(id);
    for (const task of after) if (task.projectId === projectId) ids.add(task.id);
    if (ids.size > 0) part.taskIdsByProject.set(projectId, ids);
    else part.taskIdsByProject.delete(projectId);
  }

  for (const grouping of TASK_GROUPINGS) {
    const map = part[grouping.field];
    const touched = new Set<string>();
    for (const task of [...before, ...after]) {
      const key = grouping.key(task);
      if (key !== undefined) touched.add(key);
    }
    for (const key of touched) {
      const rows = (map.get(key) ?? []).filter((task) => !changedIds.has(task.id));
      for (const task of after) if (grouping.key(task) === key) rows.push(task);
      if (rows.length > 0) map.set(key, rows.sort(grouping.compare));
      else map.delete(key);
    }
  }

  let usedChanged = false;
  for (const [tasksToCount, delta] of [[before, -1], [after, 1]] as const) {
    for (const task of tasksToCount) {
      usedChanged = countUse(part.usedStatusIdsByProject, task.projectId, task.statusId, delta) || usedChanged;
      usedChanged = countUse(part.usedPriorityIdsByProject, task.projectId, task.priority, delta) || usedChanged;
    }
  }
  return { ...part, inputs: [tasks], usedRevision: usedChanged ? part.usedRevision + 1 : part.usedRevision };
}

interface StatusPart extends IndexPart {
  readonly statusById: ReadonlyMap<string, ProjectStatus>;
  readonly statusesByProject: ReadonlyMap<string, readonly ProjectStatus[]>;
  readonly taskStatusesByProject: ReadonlyMap<string, readonly ProjectStatus[]>;
  readonly defaultStatusByProject: ReadonlyMap<string, ProjectStatus>;
  readonly doneStatusByProject: ReadonlyMap<string, ProjectStatus>;
  readonly reopenStatusByProject: ReadonlyMap<string, ProjectStatus>;
  readonly prioritiesByProject: ReadonlyMap<string, readonly ProjectPriorityConfig[]>;
  readonly taskPrioritiesByProject: ReadonlyMap<string, readonly ProjectPriorityConfig[]>;
  readonly priorityById: ReadonlyMap<string, ProjectPriorityConfig>;
}

function buildStatusPart(
  statuses: readonly ProjectStatus[],
  priorities: readonly ProjectPriorityConfig[],
  tasks: TaskPart,
): StatusPart {
  const statusById = new Map<string, ProjectStatus>();
  const allStatusesByProject = new Map<string, ProjectStatus[]>();
  for (const status of statuses) {
    statusById.set(status.id, status);
    append(allStatusesByProject, status.projectId, status);
  }
  sortGroups(allStatusesByProject, sortByOrder);
  const statusesByProject = new Map<string, ProjectStatus[]>();
  const taskStatusesByProject = new Map<string, ProjectStatus[]>();
  for (const [projectId, projectStatuses] of allStatusesByProject) {
    statusesByProject.set(projectId, projectStatuses.filter((status) => !status.deletedAt));
    taskStatusesByProject.set(projectId, rowsInUse(projectStatuses, tasks.usedStatusIdsByProject.get(projectId)));
  }
  const defaultStatusByProject = new Map<string, ProjectStatus>();
  const doneStatusByProject = new Map<string, ProjectStatus>();
  const reopenStatusByProject = new Map<string, ProjectStatus>();
  for (const [projectId, projectStatuses] of statusesByProject) {
    const defaultStatus = projectStatuses.find((status) => status.name.toLowerCase() === "to do")
      ?? projectStatuses.find((status) => status.category === "not_started")
      ?? projectStatuses[0];
    const doneStatus = projectStatuses.find((status) => status.terminal);
    const reopenStatus = projectStatuses.find((status) => status.name.toLowerCase() === "to do")
      ?? projectStatuses.find((status) => !status.terminal)
      ?? projectStatuses[0];
    if (defaultStatus) defaultStatusByProject.set(projectId, defaultStatus);
    if (doneStatus) doneStatusByProject.set(projectId, doneStatus);
    if (reopenStatus) reopenStatusByProject.set(projectId, reopenStatus);
  }
  const allPrioritiesByProject = new Map<string, ProjectPriorityConfig[]>();
  const priorityById = new Map<string, ProjectPriorityConfig>();
  for (const priority of priorities) {
    priorityById.set(priority.id, priority);
    append(allPrioritiesByProject, priority.projectId, priority);
  }
  sortGroups(allPrioritiesByProject, sortByOrder);
  const prioritiesByProject = new Map<string, ProjectPriorityConfig[]>();
  const taskPrioritiesByProject = new Map<string, ProjectPriorityConfig[]>();
  for (const [projectId, projectPriorities] of allPrioritiesByProject) {
    prioritiesByProject.set(projectId, projectPriorities.filter((priority) => !priority.deletedAt));
    taskPrioritiesByProject.set(
      projectId,
      rowsInUse(projectPriorities, tasks.usedPriorityIdsByProject.get(projectId)),
    );
  }
  return {
    inputs: [statuses, priorities, tasks.usedRevision],
    statusById,
    statusesByProject,
    taskStatusesByProject,
    defaultStatusByProject,
    doneStatusByProject,
    reopenStatusByProject,
    prioritiesByProject,
    taskPrioritiesByProject,
    priorityById,
  };
}

interface ChecklistPart extends IndexPart {
  readonly checklistItemsByTask: ReadonlyMap<string, readonly ProjectChecklistItem[]>;
  readonly checklistItemById: ReadonlyMap<string, ProjectChecklistItem>;
}

function buildChecklistPart(items: readonly ProjectChecklistItem[]): ChecklistPart {
  const checklistItemsByTask = new Map<string, ProjectChecklistItem[]>();
  const checklistItemById = new Map<string, ProjectChecklistItem>();
  for (const item of items) {
    checklistItemById.set(item.id, item);
    append(checklistItemsByTask, item.taskId, item);
  }
  sortGroups(checklistItemsByTask, sortByOrder);
  return { inputs: [items], checklistItemsByTask, checklistItemById };
}

interface TagPart extends IndexPart {
  readonly tagById: ReadonlyMap<string, ProjectTag>;
  readonly tagsByProject: ReadonlyMap<string, readonly ProjectTag[]>;
  readonly tagByProjectAndName: ReadonlyMap<string, ProjectTag>;
  readonly taskTagLinksByTask: ReadonlyMap<string, readonly ProjectTaskTagLink[]>;
  readonly taskTagLinkByKey: ReadonlyMap<string, ProjectTaskTagLink>;
  readonly tagsByTask: ReadonlyMap<string, readonly ProjectTag[]>;
  unlinkedTagsForTask(task: ProjectTask): readonly ProjectTag[];
}

function buildTagPart(tags: readonly ProjectTag[], links: readonly ProjectTaskTagLink[]): TagPart {
  const tagById = new Map<string, ProjectTag>();
  const tagsByProject = new Map<string, ProjectTag[]>();
  const tagByProjectAndName = new Map<string, ProjectTag>();
  for (const tag of tags) {
    tagById.set(tag.id, tag);
    append(tagsByProject, tag.projectId, tag);
    const nameKey = projectPairKey(tag.projectId, tag.name.trim().toLowerCase());
    if (!tagByProjectAndName.has(nameKey)) tagByProjectAndName.set(nameKey, tag);
  }
  sortGroups(tagsByProject, sortByOrder);
  const taskTagLinksByTask = new Map<string, ProjectTaskTagLink[]>();
  const taskTagLinkByKey = new Map<string, ProjectTaskTagLink>();
  for (const link of links) {
    taskTagLinkByKey.set(projectPairKey(link.taskId, link.tagId), link);
    append(taskTagLinksByTask, link.taskId, link);
  }
  const tagsByTask = new Map<string, ProjectTag[]>();
  for (const [taskId, taskLinks] of taskTagLinksByTask) {
    const taskTags = taskLinks.flatMap((link) => {
      const tag = tagById.get(link.tagId);
      return tag ? [tag] : [];
    });
    taskTags.sort(sortByOrder);
    tagsByTask.set(taskId, taskTags);
  }
  // Keyed by project too, because a task row can move to another project while the tags stay the same.
  const unlinkedTagsByTask = new Map<string, readonly ProjectTag[]>();
  const unlinkedTagsForTask = (task: ProjectTask): readonly ProjectTag[] => {
    const key = projectPairKey(task.id, task.projectId);
    const existing = unlinkedTagsByTask.get(key);
    if (existing) return existing;
    const linkedTagIds = new Set((taskTagLinksByTask.get(task.id) ?? []).map((link) => link.tagId));
    const unlinked = (tagsByProject.get(task.projectId) ?? []).filter((tag) => !linkedTagIds.has(tag.id));
    unlinkedTagsByTask.set(key, unlinked);
    return unlinked;
  };
  return {
    inputs: [tags, links],
    tagById,
    tagsByProject,
    tagByProjectAndName,
    taskTagLinksByTask,
    taskTagLinkByKey,
    tagsByTask,
    unlinkedTagsForTask,
  };
}

interface PeoplePart extends IndexPart {
  readonly taskPeopleByTaskRole: ReadonlyMap<string, readonly ProjectTaskPerson[]>;
}

interface CustomFieldPart extends IndexPart {
  readonly customFieldById: ReadonlyMap<string, ProjectCustomField>;
  readonly customFieldsByProject: ReadonlyMap<string, readonly ProjectCustomField[]>;
  readonly customFieldByProjectAndName: ReadonlyMap<string, ProjectCustomField>;
  readonly customFieldOptionsByField: ReadonlyMap<string, readonly ProjectCustomFieldOption[]>;
  readonly customFieldOptionById: ReadonlyMap<string, ProjectCustomFieldOption>;
  readonly customFieldOptionByFieldAndName: ReadonlyMap<string, ProjectCustomFieldOption>;
  readonly customFieldValueByTaskAndField: ReadonlyMap<string, ProjectCustomFieldValue>;
  readonly customFieldOptionIdsByTaskAndField: ReadonlyMap<string, ReadonlySet<string>>;
  readonly customFieldOptionValueByKey: ReadonlyMap<string, ProjectCustomFieldOptionValue>;
  readonly customFieldOptionsByTaskAndField: ReadonlyMap<string, readonly ProjectCustomFieldOption[]>;
}

function buildCustomFieldPart(
  fields: readonly ProjectCustomField[],
  options: readonly ProjectCustomFieldOption[],
  values: readonly ProjectCustomFieldValue[],
  optionValues: readonly ProjectCustomFieldOptionValue[],
): CustomFieldPart {
  const customFieldById = new Map<string, ProjectCustomField>();
  const customFieldsByProject = new Map<string, ProjectCustomField[]>();
  const customFieldByProjectAndName = new Map<string, ProjectCustomField>();
  for (const field of fields) {
    customFieldById.set(field.id, field);
    append(customFieldsByProject, field.projectId, field);
    const nameKey = projectPairKey(field.projectId, field.name.trim().toLowerCase());
    if (!customFieldByProjectAndName.has(nameKey)) customFieldByProjectAndName.set(nameKey, field);
  }
  sortGroups(customFieldsByProject, sortByOrder);
  const customFieldOptionsByField = new Map<string, ProjectCustomFieldOption[]>();
  const customFieldOptionById = new Map<string, ProjectCustomFieldOption>();
  const customFieldOptionByFieldAndName = new Map<string, ProjectCustomFieldOption>();
  for (const option of options) {
    customFieldOptionById.set(option.id, option);
    append(customFieldOptionsByField, option.fieldId, option);
    const nameKey = projectPairKey(option.fieldId, option.name.trim().toLowerCase());
    if (!customFieldOptionByFieldAndName.has(nameKey)) {
      customFieldOptionByFieldAndName.set(nameKey, option);
    }
  }
  sortGroups(customFieldOptionsByField, sortByOrder);
  const customFieldValueByTaskAndField = new Map<string, ProjectCustomFieldValue>();
  for (const value of values) {
    customFieldValueByTaskAndField.set(projectPairKey(value.taskId, value.fieldId), value);
  }
  const customFieldOptionIdsByTaskAndField = new Map<string, Set<string>>();
  const customFieldOptionValueByKey = new Map<string, ProjectCustomFieldOptionValue>();
  for (const value of optionValues) {
    const key = projectPairKey(value.taskId, value.fieldId);
    const optionIds = customFieldOptionIdsByTaskAndField.get(key);
    if (optionIds) optionIds.add(value.optionId);
    else customFieldOptionIdsByTaskAndField.set(key, new Set([value.optionId]));
    customFieldOptionValueByKey.set(projectPairKey(key, value.optionId), value);
  }
  const customFieldOptionsByTaskAndField = new Map<string, ProjectCustomFieldOption[]>();
  for (const [key, optionIds] of customFieldOptionIdsByTaskAndField) {
    const fieldId = key.slice(key.indexOf("\u0000") + 1);
    customFieldOptionsByTaskAndField.set(
      key,
      (customFieldOptionsByField.get(fieldId) ?? []).filter((option) => optionIds.has(option.id)),
    );
  }
  return {
    inputs: [fields, options, values, optionValues],
    customFieldById,
    customFieldsByProject,
    customFieldByProjectAndName,
    customFieldOptionsByField,
    customFieldOptionById,
    customFieldOptionByFieldAndName,
    customFieldValueByTaskAndField,
    customFieldOptionIdsByTaskAndField,
    customFieldOptionValueByKey,
    customFieldOptionsByTaskAndField,
  };
}

interface RelationPart extends IndexPart {
  readonly dependenciesBlockingTask: ReadonlyMap<string, readonly ProjectTaskDependency[]>;
  readonly dependenciesBlockedByTask: ReadonlyMap<string, readonly ProjectTaskDependency[]>;
  readonly dependencyById: ReadonlyMap<string, ProjectTaskDependency>;
  readonly eventLinksByTask: ReadonlyMap<string, readonly ProjectTaskEventLink[]>;
  readonly eventLinksByEvent: ReadonlyMap<string, readonly ProjectTaskEventLink[]>;
  readonly eventLinkByKey: ReadonlyMap<string, ProjectTaskEventLink>;
}

function buildRelationPart(
  dependencies: readonly ProjectTaskDependency[],
  eventLinks: readonly ProjectTaskEventLink[],
): RelationPart {
  const dependenciesBlockingTask = new Map<string, ProjectTaskDependency[]>();
  const dependenciesBlockedByTask = new Map<string, ProjectTaskDependency[]>();
  const dependencyById = new Map<string, ProjectTaskDependency>();
  for (const dependency of dependencies) {
    dependencyById.set(dependency.id, dependency);
    append(dependenciesBlockingTask, dependency.blockedTaskId, dependency);
    append(dependenciesBlockedByTask, dependency.blockingTaskId, dependency);
  }
  const eventLinksByTask = new Map<string, ProjectTaskEventLink[]>();
  const eventLinksByEvent = new Map<string, ProjectTaskEventLink[]>();
  const eventLinkByKey = new Map<string, ProjectTaskEventLink>();
  for (const link of eventLinks) {
    eventLinkByKey.set(projectPairKey(link.taskId, link.eventId), link);
    append(eventLinksByTask, link.taskId, link);
    append(eventLinksByEvent, link.eventId, link);
  }
  return {
    inputs: [dependencies, eventLinks],
    dependenciesBlockingTask,
    dependenciesBlockedByTask,
    dependencyById,
    eventLinksByTask,
    eventLinksByEvent,
    eventLinkByKey,
  };
}

interface HistoryPart extends IndexPart {
  readonly taskChangeEventsByTask: ReadonlyMap<string, readonly ProjectTaskChangeEvent[]>;
  readonly taskChangeEventById: ReadonlyMap<string, ProjectTaskChangeEvent>;
}

function buildHistoryPart(events: readonly ProjectTaskChangeEvent[]): HistoryPart {
  const taskChangeEventsByTask = new Map<string, ProjectTaskChangeEvent[]>();
  const taskChangeEventById = new Map<string, ProjectTaskChangeEvent>();
  for (const event of events) {
    taskChangeEventById.set(event.id, event);
    append(taskChangeEventsByTask, event.taskId, event);
  }
  sortGroups(taskChangeEventsByTask, (a, b) => b.occurredAt.localeCompare(a.occurredAt));
  return { inputs: [events], taskChangeEventsByTask, taskChangeEventById };
}

interface PreferencePart extends IndexPart {
  readonly viewPreferencesByProject: ReadonlyMap<string, readonly ProjectViewPreference[]>;
  readonly viewPreferenceByKey: ReadonlyMap<string, ProjectViewPreference>;
  readonly customEmojis: readonly ProjectCustomEmoji[];
  readonly customEmojiById: ReadonlyMap<string, ProjectCustomEmoji>;
}

function buildPreferencePart(
  preferences: readonly ProjectViewPreference[],
  customEmojis: readonly ProjectCustomEmoji[],
): PreferencePart {
  const viewPreferencesByProject = new Map<string, ProjectViewPreference[]>();
  const viewPreferenceByKey = new Map<string, ProjectViewPreference>();
  for (const preference of preferences) {
    viewPreferenceByKey.set(
      projectPairKey(projectPairKey(preference.projectId, preference.viewId), preference.preferenceKey),
      preference,
    );
    append(viewPreferencesByProject, preference.projectId, preference);
  }
  return {
    inputs: [preferences, customEmojis],
    viewPreferencesByProject,
    viewPreferenceByKey,
    customEmojis,
    customEmojiById: new Map(customEmojis.map((emoji) => [emoji.id, emoji])),
  };
}

/** Every part of one index, each kept until a collection it reads changes. */
interface IndexParts {
  readonly projects: ProjectPart;
  readonly sections: SectionPart;
  readonly tasks: TaskPart;
  readonly statuses: StatusPart;
  readonly checklist: ChecklistPart;
  readonly tags: TagPart;
  readonly people: PeoplePart;
  readonly customFields: CustomFieldPart;
  readonly relations: RelationPart;
  readonly history: HistoryPart;
  readonly preferences: PreferencePart;
}

/** Reuses `previous` when it was built from `inputs`, and builds the part otherwise. */
function reuse<T extends IndexPart>(previous: T | undefined, inputs: readonly unknown[], build: () => T): T {
  return previous && sameInputs(previous.inputs, inputs) ? previous : build();
}

/** Builds the parts of `source`, reusing or updating the ones of `previous` whose collections allow it. */
function indexParts(source: ProjectsSnapshot, previous?: IndexParts): IndexParts {
  const tasks = previous ? updateTaskPart(previous.tasks, source.tasks) : buildTaskPart(source.tasks, 0);
  return {
    projects: reuse(previous?.projects, [source.projects, source.groups], () =>
      buildProjectPart(source.projects, source.groups)),
    sections: reuse(previous?.sections, [source.sections], () => buildSectionPart(source.sections)),
    tasks,
    statuses: reuse(previous?.statuses, [source.statuses, source.priorities, tasks.usedRevision], () =>
      buildStatusPart(source.statuses, source.priorities, tasks)),
    checklist: reuse(previous?.checklist, [source.checklistItems], () => buildChecklistPart(source.checklistItems)),
    tags: reuse(previous?.tags, [source.tags, source.taskTagLinks], () =>
      buildTagPart(source.tags, source.taskTagLinks)),
    people: reuse(previous?.people, [source.taskPeople], () => ({
      inputs: [source.taskPeople],
      taskPeopleByTaskRole: peopleByTaskRole(source.taskPeople),
    })),
    customFields: reuse(
      previous?.customFields,
      [source.customFields, source.customFieldOptions, source.customFieldValues, source.customFieldOptionValues],
      () => buildCustomFieldPart(
        source.customFields,
        source.customFieldOptions,
        source.customFieldValues,
        source.customFieldOptionValues,
      ),
    ),
    relations: reuse(previous?.relations, [source.dependencies, source.eventLinks], () =>
      buildRelationPart(source.dependencies, source.eventLinks)),
    history: reuse(previous?.history, [source.taskChangeEvents], () => buildHistoryPart(source.taskChangeEvents)),
    preferences: reuse(previous?.preferences, [source.viewPreferences, source.customEmojis], () =>
      buildPreferencePart(source.viewPreferences, source.customEmojis)),
  };
}

function assembleIndex(source: ProjectsSnapshot, parts: IndexParts): ProjectLoadedDataIndex {
  const { projects, sections, tasks, statuses, checklist, tags, people, customFields, relations, history } = parts;
  return {
    source,
    activeProjects: projects.activeProjects,
    visibleGroups: projects.visibleGroups,
    projectById: projects.projectById,
    groupById: projects.groupById,
    projectsByGroup: projects.projectsByGroup,
    activeProjectsByGroup: projects.activeProjectsByGroup,
    sectionById: sections.sectionById,
    sectionsByProject: sections.sectionsByProject,
    activeSectionsByProject: sections.activeSectionsByProject,
    statusById: statuses.statusById,
    statusesByProject: statuses.statusesByProject,
    taskStatusesByProject: statuses.taskStatusesByProject,
    defaultStatusByProject: statuses.defaultStatusByProject,
    doneStatusByProject: statuses.doneStatusByProject,
    reopenStatusByProject: statuses.reopenStatusByProject,
    prioritiesByProject: statuses.prioritiesByProject,
    taskPrioritiesByProject: statuses.taskPrioritiesByProject,
    priorityById: statuses.priorityById,
    taskById: tasks.taskById,
    taskIdsByProject: tasks.taskIdsByProject,
    tasksByProject: tasks.tasksByProject,
    activeTasksByProject: tasks.activeTasksByProject,
    tasksByParent: tasks.tasksByParent,
    activeTasksByParent: tasks.activeTasksByParent,
    activeTopLevelTasksBySection: tasks.activeTopLevelTasksBySection,
    activeTopLevelTasksByStatus: tasks.activeTopLevelTasksByStatus,
    checklistItemsByTask: checklist.checklistItemsByTask,
    checklistItemById: checklist.checklistItemById,
    tagById: tags.tagById,
    tagsByProject: tags.tagsByProject,
    tagByProjectAndName: tags.tagByProjectAndName,
    taskTagLinksByTask: tags.taskTagLinksByTask,
    taskTagLinkByKey: tags.taskTagLinkByKey,
    tagsByTask: tags.tagsByTask,
    unlinkedTagsForTask: tags.unlinkedTagsForTask,
    taskPeopleByTaskRole: people.taskPeopleByTaskRole,
    customFieldById: customFields.customFieldById,
    customFieldsByProject: customFields.customFieldsByProject,
    customFieldByProjectAndName: customFields.customFieldByProjectAndName,
    customFieldOptionsByField: customFields.customFieldOptionsByField,
    customFieldOptionById: customFields.customFieldOptionById,
    customFieldOptionByFieldAndName: customFields.customFieldOptionByFieldAndName,
    customFieldValueByTaskAndField: customFields.customFieldValueByTaskAndField,
    customFieldOptionIdsByTaskAndField: customFields.customFieldOptionIdsByTaskAndField,
    customFieldOptionValueByKey: customFields.customFieldOptionValueByKey,
    customFieldOptionsByTaskAndField: customFields.customFieldOptionsByTaskAndField,
    dependenciesBlockingTask: relations.dependenciesBlockingTask,
    dependenciesBlockedByTask: relations.dependenciesBlockedByTask,
    dependencyById: relations.dependencyById,
    eventLinksByTask: relations.eventLinksByTask,
    eventLinksByEvent: relations.eventLinksByEvent,
    eventLinkByKey: relations.eventLinkByKey,
    taskChangeEventsByTask: history.taskChangeEventsByTask,
    taskChangeEventById: history.taskChangeEventById,
    viewPreferencesByProject: parts.preferences.viewPreferencesByProject,
    viewPreferenceByKey: parts.preferences.viewPreferenceByKey,
    customEmojis: parts.preferences.customEmojis,
    customEmojiById: parts.preferences.customEmojiById,
  };
}

/** Builds every lookup needed by selectors from only the collections present in one snapshot. */
export function buildProjectLoadedDataIndex(source: ProjectsSnapshot): ProjectLoadedDataIndex {
  return assembleIndex(source, indexParts(source));
}

export interface ProjectLoadedDataIndexReader {
  read(source: ProjectsSnapshot): ProjectLoadedDataIndex;
}

/**
 * Creates a last-snapshot cache suitable for one store instance. A new snapshot rebuilds only the parts whose
 * collections changed, and updates the task maps for the changed tasks, so the index it returned for the previous
 * snapshot must not be read after a newer one.
 */
export function createProjectLoadedDataIndexReader(
  onBuild?: (source: ProjectsSnapshot) => void,
): ProjectLoadedDataIndexReader {
  let previousSource: ProjectsSnapshot | undefined;
  let previousParts: IndexParts | undefined;
  let previousIndex: ProjectLoadedDataIndex | undefined;
  return {
    read(source) {
      if (source !== previousSource || !previousIndex) {
        previousParts = indexParts(source, previousParts);
        previousSource = source;
        previousIndex = assembleIndex(source, previousParts);
        onBuild?.(source);
      }
      return previousIndex;
    },
  };
}

const snapshotIndexes = new WeakMap<ProjectsSnapshot, ProjectLoadedDataIndex>();

/** Resolves an existing index or builds one cached by snapshot identity. */
export function projectLoadedDataIndex(
  source: ProjectLoadedDataIndexSource,
): ProjectLoadedDataIndex {
  if ("source" in source) return source;
  const existing = snapshotIndexes.get(source);
  if (existing) return existing;
  const index = buildProjectLoadedDataIndex(source);
  snapshotIndexes.set(source, index);
  return index;
}

/** People grouped by task and role, each group in the order its people were added. */
function peopleByTaskRole(people: readonly ProjectTaskPerson[]): Map<string, ProjectTaskPerson[]> {
  const byTask = new Map<string, ProjectTaskPerson[]>();
  for (const person of people) append(byTask, projectPairKey(person.taskId, person.role), person);
  for (const rows of byTask.values()) {
    rows.sort((left, right) =>
      left.createdAt.localeCompare(right.createdAt) || left.participantId.localeCompare(right.participantId));
  }
  return byTask;
}
