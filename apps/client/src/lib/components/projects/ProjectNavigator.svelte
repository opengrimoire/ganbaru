<script lang="ts">
  import { tick } from "svelte";
  import {
    projectPickerBridgeFrameStyle,
    projectPickerMenuAimRect,
    projectPickerSubpanelAimOrigin,
    projectPickerSubpanelGeometry,
    projectPickerSubpanelSide,
    type ProjectPickerPanelBounds,
  } from "$lib/projects/picker-panels";
  import type { ProjectNavigatorPanelMode } from "$lib/projects/toolbar";
  import type { Project, ProjectView } from "$lib/projects/types";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { getWorkspaceTabs } from "$lib/stores/workspace-tabs.svelte";
  import { cn, type MaybePromise } from "$lib/utils";
  import {
    createHoverDelay,
    isPointerAimingAtSubmenu,
    SUBMENU_AIM_TOLERANCES,
    type MenuAimPoint,
  } from "$lib/utils/menu-aim";
  import type { OpenInNewTabIntent } from "$lib/workspace-tabs/gestures";
  import ProjectPickerPanels from "$lib/components/projects/pickers/ProjectPickerPanels.svelte";
  import ProjectViewPickerPanel from "$lib/components/projects/views/ProjectViewPickerPanel.svelte";
  import SharedWithMeSection from "$lib/components/sharing/SharedWithMeSection.svelte";

  /**
   * The breadcrumb panel of groups and projects. A project row shows the project's views beside it, and a Notes or
   * Chat view shows its pages or channels beside that, so one pass of the pointer reaches any place of any project.
   */
  let {
    selectedProjectId,
    selectedGroupId = null,
    showInactiveProjects,
    iconStrokeWidth = 1.6,
    onShowInactiveProjectsChange,
    onProjectSelected,
    panelMode = "groups",
    panelMaxHeight = null,
    boundsSelector = ".projects-view-root",
    inProject = true,
    onCreateChannel = undefined,
    onClose = undefined,
  }: {
    selectedProjectId: string | null;
    selectedGroupId?: string | null;
    showInactiveProjects: boolean;
    iconStrokeWidth?: number;
    onShowInactiveProjectsChange: (value: boolean) => void;
    /** Runs once the Projects store shows the picked project, or the project of a picked view. */
    onProjectSelected: () => void;
    panelMode?: ProjectNavigatorPanelMode;
    panelMaxHeight?: number | null;
    /** The ancestor whose box the panels stay inside. */
    boundsSelector?: string;
    /**
     * Whether the tab shows the place of a project, so the Projects store decides the view it shows. Notes or Chat
     * open on their own take the tab to the project to show a picked view.
     */
    inProject?: boolean;
    /** Starts a new channel in a project that is already selected; without it the channels carry no button for one. */
    onCreateChannel?: (projectId: string) => MaybePromise<void>;
    onClose?: () => void;
  } = $props();

  /** The project whose views show, with the row they open beside and the panel that holds the row. */
  interface ViewsPreview {
    readonly projectId: string;
    readonly anchor: HTMLElement;
    readonly sourcePanel: HTMLDivElement;
  }

  const PANEL_GAP = 4;
  const VIEWPORT_MARGIN = 8;
  const VIEW_ROW_HEIGHT = 32;
  const VIEW_LIST_PADDING = 8;
  const VIEW_FOOTER_HEIGHT = 44;
  const Z_INDEX_CLASS = "z-81";

  const projects = useProjects();
  const tabs = getWorkspaceTabs();
  const viewsDelay = createHoverDelay();

  let preview = $state.raw<ViewsPreview | null>(null);
  let viewsElement = $state<HTMLDivElement | null>(null);
  let bridgeElement = $state<HTMLDivElement | null>(null);
  let viewsStyle = $state("");
  let viewsMaxHeight = $state(0);
  let bridgeStyle = $state("");

  const previewViewCount = $derived(preview ? projects.viewsForProject(preview.projectId).length : 0);

  $effect(() => () => viewsDelay.cancel());

  function currentBounds(source: HTMLElement): ProjectPickerPanelBounds {
    const viewport = {
      left: VIEWPORT_MARGIN,
      right: window.innerWidth - VIEWPORT_MARGIN,
      top: VIEWPORT_MARGIN,
      bottom: window.innerHeight - VIEWPORT_MARGIN,
    };
    const rect = source.closest(boundsSelector)?.getBoundingClientRect();
    if (!rect) return viewport;
    return {
      left: Math.max(rect.left, viewport.left),
      right: Math.min(rect.right, viewport.right),
      top: Math.max(rect.top, viewport.top),
      bottom: Math.min(rect.bottom, viewport.bottom),
    };
  }

  function updateViewsGeometry(): void {
    if (!preview) return;
    const geometry = projectPickerSubpanelGeometry({
      anchorRect: preview.anchor.getBoundingClientRect(),
      panelRect: preview.sourcePanel.getBoundingClientRect(),
      bounds: currentBounds(preview.sourcePanel),
      gap: PANEL_GAP,
      footerHeight: VIEW_FOOTER_HEIGHT,
      panelHeight: viewsElement?.getBoundingClientRect().height || undefined,
      projectCount: Math.max(1, previewViewCount),
      visibleRows: null,
      listPadding: VIEW_LIST_PADDING,
      rowHeight: VIEW_ROW_HEIGHT,
    });
    const { left, top, width, maxHeight } = geometry.panel;
    // The views panel sizes itself up to the room there is, so the frame gives it a place and a width only.
    viewsStyle = `left: ${Math.round(left)}px; top: ${Math.round(top)}px; width: ${Math.round(width)}px`;
    viewsMaxHeight = Math.round(maxHeight);
    bridgeStyle = projectPickerBridgeFrameStyle(geometry.bridge);
  }

  function showViews(project: Project, anchor: HTMLElement, sourcePanel: HTMLDivElement | null): void {
    viewsDelay.cancel();
    if (!sourcePanel) return;
    preview = { projectId: project.id, anchor, sourcePanel };
  }

  function closeViews(): void {
    viewsDelay.cancel();
    preview = null;
  }

  function viewsContain(target: EventTarget | null): boolean {
    if (!(target instanceof Node) || !preview) return false;
    return Boolean(
      preview.anchor.contains(target)
      || preview.sourcePanel.contains(target)
      || bridgeElement?.contains(target)
      || viewsElement?.contains(target),
    );
  }

  function pointerAimingAtViews(point: MenuAimPoint): boolean {
    if (!preview || !viewsElement) return false;
    const anchorRect = preview.anchor.getBoundingClientRect();
    const panelRect = viewsElement.getBoundingClientRect();
    return isPointerAimingAtSubmenu({
      origin: projectPickerSubpanelAimOrigin(anchorRect),
      point,
      submenu: projectPickerMenuAimRect(panelRect),
      side: projectPickerSubpanelSide(anchorRect, panelRect),
      ...SUBMENU_AIM_TOLERANCES,
    });
  }

  function handleViewsBoundaryLeave(event: PointerEvent): void {
    if (viewsContain(event.relatedTarget)) return;
    viewsDelay.schedule(closeViews);
  }

  $effect(() => {
    void [preview, previewViewCount];
    updateViewsGeometry();
    void tick().then(updateViewsGeometry);
  });

  // The views load and the creator opens after the first placement, which changes the height the panel needs.
  $effect(() => {
    const element = viewsElement;
    if (!element) return;
    const observer = new ResizeObserver(updateViewsGeometry);
    observer.observe(element);
    window.addEventListener("resize", updateViewsGeometry);
    return () => {
      observer.disconnect();
      window.removeEventListener("resize", updateViewsGeometry);
    };
  });

  let previousPanelMode: ProjectNavigatorPanelMode | null = null;
  $effect(() => {
    const nextPanelMode = panelMode;
    if (previousPanelMode !== null && previousPanelMode !== nextPanelMode) closeViews();
    previousPanelMode = nextPanelMode;
  });

  async function selectProjectInNavigator(project: Project): Promise<void> {
    await projects.selectProject(project.id);
    closeViews();
    onProjectSelected();
  }

  /** Shows a view picked beside its project: the view is set first, so the project opens straight on it. */
  async function selectViewInNavigator(view: ProjectView): Promise<void> {
    if (!inProject) {
      tabs.navigate({ kind: "projects", projectId: view.projectId, item: { type: "project-view", id: view.id } });
      return;
    }
    try {
      projects.selectView(view);
      await projects.selectProject(view.projectId);
    } catch (error: unknown) {
      console.error("Failed to open a project view from the navigator", error);
      return;
    }
    if (projects.selectedProjectId === view.projectId) onProjectSelected();
  }

  /**
   * Shows the view of a page or channel picked beside it. The Notes or Chat store already opened the pick, so the
   * host is not told of a new project, which would replace the pick with the project's first place.
   */
  async function showPickedElementView(view: ProjectView): Promise<void> {
    onClose?.();
    // Notes or Chat open on their own follow the project of what they show.
    if (!inProject) return;
    try {
      projects.selectView(view);
      await projects.selectProject(view.projectId);
    } catch (error: unknown) {
      console.error("Failed to open the view of a picked page or channel from the navigator", error);
    }
  }

  async function createChannelIn(projectId: string): Promise<void> {
    try {
      await projects.selectProject(projectId);
    } catch (error: unknown) {
      console.error("Failed to select the project of a new channel from the navigator", error);
      return;
    }
    if (projects.selectedProjectId !== projectId) return;
    closeViews();
    await onCreateChannel?.(projectId);
  }

  /** Opens a project shared with the person from the list after the groups. */
  async function openSharedProject(projectId: string): Promise<void> {
    try {
      await projects.selectProject(projectId);
    } catch (error: unknown) {
      console.error("Failed to select a shared project from the navigator", error);
      return;
    }
    if (projects.selectedProjectId === projectId) onProjectSelected();
  }

  function openProjectInNewTab(project: Project, intent: OpenInNewTabIntent): void {
    closeViews();
    tabs.openLocation({ kind: "projects", projectId: project.id, item: null }, intent);
    if (!intent.background) onClose?.();
  }
</script>

<ProjectPickerPanels
  {selectedProjectId}
  {selectedGroupId}
  mode={panelMode}
  {iconStrokeWidth}
  panelMaxHeight={panelMaxHeight}
  mainVisibleRows={null}
  subpanelVisibleRows={null}
  {boundsSelector}
  zIndexClass={Z_INDEX_CLASS}
  showInactiveProjects={showInactiveProjects}
  showInactiveToggle
  showOrderMenu
  showLifecycleBadges
  showSearch={false}
  showProjectChildren
  activeProjectId={preview?.projectId ?? null}
  onShowInactiveProjectsChange={onShowInactiveProjectsChange}
  onProjectSelected={selectProjectInNavigator}
  onProjectOpenInNewTab={tabs.canOpenTabs ? openProjectInNewTab : undefined}
  onProjectPreview={showViews}
  onProjectPreviewClose={closeViews}
  projectChildContainsTarget={viewsContain}
  pointerAimingAtProjectChild={pointerAimingAtViews}
  projectChildHoverDelay={viewsDelay}
  {onClose}
>
  {#snippet groupsFooter()}
    <div class="explorer-sidebar mt-1 px-1 empty:hidden" style="background: transparent" data-project-navigator-shared>
      <SharedWithMeSection
        kinds={["project"]}
        isHere={(row) => Boolean(projects.projectById(row.rootKey))}
        onOpen={(row) => void openSharedProject(row.rootKey)}
      />
    </div>
  {/snippet}
</ProjectPickerPanels>

{#if preview}
  {@const projectId = preview.projectId}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    bind:this={bridgeElement}
    aria-hidden="true"
    class={cn("fixed bg-transparent", Z_INDEX_CLASS)}
    style={bridgeStyle}
    onpointerenter={viewsDelay.cancel}
    onpointerleave={handleViewsBoundaryLeave}
  ></div>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    bind:this={viewsElement}
    class={cn("fixed flex flex-col", Z_INDEX_CLASS)}
    style={viewsStyle}
    data-project-navigator-views={projectId}
    onpointerenter={viewsDelay.cancel}
    onpointerleave={handleViewsBoundaryLeave}
  >
    {#key projectId}
      <ProjectViewPickerPanel
        {projectId}
        maxHeight={viewsMaxHeight}
        onSelectView={(view) => void selectViewInNavigator(view)}
        onPickElement={(view) => void showPickedElementView(view)}
        onCreateChannel={onCreateChannel ? () => void createChannelIn(projectId) : undefined}
        onClose={() => onClose?.()}
      />
    {/key}
  </div>
{/if}
