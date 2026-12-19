import { describe, expect, it, vi } from "vitest";
import { projectIconFromRow, projectImageFromRow } from "$lib/projects/image";
import type { Project, ProjectGroup, ProjectImage } from "$lib/projects/types";
import { createOwnProjectsEditor, type OwnProjectsEditor, type OwnProjectsStore } from "./own-projects-editor.svelte";

type SavedProject = Pick<Project, "id" | "name" | "groupId" | "status" | "color" | "image" | "icon">;
type SavedGroup = Pick<ProjectGroup, "id" | "name" | "color" | "image" | "icon">;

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
      record("image" in patch ? `picture group ${group.name}` : `rename group ${group.name} to ${patch.name}`);
      groups = groups.map((candidate) => candidate.id === group.id ? { ...candidate, ...patch } : candidate);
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
    updateProject: async (update) => {
      const project = projects.find((candidate) => candidate.id === update.id)!;
      record(`picture ${project.name}`);
      const { path, centerX, centerY, zoom, enabled } = update.image;
      const image = projectImageFromRow({
        image_path: path,
        image_center_x: centerX,
        image_center_y: centerY,
        image_zoom: zoom,
        image_enabled: Number(enabled),
      });
      const icon = projectIconFromRow({ icon_name: update.icon.name, icon_enabled: Number(update.icon.enabled) });
      projects = projects.map((candidate) => candidate.id === update.id ? { ...candidate, color: update.color ?? undefined, image, icon } : candidate);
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
  return { store, log, failNext: (entry: string) => { failOn = entry; }, saved: () => projects, savedGroups: () => groups };
}

/** Types a name into the empty last row of a section and returns its key. */
function type(editor: OwnProjectsEditor, name: string, groupKey: string | null = null): string {
  const key = editor.rowsOf(groupKey).at(-1)!.key;
  editor.setProjectName(key, name);
  return key;
}

const picture = (file: string): ProjectImage => ({ path: `project-icons/${file}`, crop: { x: 0.25, y: 0.5, zoom: 2 }, shown: true });

const names = (editor: OwnProjectsEditor, groupKey: string | null = null) => editor.rowsOf(groupKey).map((row) => row.name);

describe("own projects editor", () => {
  it("always ends a section with one empty row and gives neighbors different colors", () => {
    const editor = createOwnProjectsEditor(fakeStore().store, () => {});
    expect(names(editor)).toEqual([""]);
    type(editor, "Novel");
    type(editor, "Thesis");
    expect(names(editor)).toEqual(["Novel", "Thesis", ""]);
    const [novel, thesis] = editor.rowsOf(null);
    expect(novel.color).not.toBe(thesis.color);
  });

  it("saves nothing for an empty list, even when the store cannot load", async () => {
    const { store, log } = fakeStore();
    const editor = createOwnProjectsEditor({ ...store, projects: [], ensureLoaded: () => Promise.reject(new Error("offline")) }, () => {});
    expect(await editor.save()).toBe(true);
    expect(log).toEqual([]);
  });

  it("creates groups before the projects in them, with the colors shown", async () => {
    const { store, log, saved } = fakeStore();
    const editor = createOwnProjectsEditor(store, () => {});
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
    const editor = createOwnProjectsEditor(store, () => {});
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
    const editor = createOwnProjectsEditor(store, () => {});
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
    const editor = createOwnProjectsEditor(store, () => {});
    await editor.load();
    type(editor, "Novel");
    const repeated = type(editor, "novel");
    const archived = type(editor, "garden");
    expect(editor.problem(repeated)).toBe("nameTaken");
    expect(editor.problem(archived)).toBe("nameTaken");
    expect(editor.nameTaken).toBe(true);
    expect(await editor.save()).toBe(false);
    expect(editor.focusKey).toBe(repeated);
    editor.removeProject(archived);
    editor.addGroup(repeated);
    const group = editor.groups[0].key;
    expect(editor.problem(repeated)).toBeNull();
    expect(editor.nameTaken).toBe(false);
    expect(editor.problem(group)).toBe("groupUnnamed");
    expect(await editor.save()).toBe(false);
    expect(editor.focusKey).toBe(group);
    expect(log).toEqual([]);
  });

  it("leaves the projects of a removed group outside every group", async () => {
    const { store, saved } = fakeStore();
    const editor = createOwnProjectsEditor(store, () => {});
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
    const editor = createOwnProjectsEditor(store, () => {});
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
    const editor = createOwnProjectsEditor(fakeStore().store, () => {});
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
  it("leaves saved pictures alone until one is changed, then keeps the rest of it", async () => {
    const { store, log, saved, savedGroups } = fakeStore({
      projects: [
        { id: "garden", name: "Garden", groupId: "home", status: "active", color: 4, image: picture("garden.webp") },
        { id: "novel", name: "Novel", groupId: null, status: "active", color: 5, image: picture("novel.webp") },
      ],
      groups: [{ id: "home", name: "Home", color: 6, image: picture("home.webp") }],
    });
    const editor = createOwnProjectsEditor(store, () => {});
    await editor.load();
    const novel = editor.rowsOf(null)[0];
    const group = editor.groups[0];
    expect([novel.color, novel.image, group.image]).toEqual([5, picture("novel.webp"), picture("home.webp")]);
    expect(await editor.save()).toBe(true);
    expect(log).toEqual([]);

    editor.setColor(novel.key, 9);
    editor.setImage(group.key, undefined);
    expect(await editor.save()).toBe(true);
    expect(log.toSorted()).toEqual(["picture Novel", "picture group Home"]);
    expect(saved().find((project) => project.id === "novel")).toMatchObject({ color: 9, image: picture("novel.webp") });
    expect(savedGroups()[0]).toMatchObject({ name: "Home", color: 6, image: undefined });

    expect(await editor.save()).toBe(true);
    expect(log).toHaveLength(2);
  });

  it("gives new projects and groups their picture once they exist, and only that after a failure", async () => {
    const { store, log, failNext, saved, savedGroups } = fakeStore();
    const editor = createOwnProjectsEditor(store, () => {});
    const novel = type(editor, "Novel");
    editor.setColor(novel, 9);
    editor.setImage(novel, picture("novel.webp"));
    editor.addGroup(novel);
    const group = editor.groups[0];
    editor.setGroupName(group.key, "Writing");
    editor.setImage(group.key, picture("writing.webp"));
    failNext("picture Novel");
    expect(await editor.save()).toBe(false);
    expect(await editor.save()).toBe(true);
    expect(log).toEqual(["add group Writing", "picture group Writing", "add Novel to group-Writing", "picture Novel"]);
    expect(saved()[0]).toMatchObject({ color: 9, image: picture("novel.webp") });
    expect(savedGroups()[0].image).toEqual(picture("writing.webp"));
  });

  it("fails instead of dropping a picture whose project is not listed yet, and stores it on the next try", async () => {
    const { store, log, saved } = fakeStore();
    const deleted: string[] = [];
    let listed = false;
    const late: OwnProjectsStore = {
      ...store,
      get projects() { return listed ? saved() as Project[] : []; },
      visibleGroups: store.visibleGroups,
    };
    const editor = createOwnProjectsEditor(late, (path) => deleted.push(path));
    editor.setImage(type(editor, "Novel"), picture("novel.webp"));
    expect(await editor.save()).toBe(false);
    listed = true;
    expect(await editor.save()).toBe(true);
    expect(log).toEqual(["add Novel to null", "picture Novel"]);
    editor.dispose();
    expect(deleted).toEqual([]);
  });

  it("keeps an unsaved picture when the screen opens again", async () => {
    const { store } = fakeStore({ projects: [{ id: "novel", name: "Novel", groupId: null, status: "active", color: 5 }] });
    const editor = createOwnProjectsEditor(store, () => {});
    await editor.load();
    const key = editor.rowsOf(null)[0].key;
    editor.setImage(key, picture("novel.webp"));
    await editor.load();
    expect(editor.projectRow(key)).toMatchObject({ image: picture("novel.webp"), pictureEdited: true });
  });

  it("asks for the name of a project that only has a picture", async () => {
    const { store, log } = fakeStore();
    const editor = createOwnProjectsEditor(store, () => {});
    const key = editor.rowsOf(null)[0].key;
    editor.setImage(key, picture("novel.webp"));
    expect(names(editor)).toEqual(["", ""]);
    expect(editor.problem(key)).toBe("projectUnnamed");
    expect(await editor.save()).toBe(false);
    expect(log).toEqual([]);
    editor.setImage(key, undefined);
    expect(editor.rowsOf(null).map((row) => row.key)).toEqual([key]);
    expect(await editor.save()).toBe(true);
  });

  it("saves an icon chosen before or after the project exists and keeps the image it replaced", async () => {
    const { store, log, saved, savedGroups } = fakeStore();
    const deleted: string[] = [];
    const editor = createOwnProjectsEditor(store, (path) => deleted.push(path));
    const novel = type(editor, "Novel");
    editor.setImage(novel, picture("novel.webp"));
    editor.setIcon(novel, { name: "feather", shown: true });
    editor.addGroup(novel);
    const group = editor.groups[0];
    editor.setGroupName(group.key, "Writing");
    editor.setIcon(group.key, { name: "pen", shown: true });
    expect(await editor.save()).toBe(true);
    const hidden = { ...picture("novel.webp"), shown: false };
    expect(saved()[0]).toMatchObject({ image: hidden, icon: { name: "feather", shown: true } });
    expect(savedGroups()[0].icon).toEqual({ name: "pen", shown: true });

    const before = log.length;
    editor.removeIcon(novel);
    expect(await editor.save()).toBe(true);
    expect(log.slice(before)).toEqual(["picture Novel"]);
    expect(saved()[0]).toMatchObject({ image: picture("novel.webp"), icon: undefined });
    expect(deleted).toEqual([]);
  });

  it("asks for the name of a place that only has an icon, until the icon is turned off", async () => {
    const { store, log } = fakeStore();
    const editor = createOwnProjectsEditor(store, () => {});
    const key = editor.rowsOf(null)[0].key;
    editor.setIcon(key, { name: "feather", shown: true });
    expect(names(editor)).toEqual(["", ""]);
    expect(editor.problem(key)).toBe("projectUnnamed");
    editor.setIcon(key, { name: "feather", shown: false });
    expect(editor.rowsOf(null).map((row) => row.key)).toEqual([key]);
    expect(editor.problem(key)).toBeNull();

    editor.addGroup();
    const group = editor.groups[0];
    editor.setIcon(group.key, { name: "pen", shown: true });
    expect(editor.problem(group.key)).toBe("groupUnnamed");
    expect(await editor.save()).toBe(false);
    expect(log).toEqual([]);
  });

  it("deletes a picked image once no row shows it", () => {
    const deleted: string[] = [];
    const editor = createOwnProjectsEditor(fakeStore().store, (path) => deleted.push(path));
    const novel = type(editor, "Novel");
    const thesis = type(editor, "Thesis");
    editor.setImage(novel, picture("same.webp"));
    editor.setImage(thesis, picture("same.webp"));
    editor.removeProject(novel);
    expect(deleted).toEqual([]);
    editor.setImage(thesis, { ...picture("same.webp"), crop: { x: 0.5, y: 0.5, zoom: 1 } });
    expect(deleted).toEqual([]);
    editor.setImage(thesis, picture("other.webp"));
    expect(deleted).toEqual(["project-icons/same.webp"]);
    editor.setImage(novel, picture("late.webp"));
    expect(deleted).toEqual(["project-icons/same.webp", "project-icons/late.webp"]);
    editor.dispose();
    expect(deleted.at(-1)).toBe("project-icons/other.webp");
  });

  it("keeps saved images when the screens go away", async () => {
    const deleted: string[] = [];
    const editor = createOwnProjectsEditor(fakeStore().store, (path) => deleted.push(path));
    editor.setImage(type(editor, "Novel"), picture("novel.webp"));
    expect(await editor.save()).toBe(true);
    editor.dispose();
    expect(deleted).toEqual([]);
  });
});
