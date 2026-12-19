import { pickProjectIconImageFile, type ProjectIconAsset } from "$lib/api/project-icons";

/** Open the desktop image picker and copy the selection into managed project pictures. */
export async function pickProjectPictureFile(title: string): Promise<ProjectIconAsset | null> {
  return pickProjectIconImageFile(title);
}
