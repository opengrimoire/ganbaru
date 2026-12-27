/**
 * Deterministic Projects fixtures for frontend count benches.
 *
 * Every row is built in the snake_case wire shape the Rust commands return, so the real `$lib/api/projects` mappers
 * and the real Projects store run on top. Rows are built lazily per request; nothing reads the clock or a random
 * source. A fixture holds only the task statuses its own mutations changed.
 */
import type { IpcArgs, IpcHandler } from "../ipc";

/** Timestamp every fixture row was created at. */
export const PROJECTS_FIXTURE_CREATED_AT = "2026-01-05T09:00:00Z";

/** Database URL the fixture answers `select_database_target` with. */
export const PROJECTS_FIXTURE_DB_URL = "sqlite:ganbaru.sqlite";

/** Tags each fixture project owns; a dense task links two neighboring ones, chosen by its position. */
const TAGS_PER_PROJECT = 4;
/** Options of each project's select field; a dense task holds one of them. */
const OPTIONS_PER_FIELD = 3;

/** Shape of one fixture: how many projects, how many tasks each, and whether tasks carry relationship rows. */
export interface ProjectsFixtureOptions {
  /** Projects in the workspace, in sidebar order. */
  readonly projectCount: number;
  /** Tasks in each project, in manual order. */
  readonly tasksPerProject: number;
  /**
   * Whether each task carries two tag links, one assignee, one select option value, and a dependency on the next
   * task, as a well-used project does. Without it task pages carry tasks only.
   */
  readonly dense: boolean;
}

/** A fixture workspace and the IPC handlers that serve it. */
export interface ProjectsFixture {
  /** The shape the fixture was built with. */
  readonly options: ProjectsFixtureOptions;
  /** Project ids in sidebar order. */
  readonly projectIds: readonly string[];
  /** Id of a project's task at a zero-based position in manual order. */
  taskId(projectId: string, index: number): string;
  /** Id of a project's list view, its only view. */
  listViewId(projectId: string): string;
  /** Handlers for every command the Projects store, its database selection, and its saved selection call. */
  handlers(): Record<string, IpcHandler>;
}

/** Wire row of one task summary as `projects_load_task_view` returns it. */
interface TaskSummaryWireRow {
  revision: number;
  id: string;
  project_id: string;
  section_id: string;
  status_id: string;
  parent_task_id: string | null;
  title: string;
  priority: string;
  task_type: string;
  section_order_key: string;
  status_order_key: string;
  estimate_minutes: number | null;
  due_date: string | null;
  due_time: string | null;
  start_date: string | null;
  start_time: string | null;
  target_end_date: string | null;
  completed_at: string | null;
  archived_at: string | null;
  milestone: number;
  created_at: string;
  updated_at: string;
  blocker_reason_present: number;
}

/** Wire row of one full task as a mutation result returns it. */
type TaskWireRow = Omit<TaskSummaryWireRow, "blocker_reason_present"> & {
  description: string;
  blocker_reason: string | null;
  due_reminder_minutes: number | null;
  start_reminder_minutes: number | null;
};

/** Task-scoped relationship rows of one task page. */
interface TaskRelationshipWireRows {
  task_tag_links: Array<{ task_id: string; tag_id: string; created_at: string }>;
  task_people: Array<{ task_id: string; role: string; kind: string; participant_id: string; created_at: string }>;
  custom_field_values: never[];
  custom_field_option_values: Array<{ task_id: string; field_id: string; option_id: string }>;
  dependencies: Array<{
    id: string;
    blocking_task_id: string;
    blocked_task_id: string;
    dependency_type: string;
    created_at: string;
  }>;
  event_links: never[];
}

/** One task's state after fixture mutations: its status and revision. */
interface TaskState {
  statusId: string;
  revision: number;
}

/** Collection keys every Projects snapshot wire row carries. */
const SNAPSHOT_COLLECTION_KEYS = [
  "groups", "projects", "event_defaults", "sections", "statuses", "priorities", "tasks", "checklist_items", "tags", "task_tag_links",
  "task_people", "custom_fields", "custom_field_options", "custom_field_values", "custom_field_option_values",
  "dependencies", "event_links", "task_change_events", "view_preferences", "views", "custom_emojis",
] as const;

/** Collection keys the optional data command carries. */
const OPTIONAL_COLLECTION_KEYS = [
  "checklist_items", "tags", "task_tag_links", "task_people", "custom_fields", "custom_field_options",
  "custom_field_values", "custom_field_option_values", "dependencies", "event_links", "task_change_events",
  "view_preferences", "custom_emojis",
] as const;

function emptyCollections<const Keys extends readonly string[]>(keys: Keys): Record<Keys[number], unknown[]> {
  const collections: Partial<Record<Keys[number], unknown[]>> = {};
  for (const key of keys as readonly Keys[number][]) collections[key] = [];
  return collections as Record<Keys[number], unknown[]>;
}

function pad(value: number, width = 5): string {
  return String(value).padStart(width, "0");
}

function readRecord(value: unknown, label: string): Record<string, unknown> {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new Error(`bench Projects fixture expected an object for ${label}`);
  }
  return Object.fromEntries(Object.entries(value));
}

function readString(record: Record<string, unknown>, key: string): string {
  const value = record[key];
  if (typeof value !== "string") throw new Error(`bench Projects fixture expected a string ${key}`);
  return value;
}

function readOptionalString(record: Record<string, unknown>, key: string): string | null {
  const value = record[key];
  if (value === undefined || value === null) return null;
  if (typeof value !== "string") throw new Error(`bench Projects fixture expected a string ${key}`);
  return value;
}

function readPositiveInteger(record: Record<string, unknown>, key: string): number {
  const value = record[key];
  if (typeof value !== "number" || !Number.isSafeInteger(value) || value <= 0) {
    throw new Error(`bench Projects fixture expected a positive integer ${key}`);
  }
  return value;
}

/**
 * Build a Projects fixture.
 *
 * @param options Project count, tasks per project, and relationship density.
 * @returns The fixture; its handlers serve the workspace, task pages, optional data, and bulk task changes.
 */
export function createProjectsFixture(options: ProjectsFixtureOptions): ProjectsFixture {
  const projectIds = Array.from({ length: options.projectCount }, (_, index) => `bench-project-${pad(index, 3)}`);
  const knownProjects = new Set(projectIds);
  const taskStates = new Map<string, TaskState>();
  let mutationCount = 0;

  const taskId = (projectId: string, index: number) => `${projectId}-task-${pad(index)}`;
  const listViewId = (projectId: string) => `${projectId}-view-list`;
  const sectionId = (projectId: string) => `${projectId}-section`;
  const openStatusId = (projectId: string) => `${projectId}-status-todo`;
  const doneStatusId = (projectId: string) => `${projectId}-status-done`;
  const tagId = (projectId: string, index: number) => `${projectId}-tag-${index}`;
  const fieldId = (projectId: string) => `${projectId}-field-stage`;
  const optionId = (projectId: string, index: number) => `${projectId}-option-${index}`;

  function requireProject(projectId: string): void {
    if (!knownProjects.has(projectId)) throw new Error(`bench Projects fixture has no project ${projectId}`);
  }

  function taskIndex(projectId: string, id: string): number {
    const prefix = `${projectId}-task-`;
    const index = id.startsWith(prefix) ? Number(id.slice(prefix.length)) : Number.NaN;
    if (!Number.isSafeInteger(index) || index < 0 || index >= options.tasksPerProject) {
      throw new Error(`bench Projects fixture has no task ${id} in ${projectId}`);
    }
    return index;
  }

  function taskState(projectId: string, index: number): TaskState {
    return taskStates.get(taskId(projectId, index)) ?? { statusId: openStatusId(projectId), revision: 1 };
  }

  function updatedAt(state: TaskState): string {
    return state.revision === 1 ? PROJECTS_FIXTURE_CREATED_AT : `2026-01-05T10:${pad(state.revision, 2)}:00Z`;
  }

  function taskSummaryRow(projectId: string, index: number): TaskSummaryWireRow {
    const state = taskState(projectId, index);
    const orderKey = `a${pad(index)}`;
    return {
      revision: state.revision,
      id: taskId(projectId, index),
      project_id: projectId,
      section_id: sectionId(projectId),
      status_id: state.statusId,
      parent_task_id: null,
      title: `Task ${index + 1}`,
      priority: "none",
      task_type: "task",
      section_order_key: orderKey,
      status_order_key: orderKey,
      estimate_minutes: index % 4 === 0 ? 30 : null,
      due_date: null,
      due_time: null,
      start_date: null,
      start_time: null,
      target_end_date: null,
      completed_at: state.statusId === doneStatusId(projectId) ? updatedAt(state) : null,
      archived_at: null,
      milestone: 0,
      created_at: PROJECTS_FIXTURE_CREATED_AT,
      updated_at: updatedAt(state),
      blocker_reason_present: 0,
    };
  }

  function taskRow(projectId: string, index: number): TaskWireRow {
    const { blocker_reason_present: _blockerReasonPresent, ...summary } = taskSummaryRow(projectId, index);
    return {
      ...summary,
      description: "",
      blocker_reason: null,
      due_reminder_minutes: null,
      start_reminder_minutes: null,
    };
  }

  function relationshipRows(projectId: string, indexes: readonly number[]): TaskRelationshipWireRows {
    const rows: TaskRelationshipWireRows = {
      task_tag_links: [],
      task_people: [],
      custom_field_values: [],
      custom_field_option_values: [],
      dependencies: [],
      event_links: [],
    };
    if (!options.dense) return rows;
    for (const index of indexes) {
      const id = taskId(projectId, index);
      for (let tag = 0; tag < 2; tag += 1) {
        rows.task_tag_links.push({
          task_id: id,
          tag_id: tagId(projectId, (index + tag) % TAGS_PER_PROJECT),
          created_at: PROJECTS_FIXTURE_CREATED_AT,
        });
      }
      rows.task_people.push({
        task_id: id,
        role: "assignee",
        kind: "person",
        participant_id: `bench-person-${index % 3}`,
        created_at: PROJECTS_FIXTURE_CREATED_AT,
      });
      rows.custom_field_option_values.push({
        task_id: id,
        field_id: fieldId(projectId),
        option_id: optionId(projectId, index % OPTIONS_PER_FIELD),
      });
      if (index + 1 < options.tasksPerProject) {
        rows.dependencies.push({
          id: `${id}-blocks-next`,
          blocking_task_id: id,
          blocked_task_id: taskId(projectId, index + 1),
          dependency_type: "blocks",
          created_at: PROJECTS_FIXTURE_CREATED_AT,
        });
      }
    }
    return rows;
  }

  function projectSchemaRows(projectId: string) {
    return {
      tags: Array.from({ length: TAGS_PER_PROJECT }, (_, index) => ({
        id: tagId(projectId, index),
        project_id: projectId,
        name: `Tag ${index + 1}`,
        color: index,
        order_key: `a${index}`,
        created_at: PROJECTS_FIXTURE_CREATED_AT,
        updated_at: PROJECTS_FIXTURE_CREATED_AT,
      })),
      custom_fields: [{
        revision: 1,
        id: fieldId(projectId),
        project_id: projectId,
        name: "Stage",
        field_type: "select",
        order_key: "a0",
        icon: null,
        created_at: PROJECTS_FIXTURE_CREATED_AT,
        updated_at: PROJECTS_FIXTURE_CREATED_AT,
      }],
      custom_field_options: Array.from({ length: OPTIONS_PER_FIELD }, (_, index) => ({
        revision: 1,
        id: optionId(projectId, index),
        field_id: fieldId(projectId),
        name: `Stage ${index + 1}`,
        order_key: `a${index}`,
        created_at: PROJECTS_FIXTURE_CREATED_AT,
        updated_at: PROJECTS_FIXTURE_CREATED_AT,
      })),
    };
  }

  function projectRow(projectId: string, index: number) {
    return {
      id: projectId,
      group_id: null,
      name: `Bench project ${index + 1}`,
      color: index % 8,
      order_key: `a${pad(index, 3)}`,
      placed: true,
      status: "active",
      default_event_name: null,
      default_event_time_mode: "timed",
      default_event_duration_minutes: null,
      default_pomodoro_mode: "none",
      default_pomodoro_preset_key: null,
      default_pomodoro_focus_minutes: null,
      default_pomodoro_short_break_minutes: null,
      default_pomodoro_long_break_minutes: null,
      default_pomodoro_long_break_after_focus_count: null,
      default_idle_settings_source: "global",
      default_idle_pause_enabled: 1,
      default_idle_threshold_minutes: 5,
      focus_playlist_id: null,
      break_playlist_id: null,
      work_environment_id: null,
      blocker_ruleset_id: null,
      notes_default_open_mode: null,
      notes_history_retention_days: null,
      image_path: null,
      image_center_x: 0.5,
      image_center_y: 0.5,
      image_zoom: 1,
      image_enabled: 0,
      icon_name: null,
      icon_enabled: 0,
      created_at: PROJECTS_FIXTURE_CREATED_AT,
      updated_at: PROJECTS_FIXTURE_CREATED_AT,
    };
  }

  /** Answer `projects_load_workspace` and `projects_refresh_workspace`: every project, every view, one project's schema. */
  function workspace(args: IpcArgs) {
    const record = readRecord(args, "workspace arguments");
    const preferred = readOptionalString(record, "preferredProjectId");
    const resolved = preferred && knownProjects.has(preferred) ? preferred : projectIds[0] ?? null;
    const snapshot = emptyCollections(SNAPSHOT_COLLECTION_KEYS);
    snapshot.projects = projectIds.map(projectRow);
    snapshot.views = projectIds.map((projectId) => ({
      id: listViewId(projectId),
      project_id: projectId,
      view_type: "list",
      name: null,
      order_key: "a0",
      created_at: PROJECTS_FIXTURE_CREATED_AT,
      updated_at: PROJECTS_FIXTURE_CREATED_AT,
    }));
    if (resolved) {
      snapshot.sections = [{
        id: sectionId(resolved),
        project_id: resolved,
        name: "Backlog",
        order_key: "a0",
        collapsed: 0,
        hidden_at: null,
        archived_at: null,
        created_at: PROJECTS_FIXTURE_CREATED_AT,
        updated_at: PROJECTS_FIXTURE_CREATED_AT,
      }];
      snapshot.statuses = [
        { id: openStatusId(resolved), name: "To do", category: "not_started", order_key: "a0", terminal: 0 },
        { id: doneStatusId(resolved), name: "Done", category: "done", order_key: "a1", terminal: 1 },
      ].map((status, index) => ({
        ...status,
        project_id: resolved,
        color: index,
        deleted_at: null,
        created_at: PROJECTS_FIXTURE_CREATED_AT,
        updated_at: PROJECTS_FIXTURE_CREATED_AT,
      }));
    }
    return { resolved_project_id: resolved, snapshot };
  }

  /** Answer `projects_load_task_view` for the list view: one page in manual order, paged by an offset cursor. */
  function taskViewPage(args: IpcArgs) {
    const request = readRecord(readRecord(args, "task view arguments").request, "task view request");
    const projectId = readString(request, "projectId");
    requireProject(projectId);
    const view = readString(request, "view");
    if (view !== "list") throw new Error(`bench Projects fixture serves the list view only, not ${view}`);
    const pageSize = readPositiveInteger(request, "pageSize");
    const cursor = readOptionalString(request, "cursor");
    const offset = cursor === null ? 0 : Number(cursor);
    if (!Number.isSafeInteger(offset) || offset < 0) throw new Error(`bench Projects fixture cannot read cursor ${cursor}`);
    const end = Math.min(offset + pageSize, options.tasksPerProject);
    const indexes = Array.from({ length: Math.max(0, end - offset) }, (_, index) => offset + index);
    const schema = projectSchemaRows(projectId);
    return {
      project_id: projectId,
      view,
      tasks: indexes.map((index) => taskSummaryRow(projectId, index)),
      total_count: options.tasksPerProject,
      matched_count: options.tasksPerProject,
      archived_count: 0,
      next_cursor: end < options.tasksPerProject ? String(end) : null,
      column_counts: [],
      aggregates: null,
      matched_event_ids: [],
      ...relationshipRows(projectId, indexes),
      tags: options.dense ? schema.tags : [],
      custom_fields: options.dense ? schema.custom_fields : [],
      custom_field_options: options.dense ? schema.custom_field_options : [],
    };
  }

  /** Answer `projects_load_optional_data`: no saved view preferences or other optional rows. */
  function optionalData(args: IpcArgs) {
    const record = readRecord(args, "optional data arguments");
    const kind = readString(record, "kind");
    const projectId = readOptionalString(record, "projectId");
    if (projectId !== null) requireProject(projectId);
    return { kind, project_id: projectId, ...emptyCollections(OPTIONAL_COLLECTION_KEYS) };
  }

  /** Answer `projects_apply_task_bulk` for a status change: store the new statuses and return the changed tasks. */
  function applyTaskBulk(args: IpcArgs) {
    const request = readRecord(readRecord(args, "bulk arguments").request, "bulk request");
    const projectId = readString(request, "projectId");
    requireProject(projectId);
    const change = readRecord(request.change, "bulk change");
    if (readString(change, "kind") !== "status") throw new Error("bench Projects fixture applies status changes only");
    const statusId = readString(change, "statusId");
    if (statusId !== openStatusId(projectId) && statusId !== doneStatusId(projectId)) {
      throw new Error(`bench Projects fixture has no status ${statusId}`);
    }
    const tasks = request.tasks;
    if (!Array.isArray(tasks)) throw new Error("bench Projects fixture expected bulk tasks");
    mutationCount += 1;
    const indexes = tasks.map((task) => taskIndex(projectId, readString(readRecord(task, "bulk task"), "id")));
    for (const index of indexes) {
      const previous = taskState(projectId, index);
      taskStates.set(taskId(projectId, index), { statusId, revision: previous.revision + mutationCount });
    }
    return {
      ...emptyCollections(SNAPSHOT_COLLECTION_KEYS),
      tasks: indexes.map((index) => taskRow(projectId, index)),
      removals: [],
      calendar_event_project_assignments: [],
    };
  }

  return {
    options,
    projectIds,
    taskId,
    listViewId,
    handlers: () => ({
      read_benchmark_state: () => null,
      select_database_target: () => PROJECTS_FIXTURE_DB_URL,
      // The store saves the selected project and view to the vault configuration.
      vault_patch_config: () => null,
      // The store listens for Projects changes from other windows and sync while a project loads.
      sync_subscribe: () => null,
      sync_unsubscribe: () => null,
      projects_load_workspace: workspace,
      projects_refresh_workspace: workspace,
      projects_load_task_view: taskViewPage,
      projects_load_optional_data: optionalData,
      projects_apply_task_bulk: applyTaskBulk,
    }),
  };
}

/**
 * One project with 5,000 tasks and no relationship rows, served in list pages: the shape of scoreboard row 16.
 *
 * @returns The fixture.
 */
export function largeProjectFixture(): ProjectsFixture {
  return createProjectsFixture({ projectCount: 1, tasksPerProject: 5_000, dense: false });
}

/**
 * `count` projects whose tasks carry relationship rows: the shape of scoreboard row 33.
 *
 * @param count Projects in the workspace.
 * @param tasksPerProject Tasks in each project; defaults to 250, more than one list page.
 * @returns The fixture.
 */
export function denseProjectsFixture(count: number, tasksPerProject = 250): ProjectsFixture {
  return createProjectsFixture({ projectCount: count, tasksPerProject, dense: true });
}
