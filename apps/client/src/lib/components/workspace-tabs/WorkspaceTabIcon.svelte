<script lang="ts">
  import ProjectAvatar from "$lib/components/projects/ProjectAvatar.svelte";
  import { getProjects } from "$lib/stores/projects.svelte";
  import type { WorkspaceTab } from "$lib/workspace-tabs/model";
  import { workspaceTabIcon, workspaceTabIconProjectId } from "$lib/workspace-tabs/presentation";

  /**
   * The icon of one tab: the picture of the project it is inside, whatever view of the project it shows, else the
   * icon of its kind. A project this window does not know yet shows the kind icon until it loads.
   */
  let {
    tab,
    size,
    avatarSize = size,
    strokeWidth,
    class: className = "",
  }: {
    tab: Pick<WorkspaceTab, "location">;
    size: number;
    /** Size of a project's picture, when a filled square needs more room than a line icon. */
    avatarSize?: number;
    strokeWidth: number;
    class?: string;
  } = $props();

  const projects = getProjects();
  const project = $derived.by(() => {
    const projectId = workspaceTabIconProjectId(tab);
    return projectId === null ? undefined : projects.projectById(projectId);
  });
  const KindIcon = $derived(workspaceTabIcon(tab));
</script>

{#if project}
  <ProjectAvatar place={project} size={avatarSize} class={className} />
{:else}
  <KindIcon class={className} {size} {strokeWidth} aria-hidden="true" />
{/if}
