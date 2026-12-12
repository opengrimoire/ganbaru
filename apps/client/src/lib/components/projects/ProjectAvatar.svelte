<script lang="ts">
  import { projectIconAssetUrl } from "$lib/api/project-icons";
  import type { EventColor } from "$lib/calendar/types";
  import PictureAvatar from "$lib/components/ui/PictureAvatar.svelte";

  /** The picture of a project or a project group. Its name is always written beside it, so it stays decorative. */
  let {
    place,
    size = 16,
    class: className = "",
  }: {
    place: { name: string; color?: EventColor | null };
    size?: number;
    class?: string;
  } = $props();
</script>

<PictureAvatar
  name={place.name}
  loadImageUrl={projectIconAssetUrl}
  color={place.color ?? null}
  {size}
  decorative
  class={className}
/>
