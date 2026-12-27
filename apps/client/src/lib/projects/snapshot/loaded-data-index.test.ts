import { describe, expect, it, vi } from "vitest";
import {
  buildProjectLoadedDataIndex,
  createProjectLoadedDataIndexReader,
  type ProjectLoadedDataIndex,
} from "./loaded-data-index";
import * as indexed from "./queries";
import { applyProjectMutation } from "./mutations";
import { TASK_LIST_COLUMNS_PREFERENCE_KEY } from "$lib/projects/tasks/list-columns";
import { createProjectStoreSelectors } from "$lib/stores/projects/selectors";
import type {
  Project,
  ProjectsSnapshot,
  ProjectTask,
  ProjectTaskPersonRole,
} from "$lib/projects/types";

const createdAt = "2026-07-11T00:00:00.000Z";
const updatedAt = "2026-07-11T01:00:00.000Z";

function emptySnapshot(): ProjectsSnapshot {
  return {
    groups: [], projects: [], eventDefaults: [], sections: [], statuses: [], priorities: [], tasks: [],
    checklistItems: [], tags: [], taskTagLinks: [], taskPeople: [], customFields: [], customFieldOptions: [],
    customFieldValues: [], customFieldOptionValues: [], dependencies: [], eventLinks: [],
    taskChangeEvents: [], viewPreferences: [], views: [], customEmojis: [],
  };
}

function project(id: string, groupId: string, status: Project["status"], orderKey: string): Project {
  return {
    id, groupId, name: id, orderKey, status,
    defaultEventName: null, defaultEventTimeMode: "timed", defaultEventDurationMinutes: null,
    defaultPomodoroMode: "preset", defaultIdleSettingsSource: "global",
    defaultIdlePauseEnabled: true, defaultIdleThresholdMinutes: 5, createdAt, updatedAt,
  };
}

function task(
  id: string,
  projectId: string,
  sectionId: string,
  statusId: string,
  order: number,
  parentTaskId?: string,
  archivedAt?: string,
): ProjectTask {
  return {
    id, projectId, sectionId, statusId, parentTaskId, archivedAt, title: id, description: "",
    priority: "none", taskType: "task", sectionOrderKey: String(order).padStart(6, "0"), statusOrderKey: String(order * 2).padStart(6, "0"),
    milestone: false, createdAt: `${createdAt.slice(0, -5)}${String(order % 1000).padStart(3, "0")}Z`, updatedAt,
  };
}

function nestedFixture(): ProjectsSnapshot {
  return {
    groups: [
      { id: "group-b", name: "B", orderKey: "2000", collapsed: false, createdAt, updatedAt },
      { id: "group-a", name: "A", orderKey: "1000", collapsed: false, createdAt, updatedAt },
    ],
    projects: [
      project("project-b", "group-a", "archived", "0500"),
      project("project-a", "group-a", "active", "2000"),
      project("project-c", "group-b", "active", "1000"),
    ],
    eventDefaults: [],
    sections: [
      { id: "section-hidden", projectId: "project-a", name: "Hidden", orderKey: "0500", collapsed: false, hiddenAt: updatedAt, createdAt, updatedAt },
      { id: "section-b", projectId: "project-a", name: "Later", orderKey: "2000", collapsed: false, createdAt, updatedAt },
      { id: "section-a", projectId: "project-a", name: "First", orderKey: "1000", collapsed: false, createdAt, updatedAt },
    ],
    statuses: [
      { id: "status-done", projectId: "project-a", name: "Done", category: "done", color: 2, orderKey: "2000", terminal: true, createdAt, updatedAt },
      { id: "status-todo", projectId: "project-a", name: "To do", category: "not_started", color: 1, orderKey: "1000", terminal: false, createdAt, updatedAt },
      { id: "status-retired", projectId: "project-a", name: "Retired", category: "not_started", color: 3, orderKey: "0500", terminal: false, deletedAt: updatedAt, createdAt, updatedAt },
      { id: "status-gone", projectId: "project-a", name: "Gone", category: "done", color: 4, orderKey: "0400", terminal: true, deletedAt: updatedAt, createdAt, updatedAt },
    ],
    priorities: [
      { id: "priority-b", projectId: "project-a", name: "Low", color: 2, orderKey: "2000", createdAt, updatedAt },
      { id: "priority-a", projectId: "project-a", name: "High", color: 1, orderKey: "1000", createdAt, updatedAt },
      { id: "priority-retired", projectId: "project-a", name: "Retired", color: 3, orderKey: "0500", deletedAt: updatedAt, createdAt, updatedAt },
      { id: "priority-gone", projectId: "project-a", name: "Gone", color: 4, orderKey: "0400", deletedAt: updatedAt, createdAt, updatedAt },
    ],
    tasks: [
      { ...task("task-retired", "project-a", "section-b", "status-retired", 4000), priority: "priority-retired" },
      task("task-child-b", "project-a", "section-a", "status-todo", 3000, "task-parent"),
      task("task-archived", "project-a", "section-a", "status-todo", 500, undefined, updatedAt),
      task("task-parent", "project-a", "section-a", "status-todo", 1000),
      task("task-child-a", "project-a", "section-a", "status-done", 2000, "task-parent"),
      task("task-other", "project-c", "section-other", "status-other", 1000),
    ],
    checklistItems: [
      { id: "item-b", taskId: "task-parent", title: "B", orderKey: "2000", createdAt, updatedAt },
      { id: "item-a", taskId: "task-parent", title: "A", orderKey: "1000", createdAt, updatedAt },
    ],
    tags: [
      { id: "tag-b", projectId: "project-a", name: "Beta", orderKey: "2000", createdAt, updatedAt },
      { id: "tag-a", projectId: "project-a", name: "Alpha", orderKey: "1000", createdAt, updatedAt },
    ],
    taskTagLinks: [{ taskId: "task-parent", tagId: "tag-b", createdAt }],
    taskPeople: [],
    customFields: [
      { id: "field-b", projectId: "project-a", name: "Text", fieldType: "text", orderKey: "2000", icon: null, createdAt, updatedAt },
      { id: "field-a", projectId: "project-a", name: "Choice", fieldType: "select", orderKey: "1000", icon: null, createdAt, updatedAt },
    ],
    customFieldOptions: [
      { id: "option-b", fieldId: "field-a", name: "B", orderKey: "2000", createdAt, updatedAt },
      { id: "option-a", fieldId: "field-a", name: "A", orderKey: "1000", createdAt, updatedAt },
    ],
    customFieldValues: [{ taskId: "task-parent", fieldId: "field-b", textValue: "value", personEntries: [], updatedAt }],
    customFieldOptionValues: [{ taskId: "task-parent", fieldId: "field-a", optionId: "option-b" }],
    dependencies: [{ id: "dependency-a", blockingTaskId: "task-child-a", blockedTaskId: "task-parent", dependencyType: "blocks", createdAt }],
    eventLinks: [{ taskId: "task-parent", eventId: "event-a", linkKind: "scheduled", createdAt }],
    taskChangeEvents: [
      { id: "change-old", taskId: "task-parent", eventType: "updated", occurredAt: createdAt },
      { id: "change-new", taskId: "task-parent", eventType: "updated", occurredAt: updatedAt },
    ],
    viewPreferences: [{
      projectId: "project-a", viewId: "view-a-list", preferenceKey: TASK_LIST_COLUMNS_PREFERENCE_KEY,
      preferenceValue: JSON.stringify(["status", "custom:field-a"]), updatedAt,
    }],
    views: [{ id: "view-a-list", projectId: "project-a", viewType: "list", orderKey: "1000", createdAt, updatedAt }],
    customEmojis: [{ id: "emoji-a", name: "Focus", assetPath: "project-icons/a.png", orderKey: "3000", createdAt, updatedAt }],
  };
}

function archivedFixture(): ProjectsSnapshot {
  const fixture = nestedFixture();
  return {
    ...fixture,
    projects: fixture.projects.map((value) => ({ ...value, status: "archived" })),
    tasks: fixture.tasks.map((value) => ({ ...value, archivedAt: updatedAt })),
  };
}

function paginatedFixture(): ProjectsSnapshot {
  const fixture = nestedFixture();
  const visibleTaskIds = new Set(["task-parent", "task-child-b"]);
  return {
    ...fixture,
    tasks: fixture.tasks.filter((value) => visibleTaskIds.has(value.id)),
    checklistItems: [],
    taskChangeEvents: [],
  };
}

function denseFixture(count = 2_000): ProjectsSnapshot {
  const fixture = nestedFixture();
  return {
    ...fixture,
    tasks: Array.from({ length: count }, (_, index) =>
      task(`dense-${index}`, "project-a", index % 2 === 0 ? "section-a" : "section-b", index % 3 === 0 ? "status-done" : "status-todo", index + 1)
    ),
    checklistItems: [], taskTagLinks: [], taskPeople: [], customFieldValues: [], customFieldOptionValues: [],
    dependencies: [], eventLinks: [], taskChangeEvents: [],
  };
}

/** Reference ordering: code-unit comparison of the key, then of the id, never locale collation. */
function keyThenId(leftKey: string, leftId: string, rightKey: string, rightId: string): number {
  if (leftKey !== rightKey) return leftKey < rightKey ? -1 : 1;
  if (leftId !== rightId) return leftId < rightId ? -1 : 1;
  return 0;
}

const byOrder = <T extends { id: string; orderKey: string }>(a: T, b: T) => keyThenId(a.orderKey, a.id, b.orderKey, b.id);
const bySectionOrder = (a: ProjectTask, b: ProjectTask) => keyThenId(a.sectionOrderKey, a.id, b.sectionOrderKey, b.id);
const byStatusOrder = (a: ProjectTask, b: ProjectTask) => keyThenId(a.statusOrderKey, a.id, b.statusOrderKey, b.id);

function ids(values: readonly { id: string }[]): string[] {
  return values.map((value) => value.id);
}


function compareEverySelector(snapshot: ProjectsSnapshot): void {
  const projectId = "project-a";
  const groupId = "group-a";
  const taskId = "task-parent";
  const fieldId = "field-a";
  const activeProjects = snapshot.projects.filter((value) => value.status === "active").sort(byOrder);
  const activeSections = snapshot.sections.filter((value) => value.projectId === projectId && !value.archivedAt && !value.hiddenAt).sort(byOrder);
  const allStatuses = snapshot.statuses.filter((value) => value.projectId === projectId).sort(byOrder);
  const statuses = allStatuses.filter((value) => !value.deletedAt);
  const allPriorities = snapshot.priorities.filter((value) => value.projectId === projectId).sort(byOrder);
  const priorities = allPriorities.filter((value) => !value.deletedAt);
  const projectTasks = snapshot.tasks.filter((value) => value.projectId === projectId);
  const usedStatusIds = new Set(projectTasks.map((value) => value.statusId));
  const usedPriorityIds = new Set(projectTasks.map((value) => value.priority));
  const activeTasks = snapshot.tasks.filter((value) => value.projectId === projectId && !value.archivedAt).sort(bySectionOrder);
  const allTasks = snapshot.tasks.filter((value) => value.projectId === projectId).sort(bySectionOrder);
  const sectionTasks = snapshot.tasks.filter((value) => value.projectId === projectId && value.sectionId === "section-a" && !value.parentTaskId && !value.archivedAt).sort(bySectionOrder);
  const statusTasks = snapshot.tasks.filter((value) => value.projectId === projectId && value.statusId === "status-todo" && !value.parentTaskId && !value.archivedAt).sort(byStatusOrder);
  const subtasks = snapshot.tasks.filter((value) => value.parentTaskId === taskId && !value.archivedAt).sort(bySectionOrder);
  const allSubtasks = snapshot.tasks.filter((value) => value.parentTaskId === taskId).sort(bySectionOrder);
  const projects = snapshot.projects.filter((value) => value.groupId === groupId).sort(byOrder);
  const projectTags = snapshot.tags.filter((value) => value.projectId === projectId).sort(byOrder);
  const taskLinks = snapshot.taskTagLinks.filter((value) => value.taskId === taskId);
  const linkedTagIds = new Set(taskLinks.map((value) => value.tagId));
  const fields = snapshot.customFields.filter((value) => value.projectId === projectId).sort(byOrder);
  const options = snapshot.customFieldOptions.filter((value) => value.fieldId === fieldId).sort(byOrder);
  const selectedOptionIds = new Set(snapshot.customFieldOptionValues.filter((value) => value.taskId === taskId && value.fieldId === fieldId).map((value) => value.optionId));
  const history = snapshot.taskChangeEvents.filter((value) => value.taskId === taskId).sort((a, b) => b.occurredAt.localeCompare(a.occurredAt));

  expect(ids(indexed.activeProjects(snapshot))).toEqual(ids(activeProjects));
  expect(indexed.firstProjectId(snapshot)).toBe(activeProjects[0]?.id ?? snapshot.projects[0]?.id ?? null);
  expect(indexed.projectById(snapshot, projectId)).toBe(snapshot.projects.find((value) => value.id === projectId));
  expect(indexed.groupById(snapshot, groupId)).toBe(snapshot.groups.find((value) => value.id === groupId));
  expect(ids(indexed.sectionsForProject(snapshot, projectId))).toEqual(ids(activeSections));
  expect(ids(indexed.sectionsForProjectIncludingInactive(snapshot, projectId))).toEqual(ids(snapshot.sections.filter((value) => value.projectId === projectId).sort(byOrder)));
  expect(ids(indexed.statusesForProject(snapshot, projectId))).toEqual(ids(statuses));
  expect(ids(indexed.prioritiesForProject(snapshot, projectId))).toEqual(ids(priorities));
  expect(ids(indexed.taskStatusesForProject(snapshot, projectId))).toEqual(ids(allStatuses.filter((value) => !value.deletedAt || usedStatusIds.has(value.id))));
  expect(ids(indexed.taskPrioritiesForProject(snapshot, projectId))).toEqual(ids(allPriorities.filter((value) => !value.deletedAt || usedPriorityIds.has(value.id))));
  expect(ids(indexed.tasksForProject(snapshot, projectId))).toEqual(ids(activeTasks));
  expect(ids(indexed.tasksForProjectIncludingArchived(snapshot, projectId))).toEqual(ids(allTasks));
  expect(ids(indexed.topLevelTasksForSection(snapshot, projectId, "section-a"))).toEqual(ids(sectionTasks));
  expect(ids(indexed.topLevelTasksForStatus(snapshot, projectId, "status-todo"))).toEqual(ids(statusTasks));
  expect(ids(indexed.subtasksForTask(snapshot, taskId))).toEqual(ids(subtasks));
  expect(ids(indexed.subtasksForTaskIncludingArchived(snapshot, taskId))).toEqual(ids(allSubtasks));
  expect(ids(indexed.projectsForGroup(snapshot, groupId))).toEqual(ids(projects.filter((value) => value.status === "active")));
  expect(ids(indexed.projectsForGroupIncludingInactive(snapshot, groupId))).toEqual(ids(projects));
  expect(ids(indexed.visibleGroups(snapshot))).toEqual(ids([...snapshot.groups].sort(byOrder)));
  expect(indexed.defaultSection(snapshot, projectId)).toBe(activeSections[0]);
  expect(indexed.defaultStatus(snapshot, projectId)).toBe(statuses.find((value) => value.name.toLowerCase() === "to do") ?? statuses.find((value) => value.category === "not_started") ?? statuses[0]);
  expect(indexed.doneStatus(snapshot, projectId)).toBe(statuses.find((value) => value.terminal));
  expect(indexed.reopenStatus(snapshot, projectId)).toBe(statuses.find((value) => value.name.toLowerCase() === "to do") ?? statuses.find((value) => !value.terminal) ?? statuses[0]);
  expect(indexed.statusById(snapshot, "status-todo")).toBe(snapshot.statuses.find((value) => value.id === "status-todo"));
  expect(indexed.taskById(snapshot, taskId)).toBe(snapshot.tasks.find((value) => value.id === taskId));
  expect(indexed.eventLinksForTask(snapshot, taskId)).toEqual(snapshot.eventLinks.filter((value) => value.taskId === taskId));
  expect(indexed.eventLinksForEvent(snapshot, "event-a")).toEqual(snapshot.eventLinks.filter((value) => value.eventId === "event-a"));
  expect(indexed.taskChangeEventsForTask(snapshot, taskId)).toEqual(history);
  expect(ids(indexed.checklistItemsForTask(snapshot, taskId))).toEqual(ids(snapshot.checklistItems.filter((value) => value.taskId === taskId).sort((a, b) => byOrder(a, b))));
  expect(ids(indexed.tagsForProject(snapshot, projectId))).toEqual(ids(projectTags));
  expect(indexed.tagById(snapshot, "tag-a")).toBe(snapshot.tags.find((value) => value.id === "tag-a"));
  expect(indexed.taskTagLinksForTask(snapshot, taskId)).toEqual(taskLinks);
  expect(ids(indexed.tagsForTask(snapshot, taskId))).toEqual(ids(snapshot.tags.filter((value) => linkedTagIds.has(value.id)).sort(byOrder)));
  const selectedTask = snapshot.tasks.find((value) => value.id === taskId);
  expect(ids(indexed.unlinkedTagsForTask(snapshot, selectedTask))).toEqual(
    selectedTask ? ids(projectTags.filter((value) => !linkedTagIds.has(value.id))) : [],
  );
  expect(indexed.projectTagByName(snapshot, projectId, " alpha ")).toBe(snapshot.tags.find((value) => value.projectId === projectId && value.name === "Alpha"));
  expect(ids(indexed.customFieldsForProject(snapshot, projectId))).toEqual(ids(fields));
  expect(indexed.customFieldById(snapshot, fieldId)).toBe(snapshot.customFields.find((value) => value.id === fieldId));
  expect(indexed.customFieldByName(snapshot, projectId, " choice ")).toBe(snapshot.customFields.find((value) => value.id === fieldId));
  expect(ids(indexed.customFieldOptionsForField(snapshot, fieldId))).toEqual(ids(options));
  expect(indexed.customFieldOptionByName(snapshot, fieldId, " a ")).toBe(snapshot.customFieldOptions.find((value) => value.id === "option-a"));
  expect(indexed.customFieldValueForTask(snapshot, taskId, "field-b")).toBe(snapshot.customFieldValues.find((value) => value.taskId === taskId && value.fieldId === "field-b"));
  expect(ids(indexed.customFieldOptionValuesForTask(snapshot, taskId, fieldId))).toEqual(ids(options.filter((value) => selectedOptionIds.has(value.id))));
  expect(indexed.dependenciesBlockingTask(snapshot, taskId)).toEqual(snapshot.dependencies.filter((value) => value.blockedTaskId === taskId));
  expect(indexed.dependenciesBlockedByTask(snapshot, "task-child-a")).toEqual(snapshot.dependencies.filter((value) => value.blockingTaskId === "task-child-a"));
}

describe("ProjectLoadedDataIndex", () => {
  for (const [name, fixture] of [
    ["empty", emptySnapshot],
    ["archived", archivedFixture],
    ["nested", nestedFixture],
    ["paginated", paginatedFixture],
    ["dense", denseFixture],
  ] as const) {
    it(`matches reference selector behavior for the ${name} fixture`, () => {
      compareEverySelector(fixture());
    });
  }

  it("returns defensive arrays that cannot corrupt cached ordering", () => {
    const snapshot = nestedFixture();
    const sections = indexed.sectionsForProject(snapshot, "project-a");
    sections.reverse();
    sections.pop();

    expect(ids(indexed.sectionsForProject(snapshot, "project-a"))).toEqual(["section-a", "section-b"]);
  });

  it("hides deleted statuses and priorities from pickers but keeps the ones tasks still use", () => {
    const snapshot = nestedFixture();

    expect(ids(indexed.statusesForProject(snapshot, "project-a"))).toEqual(["status-todo", "status-done"]);
    expect(ids(indexed.taskStatusesForProject(snapshot, "project-a"))).toEqual(["status-retired", "status-todo", "status-done"]);
    expect(ids(indexed.prioritiesForProject(snapshot, "project-a"))).toEqual(["priority-a", "priority-b"]);
    expect(ids(indexed.taskPrioritiesForProject(snapshot, "project-a"))).toEqual(["priority-retired", "priority-a", "priority-b"]);
    expect(indexed.defaultStatus(snapshot, "project-a")?.id).toBe("status-todo");
  });

  it("orders rows with equal keys by id rather than by name", () => {
    const snapshot = nestedFixture();
    snapshot.tags = [
      { id: "tag-z", projectId: "project-a", name: "Alpha", orderKey: "1000", createdAt, updatedAt },
      { id: "tag-m", projectId: "project-a", name: "Zulu", orderKey: "1000", createdAt, updatedAt },
      { id: "tag-upper", projectId: "project-a", name: "Beta", orderKey: "Z", createdAt, updatedAt },
    ];

    expect(ids(indexed.tagsForProject(snapshot, "project-a"))).toEqual(["tag-m", "tag-z", "tag-upper"]);
  });

  it("lists a task's people per role, oldest first, apart from the other role", () => {
    const snapshot = nestedFixture();
    snapshot.taskPeople = [
      { taskId: "task-a", role: "reviewer", kind: "person", participantId: "person:cy", createdAt: "2026-07-11T00:00:03.000Z" },
      { taskId: "task-a", role: "assignee", kind: "person", participantId: "person:bo", createdAt: "2026-07-11T00:00:02.000Z" },
      { taskId: "task-a", role: "assignee", kind: "person", participantId: "person:ana", createdAt: "2026-07-11T00:00:01.000Z" },
      { taskId: "task-a", role: "reviewer", kind: "person", participantId: "person:ana", createdAt: "2026-07-11T00:00:04.000Z" },
      { taskId: "task-b", role: "assignee", kind: "person", participantId: "person:dee", createdAt },
    ];
    const people = (taskId: string, role: ProjectTaskPersonRole) =>
      indexed.taskPeopleForTask(snapshot, taskId, role).map((row) => row.participantId);

    expect(people("task-a", "assignee")).toEqual(["person:ana", "person:bo"]);
    expect(people("task-a", "reviewer")).toEqual(["person:cy", "person:ana"]);
    expect(people("task-b", "reviewer")).toEqual([]);
  });

  it("indexes identities for every loaded core and optional collection", () => {
    const snapshot = nestedFixture();
    const index = buildProjectLoadedDataIndex(snapshot);

    expect(index.groupById.get("group-a")).toBe(snapshot.groups[1]);
    expect(index.projectById.get("project-a")).toBe(snapshot.projects[1]);
    expect(index.sectionById.get("section-a")?.projectId).toBe("project-a");
    expect(index.statusById.get("status-todo")?.projectId).toBe("project-a");
    expect(index.priorityById.get("priority-a")?.projectId).toBe("project-a");
    expect(index.taskById.get("task-parent")?.projectId).toBe("project-a");
    expect(index.checklistItemById.get("item-a")?.taskId).toBe("task-parent");
    expect(index.tagById.get("tag-a")?.projectId).toBe("project-a");
    expect(index.taskTagLinkByKey.size).toBe(snapshot.taskTagLinks.length);
    expect(index.customFieldById.get("field-a")?.projectId).toBe("project-a");
    expect(index.customFieldOptionById.get("option-a")?.fieldId).toBe("field-a");
    expect(index.customFieldValueByTaskAndField.size).toBe(snapshot.customFieldValues.length);
    expect(index.customFieldOptionValueByKey.size).toBe(snapshot.customFieldOptionValues.length);
    expect(index.dependencyById.get("dependency-a")?.blockedTaskId).toBe("task-parent");
    expect(index.eventLinkByKey.size).toBe(snapshot.eventLinks.length);
    expect(index.taskChangeEventById.get("change-new")?.taskId).toBe("task-parent");
    expect(index.viewPreferenceByKey.size).toBe(snapshot.viewPreferences.length);
    expect(index.customEmojiById.get("emoji-a")?.name).toBe("Focus");
  });

  it("builds once per snapshot identity, including one rebuild per committed patch", () => {
    let snapshot = nestedFixture();
    let builds = 0;
    const reader = createProjectLoadedDataIndexReader(() => { builds += 1; });
    const selectors = createProjectStoreSelectors(() => snapshot, reader);

    selectors.tasksForProject("project-a");
    selectors.taskById("task-parent");
    selectors.tagsForTask("task-parent");
    selectors.customFieldsForProject("project-a");
    expect(builds).toBe(1);

    snapshot = applyProjectMutation(snapshot, {
      changed: { ...emptySnapshot(), tasks: [{ ...snapshot.tasks.find((value) => value.id === "task-parent")!, title: "Patched" }] },
      removals: [],
      calendarEventProjectAssignments: [],
    });
    selectors.taskById("task-parent");
    selectors.tasksForProject("project-a");
    expect(builds).toBe(2);
  });

  /** Every map and list of an index as plain data, with each row named by its identity, shared across calls. */
  const rowName = new Map<object, string>();
  function indexContents(index: ProjectLoadedDataIndex): Record<string, unknown> {
    const name = (value: unknown): unknown => {
      if (value instanceof Map) return [...value.entries()].map(([key, entry]) => [key, name(entry)]).sort();
      if (value instanceof Set) return [...value].sort();
      if (Array.isArray(value)) return value.map(name);
      if (typeof value === "object" && value !== null) {
        const existing = rowName.get(value);
        if (existing) return existing;
        const named = `row-${rowName.size}:${JSON.stringify(value)}`;
        rowName.set(value, named);
        return named;
      }
      return value;
    };
    return Object.fromEntries(Object.entries(index)
      .filter(([key, value]) => key !== "source" && typeof value !== "function")
      .map(([key, value]) => [key, name(value)]));
  }

  function patchTasks(snapshot: ProjectsSnapshot, tasks: ProjectTask[]): ProjectsSnapshot {
    return applyProjectMutation(snapshot, {
      changed: { ...emptySnapshot(), tasks },
      removals: [],
      calendarEventProjectAssignments: [],
    });
  }

  it("keeps an updated index equal to a fresh build across task edits, moves, archives, and removals", () => {
    let snapshot: ProjectsSnapshot = { ...nestedFixture(), tasks: [...nestedFixture().tasks, ...denseFixture(40).tasks] };
    const reader = createProjectLoadedDataIndexReader();
    reader.read(snapshot);
    const at = (id: string) => snapshot.tasks.find((value) => value.id === id)!;
    const steps: Array<(current: ProjectsSnapshot) => ProjectsSnapshot> = [
      (current) => patchTasks(current, [{ ...at("dense-3"), title: "Renamed" }]),
      (current) => patchTasks(current, [{ ...at("dense-4"), statusId: "status-retired", sectionOrderKey: "000000" }]),
      (current) => patchTasks(current, [{ ...at("dense-5"), sectionId: "section-a", parentTaskId: "task-parent" }]),
      (current) => patchTasks(current, [{ ...at("dense-6"), archivedAt: updatedAt }, { ...at("task-archived"), archivedAt: undefined }]),
      (current) => patchTasks(current, [{ ...at("dense-7"), projectId: "project-c", priority: "priority-gone" }]),
      (current) => patchTasks(current, [task("added", "project-a", "section-b", "status-gone", 7)]),
      (current) => ({ ...current, tasks: current.tasks.filter((value) => value.id !== "task-retired") }),
      (current) => ({ ...current, tasks: current.tasks.filter((value) => value.id !== "dense-4" && value.id !== "added") }),
      (current) => ({ ...current, tasks: current.tasks.map((value) => ({ ...value, title: `${value.title}!` })) }),
    ];
    for (const step of steps) {
      snapshot = step(snapshot);
      expect(indexContents(reader.read(snapshot))).toEqual(indexContents(buildProjectLoadedDataIndex(snapshot)));
      compareEverySelector(snapshot);
    }
  });

  it("updates a constant number of map entries for one task change, whatever the number of loaded tasks", () => {
    const writesForOneChange = (count: number) => {
      const snapshot = denseFixture(count);
      const reader = createProjectLoadedDataIndexReader();
      const before = reader.read(snapshot);
      const next = patchTasks(snapshot, [{ ...snapshot.tasks[count / 2]!, statusId: "status-done", title: "Done" }]);
      const mapSet = vi.spyOn(Map.prototype, "set");
      try {
        const after = reader.read(next);
        expect(after.tagById).toBe(before.tagById);
        expect(after.sectionById).toBe(before.sectionById);
        expect(after.statusById).toBe(before.statusById);
        return { mapWrites: mapSet.mock.calls.length };
      } finally {
        mapSet.mockRestore();
      }
    };
    const small = writesForOneChange(1_000);
    const large = writesForOneChange(8_000);

    expect(large.mapWrites).toBe(small.mapWrites);
    expect(small.mapWrites).toBeLessThan(32);
  });
});
