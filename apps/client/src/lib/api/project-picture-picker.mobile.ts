import { pickBrowserImageDataUrl } from "$lib/api/browser-image-picker";
import { saveProjectIconImageDataUrl, type ProjectIconAsset } from "$lib/api/project-icons";

/** Open Android's document UI and copy a validated image into managed project pictures. */
export async function pickProjectPictureFile(title: string): Promise<ProjectIconAsset | null> {
  const dataUrl = await pickBrowserImageDataUrl(title);
  return dataUrl === null ? null : saveProjectIconImageDataUrl(dataUrl);
}
