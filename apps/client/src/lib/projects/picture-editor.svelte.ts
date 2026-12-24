import { onDestroy } from "svelte";
import { pickProjectPictureFile } from "$lib/api/project-picture-picker";
import { getLocalization } from "$lib/i18n/translator.svelte";
import { userErrorMessage } from "$lib/i18n/user-errors";
import { PROFILE_IMAGE_DEFAULT_CROP, type ProfileImageCrop } from "$lib/profile/identity";
import { storableProjectImageCrop } from "./image";
import type { ProjectImage } from "./types";

/** The project or group whose image changes, read again at each use since the choice of a file takes time. */
export interface ProjectPictureTarget {
  image: () => ProjectImage | undefined;
  setImage: (image: ProjectImage) => void;
}

/** An open crop dialog; `fromUpload` marks an image that is not the current one yet. */
interface ProjectCropEditor {
  target: ProjectPictureTarget;
  path: string;
  crop: ProfileImageCrop;
  fromUpload: boolean;
}

/** What the surface around a project picture does when its image changes. */
export interface ProjectPictureHost {
  /** Deletes a picked file that did not become the picture, unless the host shows it elsewhere. */
  discard: (path: string) => void;
  /** Receives why an image could not be used, or null once the person tries again. */
  onError: (message: string | null) => void;
  onCropOpened?: () => void;
  onCropClosed?: () => void;
}

/**
 * Picks and crops the image of a project or a project group. The host draws the crop dialog while `cropEditor` is set
 * and decides when a change is saved. Call it while a component initializes, since it cleans up with that component.
 */
export function createProjectPictureEditor(host: ProjectPictureHost) {
  const { t } = getLocalization();
  let picking = $state(false);
  let cropEditor = $state.raw<ProjectCropEditor | null>(null);
  let disposed = false;

  onDestroy(() => {
    disposed = true;
    const editor = cropEditor;
    cropEditor = null;
    if (editor?.fromUpload) host.discard(editor.path);
  });

  function openCrop(editor: ProjectCropEditor): void {
    cropEditor = editor;
    host.onCropOpened?.();
  }

  /** Pick an image, then crop it before it becomes the picture. */
  async function choose(target: ProjectPictureTarget): Promise<void> {
    if (picking) return;
    host.onError(null);
    picking = true;
    try {
      const picked = await pickProjectPictureFile(t("projects.picture.pickerTitle"));
      if (!picked) return;
      const path = picked.relativePath;
      if (disposed) {
        host.discard(path);
        return;
      }
      const current = target.image();
      openCrop({
        target,
        path,
        crop: { ...(current?.path === path ? current.crop : PROFILE_IMAGE_DEFAULT_CROP) },
        fromUpload: true,
      });
    } catch (error) {
      console.warn("Project picture could not be picked:", error);
      if (!disposed) host.onError(userErrorMessage(error, t("projects.picture.updateFailed")));
    } finally {
      picking = false;
    }
  }

  function adjust(target: ProjectPictureTarget): void {
    const image = target.image();
    if (image && !picking) openCrop({ target, path: image.path, crop: { ...image.crop }, fromUpload: false });
  }

  function closeCrop(): void {
    cropEditor = null;
    host.onCropClosed?.();
  }

  /** Make the cropped image the picture; an adjusted one keeps whether it shows. */
  function applyCrop(crop: ProfileImageCrop): void {
    const editor = cropEditor;
    if (!editor) return;
    const shown = editor.fromUpload || (editor.target.image()?.shown ?? true);
    editor.target.setImage({ path: editor.path, crop: storableProjectImageCrop(crop), shown });
    closeCrop();
  }

  function cancelCrop(): void {
    const editor = cropEditor;
    if (!editor) return;
    closeCrop();
    if (editor.fromUpload) host.discard(editor.path);
  }

  return {
    /** Whether the file picker is open or its file is being copied. */
    get picking(): boolean { return picking; },
    get cropEditor(): Readonly<ProjectCropEditor> | null { return cropEditor; },
    choose,
    adjust,
    applyCrop,
    cancelCrop,
  };
}
