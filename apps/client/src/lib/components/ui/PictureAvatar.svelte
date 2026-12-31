<script lang="ts">
  import type { EventColor } from "$lib/calendar/types";
  import { getEventColor } from "$lib/calendar/utils";
  import LucideNodeIcon from "$lib/components/icon-picker/LucideNodeIcon.svelte";
  import {
    PROFILE_IMAGE_DEFAULT_CROP,
    profileImageCropLayout,
    profileInitials,
    type ProfileImageCrop,
  } from "$lib/profile/identity";
  import { pictureIconEmoji } from "$lib/profile/picture-icon";
  import { loadLucideIconNode, readyLucideIconNode, type LucideIconDrawing } from "$lib/projects/icons/lucide-node";
  import { getTheme } from "$lib/stores/theme.svelte";

  /**
   * The square that stands for a person, a project, or a project group: an image, or an icon or the initials of
   * its name on a palette color. Where two letters would be illegible it draws one.
   */
  let {
    name,
    imagePath = null,
    icon = null,
    loadImageUrl,
    readyImage,
    imageRevision = 0,
    crop = PROFILE_IMAGE_DEFAULT_CROP,
    color = null,
    size = 36,
    decorative = false,
    bordered = true,
    class: className = "",
  }: {
    name: string;
    /** Managed path of the image, or none to draw the icon or the initials. */
    imagePath?: string | null;
    /** Name of the icon drawn instead of the initials: a Lucide slug, or `emoji:` followed by an emoji. */
    icon?: string | null;
    /** Reads the image bytes as a URL the page can show. */
    loadImageUrl: (path: string) => Promise<string>;
    /** The image of a path when its bytes and size are already known, which shows it in the first frame. */
    readyImage?: (path: string) => { readonly url: string; readonly width: number; readonly height: number } | undefined;
    /** Changes when files behind unchanged paths arrive, so the image is read again. */
    imageRevision?: number;
    /** Square crop of the image; the default fills the avatar from the image center. */
    crop?: ProfileImageCrop;
    /** Theme palette slot behind the icon or the initials; null keeps the neutral surface. */
    color?: EventColor | null;
    size?: number;
    /** Hides the avatar from assistive technology when its name is written beside it. */
    decorative?: boolean;
    /** Draws a thin edge around the avatar. */
    bordered?: boolean;
    class?: string;
  } = $props();

  /** Narrowest avatar that fits two letters at the smallest legible size. */
  const TWO_LETTER_MIN_SIZE = 20;
  /** Share of the avatar an icon spans, so it reads as the picture rather than as one more letter. */
  const ICON_SHARE = 0.62;

  const theme = getTheme();
  /** The image of `imagePath`: none is wanted, its bytes are on the way, they are here, or they could not be read. */
  type PictureImage = { status: "none" | "loading" | "failed" } | { status: "loaded"; url: string };
  let image = $state.raw<PictureImage>({ status: "none" });
  const ready = $derived(imagePath === null ? undefined : readyImage?.(imagePath));
  const imageUrl = $derived(ready?.url ?? (image.status === "loaded" ? image.url : null));
  /** Before the effect below first runs, a wanted image counts as on the way. */
  const imagePending = $derived(!ready && (image.status === "loading" || (image.status === "none" && imagePath !== null)));
  let measuredSize = $state({ width: 0, height: 0 });
  const imageSize = $derived(ready ?? measuredSize);
  /** Whether a wanted image is still missing from the screen, which a surface that opens complete waits for. */
  const pictureMissing = $derived(imagePending || (imageUrl !== null && imageSize.width === 0));
  let imageRequestId = 0;
  let requestedPath: string | null = null;
  const initials = $derived.by(() => {
    const all = profileInitials(name);
    return size < TWO_LETTER_MIN_SIZE ? Array.from(all)[0] ?? all : all;
  });
  const fontSize = $derived(size < TWO_LETTER_MIN_SIZE ? Math.round(size * 0.62) : Math.max(10, Math.round(size * 0.34)));
  const emoji = $derived(icon === null ? null : pictureIconEmoji(icon));
  let iconRequestId = 0;
  let loadedIcon = $state.raw<{ slug: string; drawing: LucideIconDrawing } | null>(null);
  /** The Lucide icon to draw: undefined while it loads, and null for the initials. */
  const iconDrawing = $derived.by((): LucideIconDrawing | undefined => {
    if (icon === null) return null;
    return loadedIcon?.slug === icon ? loadedIcon.drawing : readyLucideIconNode(icon);
  });
  const colorEntry = $derived(color === null ? null : getEventColor(color, theme.current));
  const layout = $derived(profileImageCropLayout(crop, imageSize));

  $effect(() => {
    const path = ready ? null : imagePath;
    void imageRevision;
    const requestId = ++imageRequestId;
    // A picture read again keeps showing until the new bytes are ready.
    if (path !== requestedPath) {
      requestedPath = path;
      image = { status: path ? "loading" : "none" };
      measuredSize = { width: 0, height: 0 };
    }
    if (!path) return;
    void loadImageUrl(path)
      .then((url) => {
        if (requestId === imageRequestId) image = { status: "loaded", url };
      })
      .catch(() => {
        if (requestId === imageRequestId) image = { status: "failed" };
      });
  });

  $effect(() => {
    const slug = icon;
    const requestId = ++iconRequestId;
    if (slug === null || emoji !== null || readyLucideIconNode(slug) !== undefined) return;
    void loadLucideIconNode(slug)
      .then((drawing) => {
        if (requestId === iconRequestId) loadedIcon = { slug, drawing };
      })
      .catch((error: unknown) => {
        console.error("Failed to load a picture icon", error);
        if (requestId === iconRequestId) loadedIcon = { slug, drawing: null };
      });
  });
</script>

<span
  class={["picture-avatar", className]}
  class:bordered
  class:has-image={imageUrl !== null}
  class:image-pending={imagePending}
  style:width={`${size}px`}
  style:height={`${size}px`}
  style:--picture-avatar-font-size={`${fontSize}px`}
  style:--picture-avatar-bg={colorEntry?.bg}
  style:--picture-avatar-text={colorEntry?.text}
  data-picture-missing={pictureMissing || undefined}
  role={decorative ? undefined : "img"}
  aria-label={decorative ? undefined : name}
  aria-hidden={decorative || undefined}
>
  {#if imageUrl}
    <img
      class:cropped={layout !== null}
      style:width={layout ? `${layout.width * 100}%` : undefined}
      style:height={layout ? `${layout.height * 100}%` : undefined}
      style:left={layout ? `${layout.left * 100}%` : undefined}
      style:top={layout ? `${layout.top * 100}%` : undefined}
      src={imageUrl}
      alt=""
      decoding={ready ? "sync" : "auto"}
      draggable="false"
      onload={(event) => {
        const element = event.currentTarget;
        if (!(element instanceof HTMLImageElement)) return;
        measuredSize = { width: element.naturalWidth, height: element.naturalHeight };
      }}
    />
  {:else if imagePending}
    <!-- The tile stays plain, since the initials or the icon would show for a moment and then turn into the image. -->
  {:else if emoji !== null}
    <span class="emoji" style:font-size={`${Math.round(size * ICON_SHARE)}px`} aria-hidden="true">{emoji}</span>
  {:else if iconDrawing}
    <LucideNodeIcon iconNode={iconDrawing} size={Math.round(size * ICON_SHARE)} strokeWidth={2} />
  {:else if iconDrawing === null}
    <span aria-hidden="true">{initials}</span>
  {/if}
</span>

<style>
  .picture-avatar {
    position: relative;
    display: inline-grid;
    flex: 0 0 auto;
    place-items: center;
    overflow: hidden;
    border-radius: var(--chat-participant-avatar-radius, 22%);
    background: var(--picture-avatar-bg, color-mix(in srgb, var(--foreground) 10%, var(--card)));
    color: var(--picture-avatar-text, var(--foreground));
    font-size: var(--picture-avatar-font-size);
    font-weight: 700;
    line-height: 1;
  }

  .picture-avatar.bordered {
    border: 1px solid color-mix(in srgb, var(--border) 72%, transparent);
  }

  /* A picture paints no color, so subpixel gaps at the rounded edge show the surface instead of the palette slot. */
  .picture-avatar.has-image {
    background: transparent;
  }

  .picture-avatar.image-pending {
    background: color-mix(in srgb, var(--foreground) 10%, var(--card));
  }

  .picture-avatar .emoji {
    font-weight: 400;
    white-space: nowrap;
  }

  .picture-avatar img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
    /*
     * WebKit scales every bitmap at low quality for half a second after any image on the page changes size, then
     * paints them again, which shows as avatars turning sharper. This value opts a scaled-down picture out of that.
     */
    image-rendering: optimizeQuality;
  }

  .picture-avatar img.cropped {
    position: absolute;
    max-width: none;
    object-fit: fill;
  }
</style>
