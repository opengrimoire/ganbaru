<script lang="ts">
  import { onDestroy } from "svelte";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Pencil from "@lucide/svelte/icons/pencil";
  import { deleteProjectIconAssetsIfUnreferenced, projectIconAssetUrl } from "$lib/api/project-icons";
  import { pickProjectPictureFile } from "$lib/api/project-picture-picker";
  import type { EventColor } from "$lib/calendar/types";
  import ProjectAvatar from "$lib/components/projects/ProjectAvatar.svelte";
  import PictureCropDialog from "$lib/components/ui/PictureCropDialog.svelte";
  import PicturePanel from "$lib/components/ui/PicturePanel.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { userErrorMessage } from "$lib/i18n/user-errors";
  import { PROFILE_IMAGE_DEFAULT_CROP, type ProfileImageCrop } from "$lib/profile/identity";
  import { storableProjectImageCrop } from "$lib/projects/image";
  import type { ProjectImage } from "$lib/projects/types";
  import { cn } from "$lib/utils";

  /** An open crop dialog; `fromUpload` marks a picture that is not the current one yet. */
  interface CropEditor {
    path: string;
    crop: ProfileImageCrop;
    fromUpload: boolean;
  }

  /**
   * The picture of a project or a project group as a button that opens the same panel as the profile picture. The
   * host decides when a change is saved; a picked file that never becomes the picture is deleted here.
   */
  let {
    name,
    color,
    image,
    label,
    size = 40,
    disabled = false,
    saving = false,
    onChange,
    onError,
  }: {
    name: string;
    color: EventColor | null;
    image: ProjectImage | undefined;
    /** Names the button and its panel, since the picture itself is decorative. */
    label: string;
    size?: number;
    disabled?: boolean;
    /** Whether the host is storing a change. */
    saving?: boolean;
    onChange: (picture: { color: EventColor | null; image: ProjectImage | undefined }) => void;
    /** Receives why an image could not be used, or null once the person tries again. */
    onError: (message: string | null) => void;
  } = $props();

  const { t } = getLocalization();

  let trigger = $state<HTMLButtonElement | undefined>();
  let panelOpen = $state(false);
  let picking = $state(false);
  let cropEditor = $state.raw<CropEditor | null>(null);
  let disposed = false;

  const busy = $derived(picking || saving);

  $effect(() => {
    if (disabled) panelOpen = false;
  });

  onDestroy(() => {
    disposed = true;
    if (cropEditor?.fromUpload) discardFile(cropEditor.path);
  });

  /** Delete a picked copy unless it is the current picture or another place uses it. */
  function discardFile(path: string): void {
    if (path === image?.path) return;
    void deleteProjectIconAssetsIfUnreferenced([path]).catch((error: unknown) => {
      console.error("Failed to delete a discarded project picture", error);
    });
  }

  /** Pick an image, then crop it before it becomes the picture. */
  async function chooseImage(): Promise<void> {
    if (busy) return;
    onError(null);
    picking = true;
    try {
      const picked = await pickProjectPictureFile(t("projects.picture.pickerTitle"));
      if (!picked) return;
      const path = picked.relativePath;
      if (disposed) {
        discardFile(path);
        return;
      }
      panelOpen = false;
      cropEditor = {
        path,
        crop: path === image?.path ? { ...image.crop } : { ...PROFILE_IMAGE_DEFAULT_CROP },
        fromUpload: true,
      };
    } catch (error) {
      console.warn("Project picture could not be picked:", error);
      if (!disposed) onError(userErrorMessage(error, t("projects.picture.updateFailed")));
    } finally {
      picking = false;
    }
  }

  function adjustImage(): void {
    if (!image || busy) return;
    panelOpen = false;
    cropEditor = { path: image.path, crop: { ...image.crop }, fromUpload: false };
  }

  function closeCropEditor(): void {
    cropEditor = null;
    trigger?.focus({ preventScroll: true });
  }

  /** Make the cropped image the picture; an adjusted one keeps whether it shows. */
  function applyCrop(crop: ProfileImageCrop): void {
    const editor = cropEditor;
    if (!editor) return;
    const shown = editor.fromUpload || (image?.shown ?? true);
    onChange({ color, image: { path: editor.path, crop: storableProjectImageCrop(crop), shown } });
    closeCropEditor();
  }

  function cancelCrop(): void {
    const editor = cropEditor;
    if (!editor) return;
    closeCropEditor();
    if (editor.fromUpload) discardFile(editor.path);
  }
</script>

<button
  bind:this={trigger}
  type="button"
  class="group relative flex shrink-0 rounded-lg focus:outline-none focus-visible:ring-1 focus-visible:ring-ring"
  {disabled}
  aria-label={label}
  aria-haspopup="dialog"
  aria-expanded={panelOpen}
  data-app-tooltip-disabled="true"
  onclick={() => (panelOpen = !panelOpen)}
>
  <ProjectAvatar place={{ name, color, image }} {size} />
  {#if !disabled}
    <span
      class={cn(
        "absolute -right-1 -bottom-1 flex size-5 items-center justify-center rounded-full border border-border bg-card text-foreground transition-colors group-hover:bg-accent group-active:bg-accent",
        panelOpen && "bg-accent",
      )}
      aria-hidden="true"
    >
      {#if busy}
        <LoaderCircle size={11} strokeWidth={2} class="animate-spin motion-reduce:animate-none" />
      {:else}
        <Pencil size={10} strokeWidth={2} />
      {/if}
    </span>
  {/if}
</button>

{#if panelOpen && trigger}
  <PicturePanel
    anchor={trigger}
    {label}
    hasImage={image !== undefined}
    useImage={image?.shown ?? false}
    {color}
    {busy}
    onUpload={() => void chooseImage()}
    onAdjust={adjustImage}
    onRemove={() => onChange({ color, image: undefined })}
    onUseImageChange={(shown) => { if (image) onChange({ color, image: { ...image, shown } }); }}
    onColorChange={(next) => onChange({ color: next, image })}
    onClose={() => (panelOpen = false)}
  />
{/if}
{#if cropEditor}
  {@const editor = cropEditor}
  {#key editor.path}
    <PictureCropDialog
      imagePath={editor.path}
      loadImageUrl={projectIconAssetUrl}
      initialCrop={editor.crop}
      onApply={applyCrop}
      onCancel={cancelCrop}
    />
  {/key}
{/if}
