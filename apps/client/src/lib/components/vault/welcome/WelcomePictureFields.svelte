<script lang="ts">
  import type { Snippet } from "svelte";
  import Crop from "@lucide/svelte/icons/crop";
  import ImagePlus from "@lucide/svelte/icons/image-plus";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Trash2 from "@lucide/svelte/icons/trash";
  import type { EventColor } from "$lib/calendar/types";
  import PictureIconButton from "$lib/components/ui/PictureIconButton.svelte";
  import ColorSwatchGrid from "$lib/components/ui/ColorSwatchGrid.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { BUILD_PLATFORM_PROFILE } from "$lib/platform";
  import { getTheme } from "$lib/stores/theme.svelte";
  import { cn } from "$lib/utils";
  import { ONBOARDING_SECONDARY_BUTTON_CLASS } from "$lib/vault/welcome-layout";

  /**
   * How an onboarding screen edits a picture: the picture, its image and icon actions, and the color behind the
   * icon or the initials. The color stays selectable beside an image, for when the image is removed.
   */
  let {
    avatar,
    title,
    hasImage,
    icon,
    color,
    busy = false,
    uploadButton = $bindable(null),
    onUpload,
    onAdjust,
    onRemove,
    onIconChange,
    onIconRemove,
    onColorChange,
  }: {
    avatar: Snippet;
    /** What the picture stands for, above the actions, where the screen does not already say it. */
    title?: Snippet;
    hasImage: boolean;
    /** Slug of the icon the picture shows, or null while it shows an image or the initials. */
    icon: string | null;
    color: EventColor | null;
    busy?: boolean;
    uploadButton?: HTMLButtonElement | null;
    onUpload: () => void;
    onAdjust: () => void;
    onRemove: () => void;
    onIconChange: (icon: string) => void;
    onIconRemove: () => void;
    onColorChange: (color: EventColor) => void;
  } = $props();

  const { t } = getLocalization();
  const theme = getTheme();
  const touch = BUILD_PLATFORM_PROFILE.shell === "mobile";
  const ICON_BUTTON_CLASS = cn(ONBOARDING_SECONDARY_BUTTON_CLASS, "w-11 shrink-0 px-0");
</script>

<div class="flex min-w-0 items-center gap-4">
  {@render avatar()}
  <div class="flex min-w-0 flex-1 flex-col gap-1">
    {@render title?.()}
    <div class="flex min-w-0 flex-wrap items-center gap-2">
      <div class="flex min-w-0 items-center gap-2">
        <button bind:this={uploadButton} type="button" class={ONBOARDING_SECONDARY_BUTTON_CLASS} disabled={busy} onclick={onUpload}>
          {#if busy}
            <LoaderCircle size={16} strokeWidth={2} class="shrink-0 animate-spin motion-reduce:animate-none" aria-hidden="true" />
          {:else}
            <ImagePlus size={16} strokeWidth={1.75} class="shrink-0" aria-hidden="true" />
          {/if}
          <span class="truncate">
            {t(hasImage ? "settings.profileIdentity.replacePicture" : "settings.profileIdentity.uploadPicture")}
          </span>
        </button>
        {#if hasImage}
          <button type="button" class={ICON_BUTTON_CLASS} aria-label={t("settings.profileIdentity.adjustPicture")} disabled={busy} onclick={onAdjust}>
            <Crop size={16} strokeWidth={1.75} aria-hidden="true" />
          </button>
          <button type="button" class={ICON_BUTTON_CLASS} aria-label={t("settings.profileIdentity.removePicture")} disabled={busy} onclick={onRemove}>
            <Trash2 size={16} strokeWidth={1.75} aria-hidden="true" />
          </button>
        {/if}
      </div>
      <div class="flex min-w-0 flex-wrap items-center gap-2">
        <PictureIconButton {icon} class={ONBOARDING_SECONDARY_BUTTON_CLASS} onChange={onIconChange} />
        {#if icon !== null}
          <button type="button" class={ICON_BUTTON_CLASS} aria-label={t("settings.profileIdentity.removeIcon")} onclick={onIconRemove}>
            <Trash2 size={16} strokeWidth={1.75} aria-hidden="true" />
          </button>
        {/if}
      </div>
    </div>
  </div>
</div>
<ColorSwatchGrid
  selected={color}
  theme={theme.current}
  label={t("settings.profileIdentity.colorHeading")}
  swatchLabel={(_slot, index) => t("settings.profileIdentity.selectColor", index + 1)}
  touch
  fill={touch}
  class="mx-0"
  onSelect={(slot) => onColorChange(slot)}
/>
