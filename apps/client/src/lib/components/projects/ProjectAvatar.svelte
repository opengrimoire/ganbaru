<script lang="ts">
  import { projectIconAssetUrl } from "$lib/api/project-icons";
  import type { EventColor } from "$lib/calendar/types";
  import PictureAvatar from "$lib/components/ui/PictureAvatar.svelte";
  import { drawnPictureIcon, type PictureIcon } from "$lib/profile/picture-icon";
  import { readyProjectPicture } from "$lib/projects/ready-pictures.svelte";
  import type { ProjectImage } from "$lib/projects/types";
  import { projectPictureFiles } from "$lib/stores/project-picture-files.svelte";

  /** The picture of a project or a project group. Its name is always written beside it, so it stays decorative. */
  let {
    place,
    size = 16,
    class: className = "",
  }: {
    place: { name: string; color?: EventColor | null; image?: ProjectImage | null; icon?: PictureIcon | null };
    size?: number;
    class?: string;
  } = $props();
</script>

<PictureAvatar
  name={place.name}
  imagePath={place.image?.shown ? place.image.path : null}
  icon={drawnPictureIcon(place.icon, place.image?.shown ?? false)}
  loadImageUrl={projectIconAssetUrl}
  readyImage={readyProjectPicture}
  imageRevision={projectPictureFiles.revision}
  crop={place.image?.crop}
  color={place.color ?? null}
  {size}
  decorative
  bordered={false}
  class={className}
/>
