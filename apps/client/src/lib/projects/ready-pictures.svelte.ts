import { untrack } from "svelte";
import { projectIconAssetUrl } from "$lib/api/project-icons";
import { drawnPictureIcon, pictureIconEmoji, type PictureIcon } from "$lib/profile/picture-icon";
import { loadLucideIconNode } from "$lib/projects/icons/lucide-node";
import type { ProjectImage } from "$lib/projects/types";
import { projectPictureFiles } from "$lib/stores/project-picture-files.svelte";
import { onActiveVaultIdentityChange } from "$lib/vault/active-vault";

/** An image an avatar can draw in its first frame, since its bytes and its size are known. */
export interface ReadyPicture {
  readonly url: string;
  readonly width: number;
  readonly height: number;
}

/** What a project or a project group is drawn from. */
export interface PicturedPlace {
  readonly image?: ProjectImage | null;
  readonly icon?: PictureIcon | null;
}

/** Most encoded characters held ready. The images past it load when their avatar shows. */
const READY_PICTURES_MAX_ENCODED_LENGTH = 16 * 1024 * 1024;

/** Ready images by managed path. Holding the element keeps the browser's copy, so another element shows it at once. */
const ready = new Map<string, { readonly picture: ReadyPicture; readonly element: HTMLImageElement }>();
let wantedPaths: ReadonlySet<string> = new Set();
let encodedLength = 0;

function release(path: string): void {
  const entry = ready.get(path);
  if (!entry) return;
  ready.delete(path);
  encodedLength -= entry.picture.url.length;
}

onActiveVaultIdentityChange(() => {
  ready.clear();
  wantedPaths = new Set();
  encodedLength = 0;
});

async function prepareImage(path: string): Promise<void> {
  if (ready.has(path)) return;
  const url = await projectIconAssetUrl(path);
  const element = new Image();
  element.src = url;
  await element.decode();
  if (!wantedPaths.has(path) || ready.has(path)) return;
  if (encodedLength + url.length > READY_PICTURES_MAX_ENCODED_LENGTH) return;
  ready.set(path, { picture: { url, width: element.naturalWidth, height: element.naturalHeight }, element });
  encodedLength += url.length;
}

/** The image of `path` when an avatar can draw it without waiting. */
export function readyProjectPicture(path: string): ReadyPicture | undefined {
  return ready.get(path)?.picture;
}

/**
 * Loads the pictures of `places` ahead of the avatars that show them, and releases the images no longer among them. A
 * file that cannot be read, such as one sync has yet to deliver, is left to its avatar, which shows the initials.
 */
export async function keepProjectPicturesReady(places: readonly PicturedPlace[]): Promise<void> {
  const paths = new Set(places.flatMap(({ image }) => (image?.shown ? [image.path] : [])));
  const icons = new Set(places.flatMap(({ image, icon }) => {
    const name = drawnPictureIcon(icon, image?.shown ?? false);
    return name === null || pictureIconEmoji(name) !== null ? [] : [name];
  }));
  wantedPaths = paths;
  for (const path of [...ready.keys()]) if (!paths.has(path)) release(path);
  const results = await Promise.allSettled([...[...paths].map((path) => prepareImage(path)), ...[...icons].map((name) => loadLucideIconNode(name))]);
  const failures = results.flatMap((result) => (result.status === "rejected" ? [result.reason as unknown] : []));
  if (failures.length > 0) console.warn("Some project pictures could not load ahead of their avatars", failures);
}

/**
 * Keeps the pictures of an app window's projects and groups ready for as long as the calling component lives.
 * @param places - Every project and group, or null until they are loaded.
 */
export function useReadyProjectPictures(places: () => readonly PicturedPlace[] | null): void {
  // The projects change with every edit, so only a change of what they draw loads pictures again.
  const drawn = $derived.by(() => {
    const current = places();
    return current && JSON.stringify(current.map(({ image, icon }) => [image?.path, image?.shown, icon?.name, icon?.shown]));
  });
  $effect(() => {
    void projectPictureFiles.revision;
    if (drawn === null) return;
    void keepProjectPicturesReady(untrack(places) ?? []);
  });
}
