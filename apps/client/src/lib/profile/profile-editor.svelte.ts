import { onDestroy } from "svelte";
import { deleteProfileImageFile } from "$lib/api/profile-image";
import { pickProfileImageFile } from "$lib/api/profile-image-picker";
import type { EventColor } from "$lib/calendar/types";
import { getLocalization } from "$lib/i18n/translator.svelte";
import { LocalizedError, userErrorMessage } from "$lib/i18n/user-errors";
import {
  PROFILE_IMAGE_DEFAULT_CROP,
  profileImageCropsEqual,
  type ProfileImageCrop,
} from "$lib/profile/identity";
import { drawnPictureIcon, pictureIconsEqual, type PictureIcon } from "$lib/profile/picture-icon";
import {
  PROFILE_DISPLAY_NAME_MAX_CHARS,
  PROFILE_FULL_NAME_MAX_CHARS,
  isProfileImage,
  normalizeProfileDisplayName,
  normalizeProfileFullName,
  type ProfileImage,
} from "$lib/stores/preference-options";
import { getPreferences } from "$lib/stores/preferences.svelte";
import { flushConfig } from "$lib/vault/config";

/** Open crop editor; `ownsFile` marks a newly picked file that Cancel must delete. */
interface ProfileCropEditor {
  image: ProfileImage;
  crop: ProfileImageCrop;
  fromUpload: boolean;
  ownsFile: boolean;
}

/** What the surface around a profile editor does when something in the editor changes. */
export interface ProfileEditorHost {
  /** Runs once a new display name is on disk, to refresh what shows the person's name. */
  onDisplayNameSaved?: () => Promise<unknown>;
  /** Runs when the crop dialog opens over the host. */
  onCropOpened?: () => void;
  /** Runs when the crop dialog closes, to return focus to the host. */
  onCropClosed?: () => void;
}

/**
 * Drafts of the person's names and picture over the saved preferences, shared by Settings > Profile and the welcome
 * tour. Names save on {@link ProfileEditor.saveNames} and when the component goes away; the picture saves as soon as it
 * changes. A change that arrives from another window or device replaces the drafts. Call it while a component
 * initializes, since it ties its effects and cleanup to that component.
 */
export function createProfileEditor(host: ProfileEditorHost = {}) {
  const preferences = getPreferences();
  const { t } = getLocalization();

  let draftDisplayName = $state(preferences.profileDisplayName);
  let draftFullName = $state(preferences.profileFullName);
  let draftImage = $state<ProfileImage | null>(preferences.profileImage);
  let draftImageCrop = $state<ProfileImageCrop>({ ...preferences.profileImageCrop });
  let draftUseImage = $state(preferences.profileUseImage);
  let draftIcon = $state<PictureIcon | undefined>(preferences.profileIcon);
  let draftColor = $state<EventColor>(preferences.profileColor);
  let cropEditor = $state<ProfileCropEditor | null>(null);
  let savingImage = $state(false);
  let saveError = $state<string | null>(null);
  /** Picked copy in `assets/profile/` that no saved preference references yet; leaving the host deletes it. */
  let pendingImagePath: string | null = null;
  let disposed = false;

  const draftImagePath = $derived(draftImage?.path ?? null);
  const imageShown = $derived(draftUseImage && draftImagePath !== null);
  const normalizedDisplayName = $derived(normalizeProfileDisplayName(draftDisplayName));
  const normalizedFullName = $derived(normalizeProfileFullName(draftFullName));
  const validationMessage = $derived.by(() => {
    if (!normalizedDisplayName.ok && normalizedDisplayName.reason === "too_long") {
      return t("settings.profileIdentity.nameTooLong", PROFILE_DISPLAY_NAME_MAX_CHARS);
    }
    if (!normalizedDisplayName.ok) return t("settings.profileIdentity.invalidName");
    if (!normalizedFullName.ok && normalizedFullName.reason === "too_long") {
      return t("settings.profileIdentity.fullNameTooLong", PROFILE_FULL_NAME_MAX_CHARS);
    }
    if (!normalizedFullName.ok) return t("settings.profileIdentity.invalidFullName");
    return null;
  });
  const pictureChanged = $derived(
    draftImagePath !== preferences.profileImagePath
      || draftUseImage !== preferences.profileUseImage
      || !pictureIconsEqual(draftIcon, preferences.profileIcon)
      || draftColor !== preferences.profileColor
      || !profileImageCropsEqual(draftImageCrop, preferences.profileImageCrop),
  );

  onDestroy(() => {
    disposed = true;
    void saveNames();
    const unsaved = new Set<string>();
    if (pendingImagePath) unsaved.add(pendingImagePath);
    if (cropEditor?.ownsFile) unsaved.add(cropEditor.image.path);
    for (const path of unsaved) {
      void deleteProfileImageFile(path).catch((error: unknown) => {
        console.error("Failed to delete a discarded profile picture", error);
      });
    }
  });

  $effect(() => {
    draftDisplayName = preferences.profileDisplayName;
  });

  $effect(() => {
    draftFullName = preferences.profileFullName;
  });

  // Every picture edit saves within the same task, so by the time this runs the drafts only differ from a change that
  // came from elsewhere.
  $effect(() => {
    draftImage = preferences.profileImage;
    draftImageCrop = { ...preferences.profileImageCrop };
    draftUseImage = preferences.profileUseImage;
    draftIcon = preferences.profileIcon;
    draftColor = preferences.profileColor;
  });

  /**
   * Save both names when they are valid and differ from the stored ones; invalid names stay in the fields with their
   * message.
   */
  async function saveNames(): Promise<void> {
    const displayName = normalizeProfileDisplayName(draftDisplayName);
    const fullName = normalizeProfileFullName(draftFullName);
    if (!displayName.ok || !fullName.ok) return;
    const displayNameChanged = displayName.value !== preferences.profileDisplayName;
    const fullNameChanged = fullName.value !== preferences.profileFullName;
    if (!displayNameChanged && !fullNameChanged) return;

    saveError = null;
    try {
      if (displayNameChanged && !preferences.setProfileDisplayName(displayName.value)) {
        saveError = t("settings.profileIdentity.invalidName");
        return;
      }
      if (fullNameChanged && !preferences.setProfileFullName(fullName.value)) {
        saveError = t("settings.profileIdentity.invalidFullName");
        return;
      }
      draftDisplayName = displayName.value;
      draftFullName = fullName.value;
      if (!displayNameChanged) return;
      await flushConfig();
      await host.onDisplayNameSaved?.();
    } catch (error) {
      console.warn("Profile could not be saved:", error);
      saveError = userErrorMessage(error, t("settings.profileIdentity.saveFailed"));
    }
  }

  function revertNames(): void {
    draftDisplayName = preferences.profileDisplayName;
    draftFullName = preferences.profileFullName;
    saveError = null;
  }

  /** Save the picture draft right after it changes. */
  async function persistPicture(): Promise<void> {
    if (!pictureChanged) return;
    savingImage = true;
    try {
      await savePicture();
    } catch (error) {
      reportImageError(error);
    } finally {
      savingImage = false;
    }
  }

  /** Store the picture draft, then delete the saved file it replaced. */
  async function savePicture(): Promise<void> {
    const previous = preferences.profileImagePath;
    const current = draftImagePath;
    const imageSaved = current === previous
      ? preferences.setProfileImageCrop(draftImageCrop)
      : preferences.setProfileImage(draftImage, draftImageCrop);
    if (!imageSaved || !preferences.setProfileIcon(draftIcon) || !preferences.setProfileColor(draftColor)) {
      throw new LocalizedError(t("settings.profileIdentity.invalidPicture"));
    }
    preferences.setProfileUseImage(draftUseImage);
    draftImageCrop = { ...preferences.profileImageCrop };
    pendingImagePath = null;
    if (previous && previous !== current) {
      // Rust refuses to delete the image the saved config names, so the new path must land first.
      await flushConfig();
      await deleteProfileImageFile(previous);
    }
  }

  function reportImageError(error: unknown): void {
    console.warn("Profile picture could not be updated:", error);
    saveError = userErrorMessage(error, t("settings.profileIdentity.pictureUpdateFailed"));
  }

  /** Delete a picked copy that the draft no longer references. */
  async function discardImageFile(path: string): Promise<void> {
    try {
      await deleteProfileImageFile(path);
    } catch (error) {
      reportImageError(error);
    }
  }

  function openCropEditor(editor: ProfileCropEditor): void {
    cropEditor = editor;
    host.onCropOpened?.();
  }

  function closeCropEditor(): void {
    cropEditor = null;
    host.onCropClosed?.();
  }

  /** Pick a picture, then crop it before it enters the draft. */
  async function chooseImage(): Promise<void> {
    if (savingImage) return;
    saveError = null;
    savingImage = true;
    try {
      const selected = await pickProfileImageFile(t("settings.profileIdentity.picturePickerTitle"));
      if (!selected) return;
      const image = { path: selected.relativePath, byteSize: selected.byteSize };
      const path = image.path;
      const ownsFile = path !== preferences.profileImagePath && path !== pendingImagePath;
      if (!isProfileImage(image)) {
        if (ownsFile) await deleteProfileImageFile(path);
        throw new LocalizedError(t("settings.profileIdentity.invalidPicture"));
      }
      if (disposed) {
        if (ownsFile) await deleteProfileImageFile(path);
        return;
      }
      openCropEditor({
        image,
        crop: path === draftImagePath ? { ...draftImageCrop } : { ...PROFILE_IMAGE_DEFAULT_CROP },
        fromUpload: true,
        ownsFile,
      });
    } catch (error) {
      reportImageError(error);
    } finally {
      savingImage = false;
    }
  }

  function adjustImage(): void {
    if (!draftImage) return;
    openCropEditor({ image: draftImage, crop: { ...draftImageCrop }, fromUpload: false, ownsFile: false });
  }

  /** Put the cropped picture in the draft; a previously picked copy it replaces is deleted. */
  function applyCrop(crop: ProfileImageCrop): void {
    const editor = cropEditor;
    if (!editor) return;
    closeCropEditor();
    saveError = null;
    const replacedPending = pendingImagePath !== null && pendingImagePath !== editor.image.path
      ? pendingImagePath
      : null;
    draftImage = editor.image;
    draftImageCrop = { ...crop };
    if (editor.fromUpload) showImage(true);
    pendingImagePath = editor.image.path === preferences.profileImagePath ? null : editor.image.path;
    if (replacedPending) void discardImageFile(replacedPending);
    void persistPicture();
  }

  /** Close the crop editor; a newly picked copy that never entered the draft is deleted. */
  function cancelCrop(): void {
    const editor = cropEditor;
    if (!editor) return;
    closeCropEditor();
    if (editor.ownsFile) void discardImageFile(editor.image.path);
  }

  /** Show the image or not. Showing it turns the icon off and keeps it for later. */
  function showImage(shown: boolean): void {
    draftUseImage = shown;
    if (shown && draftIcon?.shown) draftIcon = { ...draftIcon, shown: false };
  }

  /** Choose the icon and whether it shows. Showing it turns the image off and keeps it for later. */
  function setIcon(name: string, shown: boolean): void {
    draftIcon = { name, shown };
    if (shown) draftUseImage = false;
    saveError = null;
    void persistPicture();
  }

  /** Take the icon away, which brings back an image it stood in for. */
  function removeIcon(): void {
    draftIcon = undefined;
    draftUseImage = true;
    saveError = null;
    void persistPicture();
  }

  function removeImage(): void {
    if (!draftImagePath || savingImage) return;
    saveError = null;
    const pending = pendingImagePath;
    draftImage = null;
    draftImageCrop = { ...PROFILE_IMAGE_DEFAULT_CROP };
    pendingImagePath = null;
    if (pending) void discardImageFile(pending);
    void persistPicture();
  }

  return {
    get displayName() {
      return draftDisplayName;
    },
    set displayName(value: string) {
      draftDisplayName = value;
      saveError = null;
    },
    /** Whether the display name as typed is valid and not blank. */
    get hasDisplayName() {
      return normalizedDisplayName.ok && normalizedDisplayName.value !== "";
    },
    get fullName() {
      return draftFullName;
    },
    set fullName(value: string) {
      draftFullName = value;
      saveError = null;
    },
    get hasImage() {
      return draftImagePath !== null;
    },
    /** The picture to show, or none while the person turned it off. */
    get shownImagePath() {
      return imageShown ? draftImagePath : null;
    },
    /** Slug of the chosen icon, shown or not. */
    get icon() {
      return draftIcon?.name ?? null;
    },
    /** Slug of the icon to show, or null while the picture or the initials show. */
    get shownIcon() {
      return drawnPictureIcon(draftIcon, imageShown);
    },
    get imageCrop() {
      return draftImageCrop;
    },
    get useImage() {
      return draftUseImage;
    },
    set useImage(value: boolean) {
      showImage(value);
      saveError = null;
      void persistPicture();
    },
    get color() {
      return draftColor;
    },
    set color(value: EventColor) {
      draftColor = value;
      saveError = null;
      void persistPicture();
    },
    get cropEditor() {
      return cropEditor;
    },
    get savingImage() {
      return savingImage;
    },
    get saveError() {
      return saveError;
    },
    /** Why the names as typed cannot be saved. */
    get validationMessage() {
      return validationMessage;
    },
    saveNames,
    revertNames,
    chooseImage,
    adjustImage,
    removeImage,
    setIcon,
    removeIcon,
    applyCrop,
    cancelCrop,
  };
}

/** Names and picture drafts of one profile surface. */
export type ProfileEditor = ReturnType<typeof createProfileEditor>;
