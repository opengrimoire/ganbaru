// @vitest-environment jsdom

import { mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ProjectImage } from "$lib/projects/types";
import Host from "./DraftPicturesTestHost.svelte";
import type { createDraftPictures } from "./draft-pictures.svelte";

const deleteAssets = vi.hoisted(() => vi.fn(async (_paths: string[]) => undefined));
vi.mock("$lib/api/project-icons", () => ({ deleteProjectIconAssetsIfUnreferenced: deleteAssets }));

type Drafts = ReturnType<typeof createDraftPictures<string>>;

function image(path: string): ProjectImage {
  return { path, crop: { x: 0.5, y: 0.5, zoom: 1 }, shown: true };
}

describe("draft pictures", () => {
  let drafts: Drafts;
  let host: ReturnType<typeof mount> | null;

  beforeEach(() => {
    deleteAssets.mockClear();
    host = mount(Host, { target: document.body, props: { onReady: (ready: Drafts) => { drafts = ready; } } });
  });

  afterEach(async () => {
    if (host) await unmount(host);
    host = null;
  });

  async function leave(): Promise<void> {
    if (host) await unmount(host);
    host = null;
  }

  it("starts on the automatic color and keeps each creator's picture apart", () => {
    drafts.set("group", { color: 4, image: undefined, icon: { name: "rocket", shown: true } });
    expect(drafts.get("project")).toEqual({ color: 18, image: undefined, icon: undefined });
    expect(drafts.get("group").color).toBe(4);
  });

  it("deletes a replaced image unless another creator uses it", () => {
    drafts.set("group", { color: 4, image: image("a.png"), icon: undefined });
    drafts.set("project", { color: 4, image: image("a.png"), icon: undefined });
    drafts.set("group", { color: 4, image: undefined, icon: undefined });
    expect(deleteAssets).not.toHaveBeenCalled();
    drafts.clear("project");
    expect(deleteAssets).toHaveBeenCalledExactlyOnceWith(["a.png"]);
  });

  it("creates with the picture, forgets it, and leaves its image to the new project", async () => {
    drafts.set("project", { color: 7, image: image("a.png"), icon: undefined });
    const create = vi.fn(async () => "id");
    await expect(drafts.submit("project", create)).resolves.toBe("id");
    expect(create).toHaveBeenCalledWith({ color: 7, image: image("a.png"), icon: undefined });
    expect(drafts.get("project").image).toBeUndefined();
    await leave();
    expect(deleteAssets).not.toHaveBeenCalled();
  });

  it("keeps the picture after a failed creation and deletes its image when the surface goes away", async () => {
    drafts.set("project", { color: 7, image: image("a.png"), icon: undefined });
    await expect(drafts.submit("project", async () => { throw new Error("Disk busy"); })).rejects.toThrow("Disk busy");
    expect(drafts.get("project").image?.path).toBe("a.png");
    expect(deleteAssets).not.toHaveBeenCalled();
    await leave();
    expect(deleteAssets).toHaveBeenCalledExactlyOnceWith(["a.png"]);
  });

  it("decides about the image only once a creation the surface did not wait for settles", async () => {
    drafts.set("project", { color: 7, image: image("a.png"), icon: undefined });
    let fail: (error: Error) => void = () => undefined;
    const submission = drafts.submit("project", () => new Promise((_resolve, reject) => { fail = reject; }));
    await leave();
    expect(deleteAssets).not.toHaveBeenCalled();
    fail(new Error("Disk busy"));
    await expect(submission).rejects.toThrow("Disk busy");
    expect(deleteAssets).toHaveBeenCalledExactlyOnceWith(["a.png"]);
  });
});
