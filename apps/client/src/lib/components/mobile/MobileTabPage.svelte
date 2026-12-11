<script lang="ts">
  import WorkspaceTabIcon from "$lib/components/workspace-tabs/WorkspaceTabIcon.svelte";
  import { getMobileTabPreviews } from "$lib/mobile/tab-previews.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import type { WorkspaceTab } from "$lib/workspace-tabs/model";

  /**
   * The page of a tab in the phone's tab switcher, sized by its parent: the top of what the tab last showed, or its icon
   * while there is no image of it.
   */
  let {
    tab,
    iconSize,
    chip = false,
    class: className = "",
  }: {
    tab: WorkspaceTab;
    /** Size in CSS pixels of the icon that stands for a missing image. */
    iconSize: number;
    /** Whether the tab's icon sits in the corner of its image, for a page shown without a title. */
    chip?: boolean;
    class?: string;
  } = $props();

  const theme = getTheme();
  const previews = getMobileTabPreviews();
  const image = $derived(previews.imageOf(tab, theme.id));
</script>

<div class={["relative grid min-h-0 min-w-0 place-items-center overflow-hidden text-muted-foreground/45", className]} style="background-color: var(--cal-bg);">
  {#if image}
    <img src={image} alt="" draggable="false" class="pointer-events-none absolute inset-0 size-full object-cover object-top" />
    {#if chip}
      <span class="absolute top-1 left-1 grid size-5 place-items-center rounded-md bg-accent text-foreground">
        <WorkspaceTabIcon {tab} size={12} strokeWidth={1.8} />
      </span>
    {/if}
  {:else}
    <WorkspaceTabIcon {tab} size={iconSize} strokeWidth={1.3} emojiScale={1.1} />
  {/if}
</div>
