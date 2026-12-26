<script lang="ts">
  import ProjectViewRemoveDialog from "$lib/components/projects/ProjectViewRemoveDialog.svelte";
  import { PROJECT_VIEW_TYPE_ICONS } from "$lib/components/projects/sidebar/project-view-presentation";
  import { createProjectViewActions } from "$lib/components/projects/view-actions.svelte";
  import WorkspaceBreadcrumbTerminalIcon from "$lib/components/ui/WorkspaceBreadcrumbTerminalIcon.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { COMPACT_IDENTITY_ICON_SIZE, COMPACT_IDENTITY_ICON_STROKE_WIDTH } from "$lib/icon-sizing";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { cn } from "$lib/utils";
  import type { HoverMenu } from "$lib/utils/menu-aim";

  /**
   * The open view in the breadcrumb of a project's workspace header. The host's navigator shows the views panel, which
   * takes `actions` from here, so a rename being saved or a removal being confirmed outlives that panel.
   */
  let {
    projectId,
    open,
    terminal,
    hover,
    class: className = undefined,
    onOpen,
    onToggle,
  }: {
    projectId: string;
    /** Whether the host's navigator shows the views panel. */
    open: boolean;
    /** Whether no crumb follows, which adds the closing chevron. */
    terminal: boolean;
    /** The hover intent this crumb shares with the host's other crumbs. */
    hover: HoverMenu;
    class?: string;
    onOpen: (anchor: HTMLButtonElement) => void;
    onToggle: (anchor: HTMLButtonElement) => void;
  } = $props();

  const projects = useProjects();
  const { t } = getLocalization();

  /** The changes the views panel makes to this project's views. */
  export const actions = createProjectViewActions(() => projectId, "breadcrumb");

  const view = $derived(actions.views.find((entry) => entry.id === projects.activeViewId) ?? null);
  const label = $derived(view ? actions.viewName(view) : t("projects.toolbar.views"));
</script>

<button
  type="button"
  class={cn(
    "flex h-7 min-w-0 items-center gap-1.5 rounded-md px-1.5 text-left hover:bg-accent",
    open && "bg-accent",
    className,
  )}
  aria-label={`${t("projects.toolbar.views")}: ${label}`}
  aria-haspopup="dialog"
  aria-expanded={open}
  data-project-view-crumb
  onpointerenter={(event) => {
    const anchor = event.currentTarget;
    hover.enterTrigger(event, () => onOpen(anchor));
  }}
  onpointerleave={hover.leave}
  onclick={(event) => onToggle(event.currentTarget)}
>
  {#if view}
    {@const Icon = PROJECT_VIEW_TYPE_ICONS[view.viewType]}
    <Icon size={COMPACT_IDENTITY_ICON_SIZE} strokeWidth={COMPACT_IDENTITY_ICON_STROKE_WIDTH} class="shrink-0" />
  {/if}
  <span class="min-w-0 truncate text-foreground">{label}</span>
  {#if terminal}
    <WorkspaceBreadcrumbTerminalIcon kind="chevron" class="shrink-0 text-muted-foreground" />
  {/if}
</button>

{#if actions.removeCandidate}
  <ProjectViewRemoveDialog view={actions.removeCandidate} onConfirm={actions.confirmRemove} onCancel={actions.cancelRemove} />
{/if}
