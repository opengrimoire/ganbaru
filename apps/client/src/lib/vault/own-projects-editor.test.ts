import { describe, expect, it, vi } from "vitest";
import type { Project, ProjectGroup } from "$lib/projects/types";
import { createOwnProjectsEditor, type OwnProjectsEditor, type OwnProjectsStore } from "./own-projects-editor.svelte";

type SavedProject = Pick<Project, "id" | "name" | "groupId" | "status" | "color">;
type SavedGroup = Pick<ProjectGroup, "id" | "name" | "color">;

/** A Projects store that keeps plain records, with a log of what the editor asked for. */
function fakeStore(initial: { projects?: SavedProject[]; groups?: SavedGroup[] } = {}) {
  let projects = initial.projects ?? [];
  let groups = initial.groups ?? [];
  const log: string[] = [];
  let failOn: string | null = null;
  const record = (entry: string) => {
    if (failOn !== null && entry === failOn) {
      failOn = null;
      throw new Error("The change failed");
    }
    log.push(entry);
  };
  const store = {
    ensureLoaded: async () => {},
    get projects() { return projects as Project[]; },
    visibleGroups: () => groups as ProjectGroup[],
    addGroup: async (name, color) => {
      record(`add group ${name}`);
      const id = `group-${name}`;
      groups = [...groups, { id, name, color: color ?? undefined }];
      return id;
    },
    updateGroup: async (group, patch) => {
      record(`rename group ${group.name} to ${patch.name}`);
      groups = groups.map((candidate) => candidate.id === group.id ? { ...candidate, name: patch.name ?? candidate.name } : candidate);
    },
    removeGroup: async (group) => {
      record(`remove group ${group.name}`);
      groups = groups.filter((candidate) => candidate.id !== group.id);
      projects = projects.map((project) => project.groupId === group.id ? { ...project, groupId: null } : project);
    },
    addProjectWithoutSelecting: async (groupId, name, color) => {
      record(`add ${name} to ${groupId}`);
      const id = `project-${name}`;
      projects = [...projects, { id, name, groupId, status: "active", color: color ?? undefined }];
      return id;
    },
    renameProject: async (project, name) => {
      if (project.name === name) return;
      record(`rename ${project.name} to ${name}`);
      projects = projects.map((candidate) => candidate.id === project.id ? { ...candidate, name } : candidate);
    },
    moveProjectToGroup: async (project, groupId) => {
      record(`move ${project.name} to ${groupId}`);
      projects = projects.map((candidate) => candidate.id === project.id ? { ...candidate, groupId } : candidate);
    },
    removeProject: async (id) => {
      record(`remove ${id}`);
      projects = projects.filter((project) => project.id !== id);
    },
  } satisfies OwnProjectsStore;
  return { store, log, failNext: (entry: string) => { failOn = entry; }, saved: () => projects };
}

/** Types a name into the empty last row of a section and returns its key. */
function type(editor: OwnProjectsEditor, name: string, groupKey: string | null = null): string {
  const key = editor.rowsOf(groupKey).at(-1)!.key;
  editor.setProjectName(key, name);
  return key;
}

const names = (editor: OwnProjectsEditor, groupKey: string | null = null) => editor.rowsOf(groupKey).map((row) => row.name);

describe("own projects editor", () => {
  it("always ends a section with one empty row and gives neighbors different colors", () => {
    const editor = createOwnProjectsEditor(fakeStore().store);
    expect(names(editor)).toEqual([""]);
    type(editor, "Novel");
    type(editor, "Thesis");
    expect(names(editor)).toEqual(["Novel", "Thesis", ""]);
    const [novel, thesis] = editor.rowsOf(null);
    expect(novel.color).not.toBe(thesis.color);
  });

  it("saves nothing for an empty list, even when the store cannot load", async () => {
    const { store, log } = fakeStore();
    const editor = createOwnProjectsEditor({ ...store, projects: [], ensureLoaded: () => Promise.reject(new Error("offline")) });
    expect(await editor.save()).toBe(true);
    expect(log).toEqual([]);
  });

  it("creates groups before the projects in them, with the colors shown", async () => {
    const { store, log, saved } = fakeStore();
    const editor = createOwnProjectsEditor(store);
    const key = type(editor, " Novel ");
    const color = editor.rowsOf(null)[0].color;
    editor.addGroup(key);
    const group = editor.groups[0];
    expect(editor.focusKey).toBe(group.key);
    editor.setGroupName(group.key, "Writing");
    type(editor, "Thesis");
    expect(await editor.save()).toBe(true);
    expect(log[0]).toBe("add group Writing");
    expect(log.slice(1).sort()).toEqual(["add Novel to group-Writing", "add Thesis to null"]);
    expect(saved().find((project) => project.name === "Novel")?.color).toBe(color);
  });

  it("changes what it already saved instead of creating it again", async () => {
    const { store, log } = fakeStore();
    const editor = createOwnProjectsEditor(store);
    const novel = type(editor, "Novel");
    const thesis = type(editor, "Thesis");
    await editor.save();
    log.length = 0;
    await editor.load();
    expect(names(editor)).toEqual(["Novel", "Thesis", ""]);
    editor.setProjectName(novel, "Book");
    editor.removeProject(thesis);
    expect(await editor.save()).toBe(true);
    expect(log).toEqual(["remove project-Thesis", "rename Novel to Book"]);
  });

  it("continues after a failed change without repeating the ones before it", async () => {
    const { store, log, failNext } = fakeStore();
    const editor = createOwnProjectsEditor(store);
    type(editor, "Novel");
    const thesis = type(editor, "Thesis");
    const consoleError = vi.spyOn(console, "error").mockImplementation(() => {});
    failNext("add Thesis to null");
    expect(await editor.save()).toBe(false);
    consoleError.mockRestore();
    expect(editor.saveFailed).toBe(true);
    expect(editor.focusKey).toBe(thesis);
    expect(await editor.save()).toBe(true);
    expect(log).toEqual(["add Novel to null", "add Thesis to null"]);
  });

  it("refuses a repeated name in a section and a group without a name, and points at them", async () => {
    const { store, log } = fakeStore({
      projects: [{ id: "old", name: "Garden", groupId: null, status: "archived" }],
    });
    const editor = createOwnProjectsEditor(store);
    await editor.load();
    type(editor, "Novel");
    const repeated = type(editor, "novel");
    const archived = type(editor, "garden");
    expect(editor.problem(repeated)).toBe("nameTaken");
    expect(editor.problem(archived)).toBe("nameTaken");
    expect(await editor.save()).toBe(false);
    expect(editor.focusKey).toBe(repeated);
    editor.removeProject(archived);
    editor.addGroup(repeated);
    const group = editor.groups[0].key;
    expect(editor.problem(repeated)).toBeNull();
    expect(editor.problem(group)).toBe("groupUnnamed");
    expect(await editor.save()).toBe(false);
    expect(editor.focusKey).toBe(group);
    expect(log).toEqual([]);
  });

  it("leaves the projects of a removed group outside every group", async () => {
    const { store, saved } = fakeStore();
    const editor = createOwnProjectsEditor(store);
    editor.addGroup();
    const group = editor.groups[0].key;
    editor.setGroupName(group, "Writing");
    type(editor, "Novel", group);
    await editor.save();
    editor.removeGroup(group);
    expect(names(editor)).toEqual(["Novel", ""]);
    expect(await editor.save()).toBe(true);
    expect(saved()).toMatchObject([{ name: "Novel", groupId: null }]);
    expect(store.visibleGroups()).toEqual([]);
  });

  it("keeps projects it did not create and puts an emptied name back", async () => {
    const { store } = fakeStore({
      projects: [{ id: "old", name: "Garden", groupId: "home", status: "active", color: 4 }],
      groups: [{ id: "home", name: "Home", color: 6 }],
    });
    const editor = createOwnProjectsEditor(store);
    await editor.load();
    const group = editor.groups[0];
    const garden = editor.rowsOf(group.key)[0];
    expect(editor.canRemoveGroup(group)).toBe(false);
    expect(editor.canRemoveProject(garden)).toBe(false);
    editor.setProjectName(garden.key, "");
    editor.settleProject(garden.key);
    expect(names(editor, group.key)).toEqual(["Garden", ""]);
  });

  it("splits pasted lines into rows and walks between them", () => {
    const editor = createOwnProjectsEditor(fakeStore().store);
    editor.pasteNames(editor.rowsOf(null)[0].key, ["Novel", "Thesis"]);
    expect(names(editor)).toEqual(["Novel", "Thesis", ""]);
    const [novel, thesis, blank] = editor.rowsOf(null);
    expect(editor.focusNext(novel.key)).toBe(true);
    expect(editor.focusKey).toBe(thesis.key);
    expect(editor.focusNext(blank.key)).toBe(false);
    expect(editor.focusPrevious(blank.key)).toBe(true);
    expect(editor.focusKey).toBe(thesis.key);
    expect(editor.focusPrevious(novel.key)).toBe(false);
  });
});
