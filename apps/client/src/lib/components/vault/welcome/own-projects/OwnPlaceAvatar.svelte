<script lang="ts">
  import Folder from "@lucide/svelte/icons/folder";
  import Plus from "@lucide/svelte/icons/plus";
  import { getEventColor } from "$lib/calendar/utils";
  import ProjectAvatar from "$lib/components/projects/ProjectAvatar.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import { cn } from "$lib/utils";
  import type { OwnGroupRow, OwnProjectRow } from "$lib/vault/own-projects-editor.svelte";

  /**
   * The picture of a project or group being written. Until it has a name or an image to draw, an icon takes the place of
   * the initials on its color.
   */
  let {
    place,
    size,
    outlined = false,
  }: {
    place: OwnProjectRow | OwnGroupRow;
    size: number;
    /** Draws an unnamed one as an empty slot instead of on its color. */
    outlined?: boolean;
  } = $props();

  const theme = getTheme();
  const drawn = $derived(place.name.trim() !== "" || (place.image?.shown ?? false));
  const color = $derived(outlined || place.color === null ? null : getEventColor(place.color, theme.current));
  const Icon = $derived("groupKey" in place ? Plus : Folder);
</script>

{#if drawn}
  <ProjectAvatar {place} {size} />
{:else}
  <span
    class={cn("grid shrink-0 place-items-center rounded-[22%] border border-border", color === null && "border-dashed text-muted-foreground")}
    style:width="{size}px"
    style:height="{size}px"
    style:background-color={color?.bg}
    style:color={color?.text}
    aria-hidden="true"
  >
    <Icon size={Math.round(size * 0.42)} strokeWidth={1.75} />
  </span>
{/if}
