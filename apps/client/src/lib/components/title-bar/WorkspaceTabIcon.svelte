<script lang="ts">
  import ProjectIcon from "$lib/components/projects/ProjectIcon.svelte";
  import { getProjects } from "$lib/stores/projects.svelte";
  import type { WorkspaceTab } from "$lib/workspace-tabs/model";
  import { workspaceTabIcon, workspaceTabIconProjectId } from "$lib/workspace-tabs/presentation";

  /**
   * The icon of one tab: the icon of the project it is inside, whatever view of the project it shows, else the icon
   * of its kind. A project this window does not know yet shows the kind icon until it loads.
   */
  let {
    tab,
    size,
    strokeWidth,
    emojiScale = 1,
    class: className = "",
  }: {
    tab: Pick<WorkspaceTab, "location">;
    size: number;
    strokeWidth: number;
    /** Scale of an emoji project icon against the icon size. */
    emojiScale?: number;
    class?: string;
  } = $props();

  const projects = getProjects();
  const projectIcon = $derived.by(() => {
    const projectId = workspaceTabIconProjectId(tab);
    return projectId === null ? null : projects.projectById(projectId)?.icon ?? null;
  });
  const KindIcon = $derived(workspaceTabIcon(tab));
</script>

{#if projectIcon !== null}
  <ProjectIcon name={projectIcon} {size} {strokeWidth} {emojiScale} class={className} />
{:else}
  <KindIcon class={className} {size} {strokeWidth} aria-hidden="true" />
{/if}
