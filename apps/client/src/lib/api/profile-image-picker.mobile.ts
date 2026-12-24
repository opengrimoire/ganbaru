import { invoke } from "@tauri-apps/api/core";
import { pickBrowserImageDataUrl } from "$lib/api/browser-image-picker";
import type { ProfileImageAsset } from "$lib/api/profile-image";

/** Open Android's document UI and copy a validated image into managed profile assets. */
export async function pickProfileImageFile(title: string): Promise<ProfileImageAsset | null> {
  const dataUrl = await pickBrowserImageDataUrl(title);
  return dataUrl === null ? null : invoke<ProfileImageAsset>("profile_image_save_data_url", { dataUrl });
}
