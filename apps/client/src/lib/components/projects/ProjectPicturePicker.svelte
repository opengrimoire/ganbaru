<script lang="ts">
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Pencil from "@lucide/svelte/icons/pencil";
  import { deleteProjectIconAssetsIfUnreferenced, projectIconAssetUrl } from "$lib/api/project-icons";
  import type { EventColor } from "$lib/calendar/types";
  import ProjectAvatar from "$lib/components/projects/ProjectAvatar.svelte";
  import PictureCropper from "$lib/components/ui/PictureCropper.svelte";
  import PicturePanel from "$lib/components/ui/PicturePanel.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { drawnPictureIcon, type PictureIcon } from "$lib/profile/picture-icon";
  import { withProjectIcon, withProjectImage, type ProjectPicture } from "$lib/projects/image";
  import { createProjectPictureEditor, type ProjectPictureTarget } from "$lib/projects/picture-editor.svelte";
  import type { ProjectImage } from "$lib/projects/types";
  import { cn } from "$lib/utils";

  /**
   * The picture of a project or a project group as a button that opens the same panel as the profile picture. The
   * host decides when a change is saved; a picked file that never becomes the picture is deleted here.
   */
  let {
    name,
    color,
    image,
    icon,
    label,
    size = 40,
    disabled = false,
    saving = false,
    onChange,
    onError,
    onEditingChange = undefined,
  }: {
    name: string;
    color: EventColor | null;
    image: ProjectImage | undefined;
    icon: PictureIcon | undefined;
    /** Names the button and its panel, since the picture itself is decorative. */
    label: string;
    size?: number;
    disabled?: boolean;
    /** Whether the host is storing a change. */
    saving?: boolean;
    onChange: (picture: ProjectPicture & { color: EventColor | null }) => void;
    /** Receives why an image could not be used, or null once the person tries again. */
    onError: (message: string | null) => void;
    /** Receives whether the panel, the file picker, or the crop dialog is open. */
    onEditingChange?: (editing: boolean) => void;
  } = $props();

  const { t } = getLocalization();

  let trigger = $state<HTMLButtonElement | undefined>();
  let panelOpen = $state(false);

  const target: ProjectPictureTarget = {
    image: () => image,
    setImage: changeImage,
  };
  const picture = createProjectPictureEditor({
    discard: discardFile,
    onError: (message) => onError(message),
    onCropOpened: () => (panelOpen = false),
    onCropClosed: () => trigger?.focus({ preventScroll: true }),
  });

  const busy = $derived(picture.picking || saving);
  const editing = $derived(panelOpen || picture.picking || picture.cropEditor !== null);
  /** A small picture, as in the row of a new project, would hide under the full badge. */
  const smallBadge = $derived(size < 32);

  $effect(() => {
    if (!editing) return;
    onEditingChange?.(true);
    return () => onEditingChange?.(false);
  });

  $effect(() => {
    if (disabled) panelOpen = false;
  });

  function changeImage(next: ProjectImage | undefined): void {
    onChange({ color, ...withProjectImage({ image, icon }, next) });
  }

  /** Delete a picked copy unless it is the current picture or another place uses it. */
  function discardFile(path: string): void {
    if (path === image?.path) return;
    void deleteProjectIconAssetsIfUnreferenced([path]).catch((error: unknown) => {
      console.error("Failed to delete a discarded project picture", error);
    });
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
  <ProjectAvatar place={{ name, color, image, icon }} {size} />
  {#if !disabled}
    <span
      class={cn(
        "absolute -right-1 -bottom-1 flex items-center justify-center rounded-full border border-border bg-card text-foreground transition-colors group-hover:bg-accent group-active:bg-accent",
        smallBadge ? "size-3.5" : "size-5",
        panelOpen && "bg-accent",
      )}
      aria-hidden="true"
    >
      {#if busy}
        <LoaderCircle size={smallBadge ? 9 : 11} strokeWidth={2} class="animate-spin motion-reduce:animate-none" />
      {:else}
        <Pencil size={smallBadge ? 7 : 10} strokeWidth={2} />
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
    iconChoice={{
      icon: icon?.name ?? null,
      shown: drawnPictureIcon(icon, image?.shown ?? false) !== null,
      onChange: (name, shown) => onChange({ color, ...withProjectIcon({ image, icon }, { name, shown }) }),
    }}
    {color}
    {busy}
    onUpload={() => { if (!saving) void picture.choose(target); }}
    onAdjust={() => { if (!saving) picture.adjust(target); }}
    onRemove={() => changeImage(undefined)}
    onUseImageChange={(shown) => { if (image) changeImage({ ...image, shown }); }}
    onColorChange={(next) => onChange({ color: next, image, icon })}
    onClose={() => (panelOpen = false)}
  />
{/if}
{#if picture.cropEditor}
  {@const editor = picture.cropEditor}
  {#key editor.path}
    <PictureCropper
      imagePath={editor.path}
      loadImageUrl={projectIconAssetUrl}
      initialCrop={editor.crop}
      onApply={picture.applyCrop}
      onCancel={picture.cancelCrop}
    />
  {/key}
{/if}
