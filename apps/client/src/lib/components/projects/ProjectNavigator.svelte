<script lang="ts">
  import type { ProjectNavigatorPanelMode } from "$lib/projects/toolbar";
  import type { Project } from "$lib/projects/types";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { getWorkspaceTabs } from "$lib/stores/workspace-tabs.svelte";
  import type { OpenInNewTabIntent } from "$lib/workspace-tabs/gestures";
  import ProjectPickerPanels from "$lib/components/projects/pickers/ProjectPickerPanels.svelte";
  import SharedWithMeSection from "$lib/components/sharing/SharedWithMeSection.svelte";

  let {
    selectedProjectId,
    selectedGroupId = null,
    showInactiveProjects,
    iconStrokeWidth = 1.6,
    onShowInactiveProjectsChange,
    onProjectSelected,
    panelMode = "groups",
    panelMaxHeight = null,
    mobileLayout = false,
    initialMobileGroupId = null,
    onClose = undefined,
  }: {
    selectedProjectId: string | null;
    selectedGroupId?: string | null;
    showInactiveProjects: boolean;
    iconStrokeWidth?: number;
    onShowInactiveProjectsChange: (value: boolean) => void;
    onProjectSelected: () => void;
    panelMode?: ProjectNavigatorPanelMode;
    panelMaxHeight?: number | null;
    mobileLayout?: boolean;
    initialMobileGroupId?: string | null;
    onClose?: () => void;
  } = $props();

  const projects = useProjects();
  const tabs = getWorkspaceTabs();

  let projectSearch = $state("");

  async function selectProjectInNavigator(project: Project): Promise<void> {
    await projects.selectProject(project.id);
    onProjectSelected();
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
  boundsSelector=".projects-view-root"
  zIndexClass="z-81"
  showInactiveProjects={showInactiveProjects}
  showInactiveToggle
  showOrderMenu
  showLifecycleBadges
  bind:projectSearch
  onShowInactiveProjectsChange={onShowInactiveProjectsChange}
  onProjectSelected={selectProjectInNavigator}
  onProjectOpenInNewTab={tabs.canOpenTabs && !mobileLayout ? openProjectInNewTab : undefined}
  {mobileLayout}
  {initialMobileGroupId}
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
