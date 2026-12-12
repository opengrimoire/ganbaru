import { isProjectNameTakenError } from "$lib/api/projects";
import type { EventColor } from "$lib/calendar/types";
import { nextAutomaticColor } from "$lib/projects/automatic-color";
import { normalizeProjectName, projectNameKey } from "$lib/projects/text";
import type { ProjectsStore } from "$lib/stores/projects.svelte";

/** What the editor reads and calls on the Projects store. */
export type OwnProjectsStore = Pick<
  ProjectsStore,
  | "ensureLoaded"
  | "projects"
  | "visibleGroups"
  | "addGroup"
  | "updateGroup"
  | "removeGroup"
  | "addProjectWithoutSelecting"
  | "renameProject"
  | "moveProjectToGroup"
  | "removeProject"
>;

/** One project name on the screen. */
export interface OwnProjectRow {
  readonly key: string;
  /** The saved project, or null until it is created. */
  projectId: string | null;
  name: string;
  /** Picked as its name is first typed, so projects typed one after another differ. */
  color: EventColor | null;
  /** The {@link OwnGroupRow.key} of its group, or null outside every group. */
  groupKey: string | null;
}

/** One group on the screen. */
export interface OwnGroupRow {
  readonly key: string;
  /** The saved group, or null until it is created. */
  groupId: string | null;
  name: string;
  readonly color: EventColor | null;
}

/** Why a name keeps the screen from saving. */
export type OwnProjectProblem = "nameTaken" | "groupUnnamed";

type SaveState =
  | { phase: "idle" }
  | { phase: "saving" }
  | { phase: "failed"; key: string | null; nameTaken: boolean };

/** The names being typed on the welcome screen where the person adds their own projects. */
export type OwnProjectsEditor = ReturnType<typeof createOwnProjectsEditor>;

/**
 * Edits the person's projects and groups as a list of names, saved together by {@link OwnProjectsEditor.save} since
 * creating a project also creates its folder under that name. Every section of the list ends with an empty row to type
 * the next project into; empty rows are never saved. It outlives its screen, so going back and forth keeps the names,
 * and what it saved becomes editable rows instead of being created again.
 */
export function createOwnProjectsEditor(store: OwnProjectsStore) {
  let projects = $state<OwnProjectRow[]>([]);
  let groups = $state<OwnGroupRow[]>([]);
  let saveState = $state.raw<SaveState>({ phase: "idle" });
  let focusKey = $state<string | null>(null);
  /** Whether the person tried to move on with a name that cannot be used, until they change something. */
  let attempted = $state(false);
  /** Projects and groups this editor created, which it can also take back: nothing else can hold content in them yet. */
  const created = new Set<string>();
  let removedProjectIds: string[] = [];
  let removedGroupIds: string[] = [];

  addTrailingRows();

  function nextColor(): EventColor {
    return nextAutomaticColor([...groups, ...projects.filter((row) => !isBlank(row))].map((place) => place.color));
  }

  function newProjectRow(groupKey: string | null, name = ""): OwnProjectRow {
    return { key: crypto.randomUUID(), projectId: null, name, color: nextColor(), groupKey };
  }

  function rowsOf(groupKey: string | null): OwnProjectRow[] {
    return projects.filter((row) => row.groupKey === groupKey);
  }

  function isBlank(row: OwnProjectRow): boolean {
    return row.projectId === null && !row.name.trim();
  }

  /** Keeps exactly one empty row to type into at the end of every section. */
  function addTrailingRows(): void {
    for (const groupKey of [null, ...groups.map((group) => group.key)]) {
      const last = rowsOf(groupKey).at(-1);
      if (!last || !isBlank(last)) projects.push(newProjectRow(groupKey));
    }
  }

  /** Brings in the saved projects and groups that have no row yet and drops rows whose project or group is gone. */
  async function load(): Promise<void> {
    await store.ensureLoaded();
    const savedGroups = store.visibleGroups();
    groups = groups.filter((row) => row.groupId === null || savedGroups.some((group) => group.id === row.groupId));
    for (const group of savedGroups) {
      if (groups.some((row) => row.groupId === group.id) || removedGroupIds.includes(group.id)) continue;
      groups.push({ key: crypto.randomUUID(), groupId: group.id, name: group.name, color: group.color ?? null });
    }
    const active = store.projects.filter((project) => project.status === "active");
    projects = projects.filter((row) => row.projectId === null || active.some((project) => project.id === row.projectId));
    const added = active
      .filter((project) => !projects.some((row) => row.projectId === project.id) && !removedProjectIds.includes(project.id))
      .map((project): OwnProjectRow => ({
        key: crypto.randomUUID(),
        projectId: project.id,
        name: project.name,
        color: project.color ?? null,
        groupKey: groups.find((group) => group.groupId === project.groupId)?.key ?? null,
      }));
    projects = [...added, ...projects];
    addTrailingRows();
  }

  function projectRow(key: string): OwnProjectRow | undefined {
    return projects.find((row) => row.key === key);
  }

  function groupRow(key: string | null): OwnGroupRow | undefined {
    return groups.find((row) => row.key === key);
  }

  /** The failed attempt's messages go away once the person changes something. */
  function edited(): void {
    attempted = false;
    if (saveState.phase === "failed") saveState = { phase: "idle" };
  }

  function setProjectName(key: string, name: string): void {
    const row = projectRow(key);
    if (!row) return;
    if (isBlank(row)) row.color = nextColor();
    row.name = name;
    edited();
    addTrailingRows();
  }

  function setGroupName(key: string, name: string): void {
    const row = groupRow(key);
    if (!row) return;
    row.name = name;
    edited();
  }

  /** Puts each line of `lines` in its own row, the first one in the row `key`. */
  function pasteNames(key: string, lines: readonly string[]): void {
    const index = projects.findIndex((row) => row.key === key);
    const row = projects[index];
    const [first, ...rest] = lines;
    if (!row || first === undefined) return;
    if (isBlank(row)) row.color = nextColor();
    row.name = first;
    for (const [offset, name] of rest.entries()) projects.splice(index + 1 + offset, 0, newProjectRow(row.groupKey, name));
    edited();
    addTrailingRows();
    focusKey = rowsOf(row.groupKey).at(-1)?.key ?? null;
  }

  /** Cleans up after a field is left: an emptied new row goes away, and an emptied saved one gets its name back. */
  function settleProject(key: string): void {
    const row = projectRow(key);
    if (!row || row.name.trim()) return;
    if (row.projectId !== null) {
      row.name = store.projects.find((project) => project.id === row.projectId)?.name ?? row.name;
    } else if (rowsOf(row.groupKey).at(-1) !== row) {
      projects = projects.filter((candidate) => candidate.key !== key);
    }
  }

  function settleGroup(key: string): void {
    const row = groupRow(key);
    if (!row || row.groupId === null || row.name.trim()) return;
    row.name = store.visibleGroups().find((group) => group.id === row.groupId)?.name ?? row.name;
  }

  /** Focuses the row after `key` in its section. Returns false when `key` is the empty last row. */
  function focusNext(key: string): boolean {
    const row = projectRow(key);
    if (!row || isBlank(row)) return false;
    const rows = rowsOf(row.groupKey);
    focusKey = rows[rows.findIndex((candidate) => candidate.key === key) + 1]?.key ?? null;
    return true;
  }

  /** Focuses the row before `key` in its section, or the name of its group. Returns false when there is none. */
  function focusPrevious(key: string): boolean {
    const row = projectRow(key);
    if (!row) return false;
    const rows = rowsOf(row.groupKey);
    const previous = rows[rows.findIndex((candidate) => candidate.key === key) - 1]?.key ?? row.groupKey;
    if (previous === null) return false;
    focusKey = previous;
    return true;
  }

  function focusFirstProject(groupKey: string): void {
    focusKey = rowsOf(groupKey)[0]?.key ?? null;
  }

  /** Adds a group ready to be named, taking the project `projectKey` with it when given. */
  function addGroup(projectKey: string | null = null): void {
    const group: OwnGroupRow = { key: crypto.randomUUID(), groupId: null, name: "", color: nextColor() };
    groups.push(group);
    if (projectKey !== null) moveProject(projectKey, group.key);
    edited();
    addTrailingRows();
    focusKey = group.key;
  }

  /** Moves a project to the end of another section, or outside every group when `groupKey` is null. */
  function moveProject(key: string, groupKey: string | null): void {
    const row = projectRow(key);
    if (!row || row.groupKey === groupKey) return;
    row.groupKey = groupKey;
    const others = projects.filter((candidate) => candidate.key !== key);
    const blank = others.findLastIndex((candidate) => candidate.groupKey === groupKey && isBlank(candidate));
    projects = blank === -1 ? [...others, row] : [...others.slice(0, blank), row, ...others.slice(blank)];
    edited();
    addTrailingRows();
  }

  function canRemoveProject(row: OwnProjectRow): boolean {
    return row.projectId === null ? !isBlank(row) : created.has(row.projectId);
  }

  function canRemoveGroup(row: OwnGroupRow): boolean {
    return row.groupId === null || created.has(row.groupId);
  }

  function removeProject(key: string): void {
    const row = projectRow(key);
    if (!row || !canRemoveProject(row)) return;
    if (row.projectId !== null) removedProjectIds.push(row.projectId);
    projects = projects.filter((candidate) => candidate.key !== key);
    edited();
    addTrailingRows();
  }

  /** Takes a group away and leaves its projects outside every group. */
  function removeGroup(key: string): void {
    const row = groupRow(key);
    if (!row || !canRemoveGroup(row)) return;
    for (const project of rowsOf(key)) {
      if (!isBlank(project)) moveProject(project.key, null);
    }
    if (row.groupId !== null) removedGroupIds.push(row.groupId);
    projects = projects.filter((project) => project.groupKey !== key);
    groups = groups.filter((group) => group.key !== key);
    edited();
    addTrailingRows();
  }

  /** What is wrong with the name of the project or group `key`, or null. */
  function problem(key: string): OwnProjectProblem | null {
    if (saveState.phase === "failed" && saveState.key === key && saveState.nameTaken) return "nameTaken";
    const group = groupRow(key);
    if (group) {
      return !group.name.trim() && rowsOf(key).some((row) => !isBlank(row)) ? "groupUnnamed" : null;
    }
    const row = projectRow(key);
    if (!row || isBlank(row)) return null;
    const nameKey = projectNameKey(row.name);
    const first = rowsOf(row.groupKey).find((candidate) => projectNameKey(candidate.name) === nameKey);
    if (first && first.key !== key) return "nameTaken";
    const groupId = groupRow(row.groupKey)?.groupId ?? null;
    if (row.groupKey !== null && groupId === null) return null;
    // Hidden and archived projects have no row here but keep their names.
    const hidden = store.projects.some((project) =>
      project.status !== "active" && project.groupId === groupId && projectNameKey(project.name) === nameKey);
    return hidden ? "nameTaken" : null;
  }

  async function saveGroup(row: OwnGroupRow): Promise<void> {
    const name = normalizeProjectName(row.name);
    if (row.groupId === null) {
      const id = await store.addGroup(name, row.color);
      if (!id) return;
      row.groupId = id;
      created.add(id);
      return;
    }
    const saved = store.visibleGroups().find((group) => group.id === row.groupId);
    if (saved && name && saved.name !== name) await store.updateGroup(saved, { name });
  }

  async function saveProject(row: OwnProjectRow): Promise<void> {
    const name = normalizeProjectName(row.name);
    const groupId = groupRow(row.groupKey)?.groupId ?? null;
    if (row.projectId === null) {
      const id = await store.addProjectWithoutSelecting(groupId, name, row.color);
      if (!id) return;
      row.projectId = id;
      created.add(id);
      return;
    }
    const projectId = row.projectId;
    const saved = () => store.projects.find((project) => project.id === projectId);
    const moving = saved();
    if (moving && moving.groupId !== groupId) await store.moveProjectToGroup(moving, groupId);
    const renaming = saved();
    if (renaming && name) await store.renameProject(renaming, name);
  }

  /** Deletes what the person took back, before the rest is saved, so a name they reuse is free again. */
  async function saveRemovals(): Promise<void> {
    for (const id of [...removedProjectIds]) {
      if (store.projects.some((project) => project.id === id)) await store.removeProject(id);
      removedProjectIds = removedProjectIds.filter((candidate) => candidate !== id);
    }
  }

  async function saveGroupRemovals(): Promise<void> {
    for (const id of [...removedGroupIds]) {
      const group = store.visibleGroups().find((candidate) => candidate.id === id);
      if (group) await store.removeGroup(group);
      removedGroupIds = removedGroupIds.filter((candidate) => candidate !== id);
    }
  }

  /**
   * Saves every named project and group. Returns false, with the row to correct focused, when a name cannot be used or
   * a change fails; saving again continues where it stopped.
   */
  async function save(): Promise<boolean> {
    if (saveState.phase === "saving") return false;
    edited();
    const invalid = [...groups, ...projects].find((row) => problem(row.key) !== null);
    if (invalid) {
      attempted = true;
      focusKey = invalid.key;
      return false;
    }
    saveState = { phase: "saving" };
    let current: string | null = null;
    try {
      // An empty list has nothing to wait for, so a store that cannot load does not hold the person here.
      if (groups.some((row) => row.name.trim()) || projects.some((row) => !isBlank(row))) await store.ensureLoaded();
      await saveRemovals();
      for (const row of groups) {
        current = row.key;
        if (row.groupId !== null || row.name.trim()) await saveGroup(row);
      }
      for (const row of projects) {
        current = row.key;
        if (!isBlank(row)) await saveProject(row);
      }
      await saveGroupRemovals();
    } catch (error: unknown) {
      console.error("Failed to save the welcome projects", error);
      saveState = { phase: "failed", key: current, nameTaken: isProjectNameTakenError(error) };
      attempted = true;
      focusKey = current;
      return false;
    }
    groups = groups.filter((row) => row.groupId !== null);
    projects = projects.filter((row) => row.groupKey === null || groupRow(row.groupKey) !== undefined);
    saveState = { phase: "idle" };
    return true;
  }

  return {
    get groups(): readonly OwnGroupRow[] { return groups; },
    get saving(): boolean { return saveState.phase === "saving"; },
    /** Whether the last save failed for a reason other than a name. */
    get saveFailed(): boolean { return saveState.phase === "failed" && !saveState.nameTaken; },
    get attempted(): boolean { return attempted; },
    /** The row whose field the screen focuses next; the screen clears it with {@link clearFocus}. */
    get focusKey(): string | null { return focusKey; },
    clearFocus(): void { focusKey = null; },
    load,
    rowsOf,
    isBlank,
    setProjectName,
    setGroupName,
    pasteNames,
    settleProject,
    settleGroup,
    focusNext,
    focusPrevious,
    focusFirstProject,
    addGroup,
    moveProject,
    canRemoveProject,
    canRemoveGroup,
    removeProject,
    removeGroup,
    problem,
    save,
  };
}
