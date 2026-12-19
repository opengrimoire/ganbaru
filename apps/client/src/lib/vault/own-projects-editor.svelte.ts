import { isProjectNameTakenError } from "$lib/api/projects";
import type { EventColor } from "$lib/calendar/types";
import { nextAutomaticColor } from "$lib/projects/automatic-color";
import { withoutProjectIcon, withProjectIcon, withProjectImage, type ProjectPicture } from "$lib/projects/image";
import { projectUpdatePayload } from "$lib/projects/snapshot/update-payloads";
import { normalizeProjectName, projectNameKey } from "$lib/projects/text";
import type { ProjectImage } from "$lib/projects/types";
import type { PictureIcon } from "$lib/profile/picture-icon";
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
  | "updateProject"
  | "moveProjectToGroup"
  | "removeProject"
>;

/** The picture of a project or group on the screen. */
interface OwnPicture extends ProjectPicture {
  /** Picked automatically until the person picks one, so neighbors differ. It stays under an image for when that goes. */
  color: EventColor | null;
  /** Whether the person changed the picture here and it is not saved yet. */
  pictureEdited: boolean;
}

/** One project on the screen. */
export interface OwnProjectRow extends OwnPicture {
  readonly key: string;
  /** The saved project, or null until it is created. */
  projectId: string | null;
  name: string;
  /** The {@link OwnGroupRow.key} of its group, or null outside every group. */
  groupKey: string | null;
}

/** One group on the screen. */
export interface OwnGroupRow extends OwnPicture {
  readonly key: string;
  /** The saved group, or null until it is created. */
  groupId: string | null;
  name: string;
}

/** Why a name keeps the screen from saving. */
export type OwnProjectProblem = "nameTaken" | "projectUnnamed" | "groupUnnamed";

type SaveState =
  | { phase: "idle" }
  | { phase: "saving" }
  | { phase: "failed"; key: string | null; nameTaken: boolean };

/** The projects and groups being written on the welcome screen where the person adds their own projects. */
export type OwnProjectsEditor = ReturnType<typeof createOwnProjectsEditor>;

/**
 * Edits the person's projects and groups, with their names and pictures, as a list saved together by {@link OwnProjectsEditor.save} since
 * creating a project also creates its folder under that name. Every section of the list ends with an empty row to type
 * the next project into; empty rows are never saved. It outlives its screen, so going back and forth keeps the names,
 * and what it saved becomes editable rows instead of being created again.
 *
 * @param deleteImage - Deletes a picked image file unless something saved uses it.
 */
export function createOwnProjectsEditor(store: OwnProjectsStore, deleteImage: (path: string) => void) {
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
    return { key: crypto.randomUUID(), projectId: null, name, color: nextColor(), image: undefined, icon: undefined, pictureEdited: false, groupKey };
  }

  function rowsOf(groupKey: string | null): OwnProjectRow[] {
    return projects.filter((row) => row.groupKey === groupKey);
  }

  function isBlank(row: OwnProjectRow): boolean {
    return row.projectId === null && !row.name.trim() && row.image === undefined && !row.icon?.shown;
  }

  /** The groups a project can move to: the named ones, and its own even before it has a name. */
  function groupChoices(project: OwnProjectRow): OwnGroupRow[] {
    return groups.filter((group) => group.name.trim() !== "" || group.key === project.groupKey);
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
      groups.push({
        key: crypto.randomUUID(),
        groupId: group.id,
        name: group.name,
        color: group.color ?? null,
        image: group.image,
        icon: group.icon,
        pictureEdited: false,
      });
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
        image: project.image,
        icon: project.icon,
        pictureEdited: false,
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

  function placeRow(key: string): OwnProjectRow | OwnGroupRow | undefined {
    return projectRow(key) ?? groupRow(key);
  }

  /** The failed attempt's messages go away once the person changes something. */
  function edited(): void {
    attempted = false;
    if (saveState.phase === "failed") saveState = { phase: "idle" };
  }

  function setProjectName(key: string, name: string): void {
    const row = projectRow(key);
    if (!row) return;
    if (isBlank(row) && !row.pictureEdited) row.color = nextColor();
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

  function setColor(key: string, color: EventColor): void {
    const row = placeRow(key);
    if (!row) return;
    row.color = color;
    row.pictureEdited = true;
    edited();
  }

  /** Shows `image` as the picture of the project or group `key`, or its icon or initials without one. */
  function setImage(key: string, image: ProjectImage | undefined): void {
    const row = placeRow(key);
    if (!row) {
      if (image) discardImage(image.path);
      return;
    }
    const replaced = row.image;
    setPicture(row, withProjectImage(row, image));
    if (replaced) discardImage(replaced.path);
  }

  /** Shows `icon` as the picture of the project or group `key`. */
  function setIcon(key: string, icon: PictureIcon): void {
    const row = placeRow(key);
    if (row) setPicture(row, withProjectIcon(row, icon));
  }

  /** Takes the icon of the project or group `key` away, back to the image it had or its initials. */
  function removeIcon(key: string): void {
    const row = placeRow(key);
    if (row) setPicture(row, withoutProjectIcon(row));
  }

  function setPicture(row: OwnProjectRow | OwnGroupRow, picture: ProjectPicture): void {
    row.image = picture.image;
    row.icon = picture.icon;
    row.pictureEdited = true;
    edited();
    if ("groupKey" in row) {
      // Without an image or an icon, an unnamed row is the empty one to type into.
      if (isBlank(row)) projects = projects.filter((other) => other.key === row.key || other.groupKey !== row.groupKey || !isBlank(other));
      addTrailingRows();
    }
  }

  /** Deletes an image file no row shows. Files are named by their content, so two rows can share one. */
  function discardImage(path: string): void {
    if (![...groups, ...projects].some((row) => row.image?.path === path)) deleteImage(path);
  }

  /** Puts each line of `lines` in its own row, the first one in the row `key`. */
  function pasteNames(key: string, lines: readonly string[]): void {
    const index = projects.findIndex((row) => row.key === key);
    const row = projects[index];
    const [first, ...rest] = lines;
    if (!row || first === undefined) return;
    if (isBlank(row) && !row.pictureEdited) row.color = nextColor();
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
    } else if (isBlank(row) && rowsOf(row.groupKey).at(-1) !== row) {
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
    const group: OwnGroupRow = { key: crypto.randomUUID(), groupId: null, name: "", color: nextColor(), image: undefined, icon: undefined, pictureEdited: false };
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
    if (row.image) discardImage(row.image.path);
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
    if (row.image) discardImage(row.image.path);
    edited();
    addTrailingRows();
  }

  /** What is wrong with the name of the project or group `key`, or null. */
  function problem(key: string): OwnProjectProblem | null {
    if (saveState.phase === "failed" && saveState.key === key && saveState.nameTaken) return "nameTaken";
    const group = groupRow(key);
    if (group) {
      const used = group.image !== undefined || group.icon?.shown || rowsOf(key).some((row) => !isBlank(row));
      return !group.name.trim() && used ? "groupUnnamed" : null;
    }
    const row = projectRow(key);
    if (!row || isBlank(row)) return null;
    if (!row.name.trim()) return "projectUnnamed";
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

  /** Fails the save of a picture whose project or group the store does not show yet, so that trying again stores it. */
  function requireSavedPicture(row: OwnPicture): void {
    if (row.pictureEdited) throw new Error("The project or group of an edited picture is not loaded");
  }

  async function saveGroup(row: OwnGroupRow): Promise<void> {
    const name = normalizeProjectName(row.name);
    if (row.groupId === null) {
      const id = await store.addGroup(name, row.color);
      if (!id) return;
      row.groupId = id;
      created.add(id);
      // Creating it stored the color already.
      if (!row.image && !row.icon) row.pictureEdited = false;
    }
    const saved = store.visibleGroups().find((group) => group.id === row.groupId);
    if (!saved) return requireSavedPicture(row);
    if (!row.pictureEdited && (!name || saved.name === name)) return;
    const picture = row.pictureEdited ? { color: row.color ?? undefined, image: row.image, icon: row.icon } : {};
    await store.updateGroup(saved, { name: name || saved.name, ...picture });
    row.pictureEdited = false;
  }

  async function saveProject(row: OwnProjectRow): Promise<void> {
    const name = normalizeProjectName(row.name);
    const groupId = groupRow(row.groupKey)?.groupId ?? null;
    if (row.projectId === null) {
      const id = await store.addProjectWithoutSelecting(groupId, name, row.color);
      if (!id) return;
      row.projectId = id;
      created.add(id);
      // Creating it stored the color already.
      if (!row.image && !row.icon) row.pictureEdited = false;
    }
    const projectId = row.projectId;
    const saved = () => store.projects.find((project) => project.id === projectId);
    const moving = saved();
    if (moving && moving.groupId !== groupId) await store.moveProjectToGroup(moving, groupId);
    const renaming = saved();
    if (renaming && name) await store.renameProject(renaming, name);
    const pictured = saved();
    if (!pictured) return requireSavedPicture(row);
    if (!row.pictureEdited) return;
    await store.updateProject(projectUpdatePayload(pictured, { color: row.color ?? undefined, image: row.image, icon: row.icon }));
    row.pictureEdited = false;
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

  /** Deletes the picked images that were never saved, once the screens go away. */
  function dispose(): void {
    // A running save still stores its images.
    if (saveState.phase === "saving") return;
    const unsaved = new Set([...groups, ...projects].flatMap((row) => row.pictureEdited && row.image ? [row.image.path] : []));
    for (const path of unsaved) deleteImage(path);
  }

  return {
    get groups(): readonly OwnGroupRow[] { return groups; },
    get saving(): boolean { return saveState.phase === "saving"; },
    /** Whether the last save failed for a reason other than a name. */
    get saveFailed(): boolean { return saveState.phase === "failed" && !saveState.nameTaken; },
    get attempted(): boolean { return attempted; },
    /** Whether a repeated name keeps the list from saving. */
    get nameTaken(): boolean { return [...groups, ...projects].some((row) => problem(row.key) === "nameTaken"); },
    /** The row whose field the screen focuses next; the screen clears it with {@link clearFocus}. */
    get focusKey(): string | null { return focusKey; },
    clearFocus(): void { focusKey = null; },
    load,
    rowsOf,
    groupChoices,
    isBlank,
    projectRow,
    groupRow,
    setProjectName,
    setGroupName,
    setColor,
    setImage,
    setIcon,
    removeIcon,
    discardImage,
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
    dispose,
  };
}
