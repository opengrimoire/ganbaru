<script lang="ts">
  import Plus from "@lucide/svelte/icons/plus";
  import { getEventColor } from "$lib/calendar/utils";
  import ProjectAvatar from "$lib/components/projects/ProjectAvatar.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import { cn } from "$lib/utils";
  import type { OwnGroupRow, OwnProjectRow } from "$lib/vault/own-projects-editor.svelte";

  /**
   * The picture of a project or group being written. Until it has a name, an image, or an icon to draw, it is
   * only its color.
   */
  let {
    place,
    size,
    outlined = false,
  }: {
    place: OwnProjectRow | OwnGroupRow;
    size: number;
    /** Draws an unnamed one as an empty slot to add to instead of its color. */
    outlined?: boolean;
  } = $props();

  const theme = getTheme();
  const drawn = $derived(place.name.trim() !== "" || (place.image?.shown ?? false) || (place.icon?.shown ?? false));
  const color = $derived(outlined || place.color === null ? null : getEventColor(place.color, theme.current));
</script>

{#if drawn}
  <ProjectAvatar {place} {size} />
{:else}
  <span
    class={cn("grid shrink-0 place-items-center rounded-[22%]", color === null && "border border-dashed border-border text-muted-foreground")}
    style:width="{size}px"
    style:height="{size}px"
    style:background-color={color?.bg}
    aria-hidden="true"
  >
    {#if color === null}<Plus size={Math.round(size * 0.42)} strokeWidth={1.75} />{/if}
  </span>
{/if}
