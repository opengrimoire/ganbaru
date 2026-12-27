import type {
  ProjectMutation,
  ProjectMutationRemoval,
  ProjectsSnapshot,
} from "$lib/projects/types";

type Identified = { id: string };

/** Upserts `changed` by key, keeping the same array when nothing changes so its index stays cached. */
function upsertByKey<T>(
  current: T[],
  changed: readonly T[],
  key: (value: T) => string,
): T[] {
  if (changed.length === 0) return current;
  const changedByKey = new Map(changed.map((value) => [key(value), value]));
  const result = current.map((value) => changedByKey.get(key(value)) ?? value);
  const currentKeys = new Set(current.map(key));
  for (const value of changed) {
    if (!currentKeys.has(key(value))) result.push(value);
  }
  return result;
}

function upsertById<T extends Identified>(current: T[], changed: readonly T[]): T[] {
  return upsertByKey(current, changed, (value) => value.id);
}

/** A delayed command or receipt must not replace a newer native revision. */
function upsertRevisioned<T extends Identified & { revision?: number }>(current: T[], changed: readonly T[]): T[] {
  const currentById = new Map(current.map((task) => [task.id, task]));
  return upsertById(current, changed.filter((task) => {
    const existing = currentById.get(task.id);
    return existing?.revision === undefined
      || (task.revision !== undefined && task.revision >= existing.revision);
  }));
}

function removeProject(snapshot: ProjectsSnapshot, projectId: string): ProjectsSnapshot {
  const taskIds = new Set(snapshot.tasks.filter((task) => task.projectId === projectId).map((task) => task.id));
  const tagIds = new Set(snapshot.tags.filter((tag) => tag.projectId === projectId).map((tag) => tag.id));
  const fieldIds = new Set(
    snapshot.customFields.filter((field) => field.projectId === projectId).map((field) => field.id),
  );
  return {
    ...snapshot,
    projects: snapshot.projects.filter((project) => project.id !== projectId),
    sections: snapshot.sections.filter((section) => section.projectId !== projectId),
    statuses: snapshot.statuses.filter((status) => status.projectId !== projectId),
    priorities: snapshot.priorities.filter((priority) => priority.projectId !== projectId),
    tasks: snapshot.tasks.filter((task) => !taskIds.has(task.id)),
    checklistItems: snapshot.checklistItems.filter((item) => !taskIds.has(item.taskId)),
    tags: snapshot.tags.filter((tag) => !tagIds.has(tag.id)),
    taskTagLinks: snapshot.taskTagLinks.filter(
      (link) => !taskIds.has(link.taskId) && !tagIds.has(link.tagId),
    ),
    taskPeople: snapshot.taskPeople.filter((person) => !taskIds.has(person.taskId)),
    customFields: snapshot.customFields.filter((field) => !fieldIds.has(field.id)),
    customFieldOptions: snapshot.customFieldOptions.filter((option) => !fieldIds.has(option.fieldId)),
    customFieldValues: snapshot.customFieldValues.filter(
      (value) => !taskIds.has(value.taskId) && !fieldIds.has(value.fieldId),
    ),
    customFieldOptionValues: snapshot.customFieldOptionValues.filter(
      (value) => !taskIds.has(value.taskId) && !fieldIds.has(value.fieldId),
    ),
    dependencies: snapshot.dependencies.filter(
      (dependency) =>
        !taskIds.has(dependency.blockingTaskId) && !taskIds.has(dependency.blockedTaskId),
    ),
    eventLinks: snapshot.eventLinks.filter((link) => !taskIds.has(link.taskId)),
    taskChangeEvents: snapshot.taskChangeEvents.filter((event) => !taskIds.has(event.taskId)),
    viewPreferences: snapshot.viewPreferences.filter((preference) => preference.projectId !== projectId),
    views: snapshot.views.filter((view) => view.projectId !== projectId),
  };
}

function applyRemoval(snapshot: ProjectsSnapshot, removal: ProjectMutationRemoval): ProjectsSnapshot {
  switch (removal.kind) {
    case "group":
      return {
        ...snapshot,
        groups: snapshot.groups.filter((group) => group.id !== removal.id),
        projects: snapshot.projects.map((project) =>
          project.groupId === removal.id ? { ...project, groupId: null } : project),
        eventDefaults: snapshot.eventDefaults.filter((defaults) => defaults.id !== removal.id),
      };
    case "project":
      return removeProject(snapshot, removal.id);
    case "status":
      return { ...snapshot, statuses: snapshot.statuses.filter((status) => status.id !== removal.id) };
    case "priority":
      return { ...snapshot, priorities: snapshot.priorities.filter((priority) => priority.id !== removal.id) };
    case "checklist_item":
      return {
        ...snapshot,
        checklistItems: snapshot.checklistItems.filter((item) => item.id !== removal.id),
      };
    case "tag":
      return {
        ...snapshot,
        tags: snapshot.tags.filter((tag) => tag.id !== removal.id),
        taskTagLinks: snapshot.taskTagLinks.filter((link) => link.tagId !== removal.id),
      };
    case "task_tag_link":
      return {
        ...snapshot,
        taskTagLinks: snapshot.taskTagLinks.filter(
          (link) => link.taskId !== removal.taskId || link.tagId !== removal.tagId,
        ),
      };
    case "task_person":
      return {
        ...snapshot,
        taskPeople: snapshot.taskPeople.filter(
          (person) =>
            person.taskId !== removal.taskId || person.role !== removal.role || person.participantId !== removal.participantId,
        ),
      };
    case "custom_field": {
      const optionIds = new Set(
        snapshot.customFieldOptions
          .filter((option) => option.fieldId === removal.id)
          .map((option) => option.id),
      );
      return {
        ...snapshot,
        customFields: snapshot.customFields.filter((field) => field.id !== removal.id),
        customFieldOptions: snapshot.customFieldOptions.filter((option) => option.fieldId !== removal.id),
        customFieldValues: snapshot.customFieldValues.filter((value) => value.fieldId !== removal.id),
        customFieldOptionValues: snapshot.customFieldOptionValues.filter(
          (value) => value.fieldId !== removal.id && !optionIds.has(value.optionId),
        ),
      };
    }
    case "custom_field_option":
      return {
        ...snapshot,
        customFieldOptions: snapshot.customFieldOptions.filter((option) => option.id !== removal.id),
        customFieldOptionValues: snapshot.customFieldOptionValues.filter(
          (value) => value.optionId !== removal.id,
        ),
      };
    case "custom_field_value":
      return {
        ...snapshot,
        customFieldValues: snapshot.customFieldValues.filter(
          (value) => value.taskId !== removal.taskId || value.fieldId !== removal.fieldId,
        ),
        customFieldOptionValues: snapshot.customFieldOptionValues.filter(
          (value) => value.taskId !== removal.taskId || value.fieldId !== removal.fieldId,
        ),
      };
    case "dependency":
      return {
        ...snapshot,
        dependencies: snapshot.dependencies.filter((dependency) => dependency.id !== removal.id),
      };
    case "event_link":
      return {
        ...snapshot,
        eventLinks: snapshot.eventLinks.filter(
          (link) => link.taskId !== removal.taskId || link.eventId !== removal.eventId,
        ),
      };
    case "custom_emoji":
      return {
        ...snapshot,
        customEmojis: snapshot.customEmojis.filter((emoji) => emoji.id !== removal.id),
      };
    case "view":
      return {
        ...snapshot,
        views: snapshot.views.filter((view) => view.id !== removal.id),
        viewPreferences: snapshot.viewPreferences.filter((preference) => preference.viewId !== removal.id),
      };
  }
}

/** Applies a committed backend mutation without mutating the previous snapshot. */
export function applyProjectMutation(
  snapshot: ProjectsSnapshot,
  mutation: ProjectMutation,
): ProjectsSnapshot {
  const removed = mutation.removals.reduce(applyRemoval, snapshot);
  const changed = mutation.changed;
  return {
    groups: upsertById(removed.groups, changed.groups),
    projects: upsertById(removed.projects, changed.projects),
    eventDefaults: upsertById(removed.eventDefaults, changed.eventDefaults),
    sections: upsertById(removed.sections, changed.sections),
    statuses: upsertById(removed.statuses, changed.statuses),
    priorities: upsertById(removed.priorities, changed.priorities),
    tasks: upsertRevisioned(removed.tasks, changed.tasks),
    checklistItems: upsertById(removed.checklistItems, changed.checklistItems),
    tags: upsertById(removed.tags, changed.tags),
    taskTagLinks: upsertByKey(
      removed.taskTagLinks,
      changed.taskTagLinks,
      (link) => `${link.taskId}\u0000${link.tagId}`,
    ),
    taskPeople: upsertByKey(
      removed.taskPeople,
      changed.taskPeople,
      (person) => `${person.taskId}\u0000${person.role}\u0000${person.participantId}`,
    ),
    customFields: upsertRevisioned(removed.customFields, changed.customFields),
    customFieldOptions: upsertRevisioned(removed.customFieldOptions, changed.customFieldOptions),
    customFieldValues: upsertByKey(
      removed.customFieldValues,
      changed.customFieldValues,
      (value) => `${value.taskId}\u0000${value.fieldId}`,
    ),
    customFieldOptionValues: upsertByKey(
      removed.customFieldOptionValues,
      changed.customFieldOptionValues,
      (value) => `${value.taskId}\u0000${value.fieldId}\u0000${value.optionId}`,
    ),
    dependencies: upsertById(removed.dependencies, changed.dependencies),
    eventLinks: upsertByKey(
      removed.eventLinks,
      changed.eventLinks,
      (link) => `${link.taskId}\u0000${link.eventId}`,
    ),
    taskChangeEvents: upsertById(removed.taskChangeEvents, changed.taskChangeEvents),
    viewPreferences: upsertByKey(
      removed.viewPreferences,
      changed.viewPreferences,
      (preference) =>
        `${preference.projectId}\u0000${preference.viewId}\u0000${preference.preferenceKey}`,
    ),
    views: upsertById(removed.views, changed.views),
    customEmojis: upsertById(removed.customEmojis, changed.customEmojis),
  };
}
