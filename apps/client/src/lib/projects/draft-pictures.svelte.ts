import { onDestroy } from "svelte";
import { SvelteMap } from "svelte/reactivity";
import { deleteProjectIconAssetsIfUnreferenced } from "$lib/api/project-icons";
import type { EventColor } from "$lib/calendar/types";
import type { ProjectPicture } from "$lib/projects/image";

/** The picture a project or group is created with. */
export type DraftPicture = ProjectPicture & { color: EventColor | null };

/**
 * The pictures of the projects and groups a surface is about to create, one per creator. A creator starts on the
 * automatic color. An image that no created project or group ends up with is deleted, at the latest when the surface
 * goes away. Call it while a component initializes, since it cleans up with that component.
 */
export function createDraftPictures<Creator extends string>(automaticColor: () => EventColor) {
  const chosen = new SvelteMap<Creator, DraftPicture>();
  /** Images of creations that have not settled, which may already belong to the new project or group. */
  const submitted = new Set<string>();
  let disposed = false;

  onDestroy(() => {
    disposed = true;
    for (const picture of chosen.values()) deleteUnused(picture.image?.path);
  });

  function deleteUnused(path: string | undefined): void {
    if (!path || submitted.has(path)) return;
    if (!disposed && [...chosen.values()].some((picture) => picture.image?.path === path)) return;
    void deleteProjectIconAssetsIfUnreferenced([path]).catch((error: unknown) => {
      console.error("Failed to delete the picture of a discarded project draft", error);
    });
  }

  function get(creator: Creator): DraftPicture {
    return chosen.get(creator) ?? { color: automaticColor(), image: undefined, icon: undefined };
  }

  function set(creator: Creator, picture: DraftPicture): void {
    const replaced = chosen.get(creator)?.image?.path;
    chosen.set(creator, picture);
    deleteUnused(replaced);
  }

  /** Return a creator to the automatic color, deleting an image picked for it. */
  function clear(creator: Creator): void {
    const removed = chosen.get(creator)?.image?.path;
    chosen.delete(creator);
    deleteUnused(removed);
  }

  /** Create with the chosen picture, which stays chosen when `create` fails. */
  async function submit<Result>(creator: Creator, create: (picture: DraftPicture) => Promise<Result>): Promise<Result> {
    const picture = get(creator);
    const path = picture.image?.path;
    if (path) submitted.add(path);
    try {
      const result = await create(picture);
      clear(creator);
      if (path) submitted.delete(path);
      return result;
    } catch (error: unknown) {
      if (path) submitted.delete(path);
      if (disposed) deleteUnused(path);
      throw error;
    }
  }

  return { get, set, clear, submit };
}
