<script lang="ts">
  import type { EventColor } from "$lib/calendar/types";
  import { getEventColor } from "$lib/calendar/utils";
  import {
    PROFILE_IMAGE_DEFAULT_CROP,
    profileImageCropLayout,
    profileInitials,
    type ProfileImageCrop,
  } from "$lib/profile/identity";
  import { getTheme } from "$lib/stores/theme.svelte";

  /**
   * The square that stands for a person, a project, or a project group: an image, or the initials of its name on a
   * palette color. Where two letters would be illegible it draws one.
   */
  let {
    name,
    imagePath = null,
    loadImageUrl,
    imageRevision = 0,
    crop = PROFILE_IMAGE_DEFAULT_CROP,
    color = null,
    size = 36,
    decorative = false,
    class: className = "",
  }: {
    name: string;
    /** Managed path of the image, or none to draw the initials. */
    imagePath?: string | null;
    /** Reads the image bytes as a URL the page can show. */
    loadImageUrl: (path: string) => Promise<string>;
    /** Changes when files behind unchanged paths arrive, so the image is read again. */
    imageRevision?: number;
    /** Square crop of the image; the default fills the avatar from the image center. */
    crop?: ProfileImageCrop;
    /** Theme palette slot behind the initials; null keeps the neutral surface. */
    color?: EventColor | null;
    size?: number;
    /** Hides the avatar from assistive technology when its name is written beside it. */
    decorative?: boolean;
    class?: string;
  } = $props();

  /** Narrowest avatar that fits two letters at the smallest legible size. */
  const TWO_LETTER_MIN_SIZE = 20;

  const theme = getTheme();
  let imageUrl = $state<string | null>(null);
  let imageSize = $state({ width: 0, height: 0 });
  let imageRequestId = 0;
  let requestedPath: string | null = null;
  const initials = $derived.by(() => {
    const all = profileInitials(name);
    return size < TWO_LETTER_MIN_SIZE ? Array.from(all)[0] ?? all : all;
  });
  const fontSize = $derived(size < TWO_LETTER_MIN_SIZE ? Math.round(size * 0.62) : Math.max(10, Math.round(size * 0.34)));
  const colorEntry = $derived(color === null ? null : getEventColor(color, theme.current));
  const layout = $derived(profileImageCropLayout(crop, imageSize));

  $effect(() => {
    const path = imagePath;
    void imageRevision;
    const requestId = ++imageRequestId;
    // A picture read again keeps showing until the new bytes are ready.
    if (path !== requestedPath) {
      requestedPath = path;
      imageUrl = null;
      imageSize = { width: 0, height: 0 };
    }
    if (!path) return;
    void loadImageUrl(path)
      .then((url) => {
        if (requestId === imageRequestId) imageUrl = url;
      })
      .catch(() => {
        if (requestId === imageRequestId) imageUrl = null;
      });
  });
</script>

<span
  class={["picture-avatar", className]}
  class:has-image={imageUrl !== null}
  style:width={`${size}px`}
  style:height={`${size}px`}
  style:--picture-avatar-font-size={`${fontSize}px`}
  style:--picture-avatar-bg={colorEntry?.bg}
  style:--picture-avatar-text={colorEntry?.text}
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
      draggable="false"
      onload={(event) => {
        const image = event.currentTarget;
        if (!(image instanceof HTMLImageElement)) return;
        imageSize = { width: image.naturalWidth, height: image.naturalHeight };
      }}
    />
  {:else}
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
    border: 1px solid color-mix(in srgb, var(--border) 72%, transparent);
    border-radius: var(--chat-participant-avatar-radius, 22%);
    background: var(--picture-avatar-bg, color-mix(in srgb, var(--foreground) 10%, var(--card)));
    color: var(--picture-avatar-text, var(--foreground));
    font-size: var(--picture-avatar-font-size);
    font-weight: 700;
    line-height: 1;
  }

  /* A picture paints no color, so subpixel gaps at the rounded edge show the surface instead of the palette slot. */
  .picture-avatar.has-image {
    background: transparent;
  }

  .picture-avatar img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .picture-avatar img.cropped {
    position: absolute;
    max-width: none;
    object-fit: fill;
  }
</style>
