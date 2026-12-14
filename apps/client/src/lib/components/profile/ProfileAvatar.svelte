<script lang="ts">
  import { profileImageAssetUrl } from "$lib/api/profile-image";
  import type { EventColor } from "$lib/calendar/types";
  import PictureAvatar from "$lib/components/ui/PictureAvatar.svelte";
  import type { ProfileImageCrop } from "$lib/profile/identity";
  import { profileImageFiles } from "$lib/stores/profile-image-files.svelte";

  let {
    displayName,
    imagePath = null,
    crop,
    color = null,
    size = 36,
  }: {
    displayName: string;
    imagePath?: string | null;
    /** Square crop of the picture; the default fills the avatar from the image center. */
    crop?: ProfileImageCrop;
    /** Theme palette slot behind the initials; null keeps the neutral surface. */
    color?: EventColor | null;
    size?: number;
  } = $props();
</script>

<PictureAvatar
  name={displayName}
  {imagePath}
  loadImageUrl={profileImageAssetUrl}
  imageRevision={profileImageFiles.revision}
  {crop}
  {color}
  {size}
/>
