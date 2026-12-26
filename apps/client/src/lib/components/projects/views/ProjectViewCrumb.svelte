<script lang="ts">
  import { PROJECT_VIEW_TYPE_ICONS, projectViewLabel } from "$lib/components/projects/sidebar/project-view-presentation";
  import WorkspaceBreadcrumbTerminalIcon from "$lib/components/ui/WorkspaceBreadcrumbTerminalIcon.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { COMPACT_IDENTITY_ICON_SIZE, COMPACT_IDENTITY_ICON_STROKE_WIDTH } from "$lib/icon-sizing";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { getWorkspaceTabs } from "$lib/stores/workspace-tabs.svelte";
  import { cn } from "$lib/utils";
  import type { HoverMenu } from "$lib/utils/menu-aim";
  import { openedInNewTab, preventMiddleClickAutoscroll, type OpenInNewTabIntent } from "$lib/workspace-tabs/gestures";

  /**
   * The open view in the breadcrumb of a project's workspace header, whose host shows the panel of the project's views.
   * A new tab gesture opens the view in one instead.
   */
  let {
    projectId,
    open,
    terminal,
    hover,
    class: className = undefined,
    onOpen,
    onToggle,
    onOpenedInFront,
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
    /** Closes the host's navigator once a new tab in front covers it. */
    onOpenedInFront: () => void;
  } = $props();

  const projects = useProjects();
  const tabs = getWorkspaceTabs();
  const { t } = getLocalization();

  const view = $derived(projects.viewsForProject(projectId).find((entry) => entry.id === projects.activeViewId) ?? null);
  const label = $derived(view ? projectViewLabel(t, view) : t("projects.toolbar.views"));
  const openTab = $derived(view && tabs.canOpenTabs ? (intent: OpenInNewTabIntent) => openInNewTab(view.id, intent) : null);

  function openInNewTab(viewId: string, intent: OpenInNewTabIntent): void {
    tabs.openLocation({ kind: "projects", projectId, item: { type: "project-view", id: viewId } }, intent);
    if (!intent.background) onOpenedInFront();
  }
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
  onmousedown={preventMiddleClickAutoscroll}
  onclick={(event) => { if (!openedInNewTab(event, openTab)) onToggle(event.currentTarget); }}
  onauxclick={(event) => { openedInNewTab(event, openTab); }}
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
