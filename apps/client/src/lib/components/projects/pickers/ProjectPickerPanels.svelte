<script lang="ts">
  import { tick, untrack, type Snippet } from "svelte";
  import Plus from "@lucide/svelte/icons/plus";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import Eye from "@lucide/svelte/icons/eye";
  import EyeOff from "@lucide/svelte/icons/eye-off";
  import Search from "@lucide/svelte/icons/search";
  import Trash2 from "@lucide/svelte/icons/trash";
  import X from "@lucide/svelte/icons/x";
  import CalendarScrollbar from "$lib/components/calendar/CalendarScrollbar.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { isNewItemShortcut } from "$lib/keyboard-shortcuts";
  import ProjectLifecycleIcon from "$lib/components/projects/ProjectLifecycleIcon.svelte";
  import { verticalBorderWidth } from "$lib/utils/anchored-panel";
  import {
    openInNewTabIntent,
    preventMiddleClickAutoscroll,
    type OpenInNewTabIntent,
  } from "$lib/workspace-tabs/gestures";
  import {
    createHoverDelay,
    isPointerAimingAtSubmenu,
    SUBMENU_AIM_TOLERANCES,
    type HoverDelay,
    type MenuAimPoint,
  } from "$lib/utils/menu-aim";
  import {
    projectPickerBridgeFrameStyle,
    projectPickerMobileBackAction,
    projectPickerMobilePane,
    projectPickerMenuAimRect,
    projectPickerPanelEstimatedListHeight,
    projectPickerPanelFrameStyle,
    projectPickerPanelHeight,
    projectPickerPointerPoint,
    projectPickerScrollState,
    projectPickerSubpanelAimOrigin,
    projectPickerSubpanelGeometry,
    projectPickerSubpanelSide,
    type ProjectPickerPanelBounds,
  } from "$lib/projects/picker-panels";
  import {
    type Project,
    type ProjectGroup,
  } from "$lib/projects/types";
  import {
    buildProjectLists,
    normalizeProjectSearch,
    projectMatchesSearch,
    projectListGroupId,
    projectListKey,
    UNGROUPED_PROJECT_LIST_KEY,
    type ProjectList,
    type ProjectListKey,
  } from "$lib/projects/lists";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import SidebarOrderMenu from "$lib/components/ui/SidebarOrderMenu.svelte";
  import StarredIconBadge from "$lib/components/ui/StarredIconBadge.svelte";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { cn, type MaybePromise } from "$lib/utils";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";
  import { createSidebarOrderDrag, type SidebarOrderDrag } from "$lib/utils/sidebar-order-drag.svelte";
  import type { ProjectNavigatorPanelMode } from "$lib/projects/toolbar";
  import { createDraftPictures } from "$lib/projects/draft-pictures.svelte";
  import { isProjectNameTaken, projectNameKey } from "$lib/projects/text";
  import { isProjectNameTakenError } from "$lib/api/projects";
  import ProjectAvatar from "$lib/components/projects/ProjectAvatar.svelte";
  import ProjectCreateForm from "./ProjectCreateForm.svelte";

  /** A list the picker shows projects from: a group, or the projects outside every group when `group` is `null`. */
  interface PickerProjectList {
    key: ProjectListKey;
    group: ProjectGroup | null;
  }

  /** Lets the picker choose a whole group, as well as a project. */
  interface PickerGroupChoice {
    selectedGroupId: string | null;
    onSelect: (group: Pick<ProjectGroup, "id">) => MaybePromise<void>;
  }

  let {
    selectedProjectId = null,
    selectedGroupId = null,
    groupChoice = undefined,
    mode = "groups",
    iconStrokeWidth = 1.6,
    panelMaxHeight = null,
    panelHeight = $bindable(0),
    mainVisibleRows = 6,
    subpanelVisibleRows = 6,
    pickerBounds = null,
    boundsSelector = null,
    zIndexClass = "z-61",
    showInactiveProjects = false,
    showInactiveToggle = false,
    showOrderMenu = false,
    showClearProject = false,
    showLifecycleBadges = false,
    closeOnProjectCreate = false,
    showProjectChildren = false,
    activeProjectId = null,
    projectSearch = $bindable(""),
    showSearch = true,
    searchPlaceholder = undefined,
    searchResults = undefined,
    searchResultCount = 0,
    onShowInactiveProjectsChange = undefined,
    onProjectSelected,
    onProjectOpenInNewTab = undefined,
    onProjectCreated = undefined,
    onClearProject = undefined,
    onProjectPreview = undefined,
    onProjectPreviewClose = undefined,
    projectChildContainsTarget = undefined,
    pointerAimingAtProjectChild = undefined,
    projectChildHoverDelay = undefined,
    mobileLayout = false,
    groupsFooter = undefined,
    onClose = undefined,
  }: {
    selectedProjectId?: string | null;
    selectedGroupId?: string | null;
    /**
     * Makes groups choosable. A click on a group chooses it, hovering it still opens its projects on desktop, and the
     * mobile layout lists the projects of every group under it, since it cannot hover.
     */
    groupChoice?: PickerGroupChoice;
    mode?: ProjectNavigatorPanelMode;
    iconStrokeWidth?: number;
    panelMaxHeight?: number | null;
    panelHeight?: number;
    mainVisibleRows?: number | null;
    subpanelVisibleRows?: number | null;
    pickerBounds?: ProjectPickerPanelBounds | null;
    boundsSelector?: string | null;
    zIndexClass?: string;
    showInactiveProjects?: boolean;
    showInactiveToggle?: boolean;
    /** Show the button that picks the order of groups and projects, shared with the Projects sidebar. */
    showOrderMenu?: boolean;
    showClearProject?: boolean;
    showLifecycleBadges?: boolean;
    closeOnProjectCreate?: boolean;
    showProjectChildren?: boolean;
    activeProjectId?: string | null;
    projectSearch?: string;
    /** Whether the header holds the search field. Without it the header keeps only its buttons. */
    showSearch?: boolean;
    /** Placeholder and mobile search title when the search finds something other than projects. */
    searchPlaceholder?: string;
    /** Renders the results of a non-empty search in place of matching projects; the parent reads the bound `projectSearch`. */
    searchResults?: Snippet;
    /** Rows `searchResults` renders, used to size the panel before it is measured. */
    searchResultCount?: number;
    onShowInactiveProjectsChange?: (value: boolean) => void;
    onProjectSelected: (project: Project) => MaybePromise<void>;
    /** Open a project in a tab of its own on a middle click or Ctrl+click; rows ignore those gestures without it. */
    onProjectOpenInNewTab?: (project: Project, intent: OpenInNewTabIntent) => void;
    onProjectCreated?: (projectId: string | null) => MaybePromise<void>;
    onClearProject?: () => MaybePromise<void>;
    onProjectPreview?: (
      project: Project,
      anchor: HTMLElement,
      sourcePanel: HTMLDivElement | null,
    ) => void;
    onProjectPreviewClose?: () => void;
    projectChildContainsTarget?: (target: EventTarget | null) => boolean;
    pointerAimingAtProjectChild?: (point: MenuAimPoint) => boolean;
    /** Pending close or switch of the project child panel, shared so the parent can cancel it when the pointer enters that panel. */
    projectChildHoverDelay?: HoverDelay;
    mobileLayout?: boolean;
    /** Rows listed after the groups and the projects outside every group, such as projects shared with the person. */
    groupsFooter?: Snippet;
    onClose?: () => void;
  } = $props();

  const projects = useProjects();
  const preferences = getPreferences();
  const mobileBackStack = getMobileBackStack();
  const { t } = getLocalization();
  const iconSize = $derived(mobileLayout ? 18 : 13);
  const avatarSize = $derived(mobileLayout ? 18 : 16);
  const PANEL_FALLBACK_HEADER_HEIGHT = 40;
  const PANEL_FALLBACK_FOOTER_HEIGHT = 44;
  const PANEL_LIST_PADDING = 6;
  const PANEL_ROW_HEIGHT_REM = 2;
  const PANEL_FALLBACK_ROW_HEIGHT = 30;
  const SUBPANEL_LIST_PADDING = 8;
  const SUBPANEL_FALLBACK_FOOTER_HEIGHT = 44;
  const SUBPANEL_ROW_HEIGHT = 32;
  const SUBPANEL_GAP = 4;

  let groupDraft = $state("");
  /** The group creator among the draft pictures, which a project list never uses as its key. */
  const GROUP_CREATOR = "new-group";
  const draftPictures = createDraftPictures<ProjectListKey | typeof GROUP_CREATOR>(() => projects.automaticColor());
  /** Whether a creator's picture is being edited, which can move the pointer or the window's focus out of the subpanel. */
  let pictureEditing = $state(false);
  let createGroupOpen = $state(false);
  let createProjectListKey = $state<ProjectListKey | null>(null);
  let projectDraftByList = $state<Partial<Record<ProjectListKey, string>>>({});
  /** Name key the backend refused per list, for a project the snapshot has not caught up with yet. */
  let refusedProjectNameByList = $state<Partial<Record<ProjectListKey, string>>>({});
  let activeGroupId = $state<string | null>(null);
  let activeGroupAnchorElement = $state<HTMLElement | null>(null);
  const groupSubpanelDelay = createHoverDelay();
  const projectPreviewDelay = untrack(() => projectChildHoverDelay) ?? createHoverDelay();
  $effect(() => () => {
    groupSubpanelDelay.cancel();
    projectPreviewDelay.cancel();
  });
  let panelRootElement = $state<HTMLDivElement | null>(null);
  let panelHeaderElement = $state<HTMLDivElement | undefined>();
  let panelFooterElement = $state<HTMLDivElement | undefined>();
  let panelStyle = $state("");
  let groupScrollElement = $state<HTMLElement | undefined>();
  let groupScrollContentElement = $state<HTMLElement | undefined>();
  let groupScrollable = $state(false);
  let groupScrollStateFrame: number | null = null;
  let projectSubpanelElement = $state<HTMLDivElement | undefined>();
  let projectSubpanelBridgeElement = $state<HTMLDivElement | undefined>();
  let projectSubpanelFooterElement = $state<HTMLDivElement | undefined>();
  let projectSubpanelStyle = $state("");
  let projectSubpanelBridgeStyle = $state("");
  let projectScrollElement = $state<HTMLElement | undefined>();
  let projectScrollContentElement = $state<HTMLElement | undefined>();
  let projectScrollable = $state(false);
  let projectScrollStateFrame: number | null = null;
  let mobileBackButtonElement = $state<HTMLButtonElement | null>(null);

  const selectedProject = $derived(projects.projectById(selectedProjectId));
  /** The list of the selected project, or of `selectedGroupId` when no project is selected. */
  const selectedListKey = $derived.by((): ProjectListKey | null => {
    if (selectedProject) return projectListKey(selectedProject.groupId);
    return selectedGroupId ? projectListKey(selectedGroupId) : null;
  });
  const normalizedSearch = $derived(normalizeProjectSearch(projectSearch));
  const searchActive = $derived(normalizedSearch.length > 0);
  const groups = $derived.by(() => projects.visibleGroups());
  const visibleGroups = $derived.by(() => groups.filter(groupVisible));
  /** Projects outside every group, listed as rows of their own after the groups. */
  const ungroupedProjects = $derived.by(() => projectsInGroup(null));
  const searchResultLists = $derived.by((): ProjectList<Project>[] =>
    buildProjectLists(groups, projectsInGroup).filter((list) => list.projects.length > 0
      || (groupChoice !== undefined && list.group !== null && projectMatchesSearch(list.group, normalizedSearch))),
  );
  /** Every list in one pane, each group followed by its projects, for a layout that cannot hover a group open. */
  const flatLists = $derived(groupChoice && mobileLayout ? buildProjectLists(groups, projectsInGroup) : null);
  const searchRowCount = $derived(searchResults
    ? searchResultCount
    : searchResultLists.reduce(
        (count, list) => count + list.projects.length + (groupChoice && list.group ? 1 : 0),
        0,
      ));
  const activeGroup = $derived.by(() => groups.find((group) => group.id === activeGroupId));
  /** The groups footer's create buttons, styled like the Notes picker's New folder and New note. */
  const footerCreateButtonClass = $derived(cn(
    "flex min-w-0 flex-1 items-center justify-center gap-1.5 px-1 text-popover-foreground transition-colors hover:bg-accent hover:text-accent-foreground",
    mobileLayout ? "min-h-12 rounded-xl text-base active:bg-accent" : "min-h-8 rounded-floating-item",
  ));
  const directProjectList = $derived.by((): PickerProjectList | undefined => {
    if (selectedListKey === null) return undefined;
    const groupId = projectListGroupId(selectedListKey);
    if (groupId === null) return { key: selectedListKey, group: null };
    const group = projects.groupById(groupId);
    return group ? { key: selectedListKey, group } : undefined;
  });
  const directProjects = $derived.by(() => directProjectList ? projectsOfList(directProjectList) : []);
  const mobilePane = $derived(projectPickerMobilePane({
    mode,
    activeGroupId,
    searchActive,
  }));
  const activeGroupList = $derived.by((): PickerProjectList | undefined =>
    activeGroup ? { key: projectListKey(activeGroup.id), group: activeGroup } : undefined,
  );
  const mainProjectList = $derived(
    mobileLayout && mode === "groups" ? activeGroupList : directProjectList,
  );
  const mainProjects = $derived.by(() => (
    mainProjectList ? projectsOfList(mainProjectList) : []
  ));
  /** Whether the main panel lists groups, followed by the projects outside every group. */
  const groupsPaneShown = $derived(mode === "groups" && (!mobileLayout || mobilePane === "groups"));
  const mobileNestedBackAction = $derived(projectPickerMobileBackAction({
    mode,
    activeGroupId,
    searchActive,
    createGroupOpen,
    createProjectListKey,
  }));
  const projectRowsHaveChildren = $derived(showProjectChildren);

  const customOrder = $derived(preferences.projectsSidebarOrder === "custom");
  /** Groups drag by their row in the custom order. */
  const groupDrag = createSidebarOrderDrag({
    getIds: () => visibleGroups.map((group) => group.id),
    enabled: () => customOrder && !searchActive,
    save: (orderedIds) => projects.reorderGroups(orderedIds),
    description: "project groups from the project picker",
  });
  /** Projects drag by their row in the custom order, in the main panel, the open group subpanel, or under their group. */
  const projectDrag = createSidebarOrderDrag({
    getIds: () => draggableProjects.map((project) => project.id),
    enabled: () => customOrder && !searchActive,
    isStarred: (projectId) => projects.isProjectStarred(projectId),
    kindOf: (projectId) => projects.projectById(projectId)?.groupId ?? "",
    save: async (orderedIds) => {
      await projects.reorderProjectsInGroup(projects.projectById(orderedIds[0])?.groupId ?? null, orderedIds);
    },
    description: "projects from the project picker",
  });
  const projectDragList = $derived(mode === "groups" && !mobileLayout ? activeGroupList : mainProjectList);
  const draggableProjects = $derived.by((): Project[] => {
    if (flatLists) return flatLists.flatMap((list) => list.group ? list.projects : []);
    return projectDragList ? projectsOfList(projectDragList) : [];
  });
  /** Projects outside every group drag by their root row in the groups pane, after the groups. */
  const rootProjectDrag = createSidebarOrderDrag({
    getIds: () => ungroupedProjects.map((project) => project.id),
    enabled: () => customOrder && !searchActive && groupsPaneShown,
    isStarred: (projectId) => projects.isProjectStarred(projectId),
    save: (orderedIds) => projects.reorderProjectsInGroup(null, orderedIds),
    description: "projects without a group from the project picker",
  });
  $effect(() => groupDrag.reset);
  $effect(() => projectDrag.reset);
  $effect(() => rootProjectDrag.reset);

  /** A lifted group or project closes the panels it would otherwise open while passing over rows. */
  $effect(() => {
    const groupLifted = groupDrag.draggedId !== null || rootProjectDrag.draggedId !== null;
    const projectLifted = projectDrag.draggedId !== null;
    if (!groupLifted && !projectLifted) return;
    untrack(() => {
      projectPreviewDelay.cancel();
      onProjectPreviewClose?.();
      if (groupLifted) closeProjectSubpanel();
    });
  });

  function rowDragActive(): boolean {
    return groupDrag.draggedId !== null
      || projectDrag.draggedId !== null
      || rootProjectDrag.draggedId !== null;
  }

  /** Projects of a group, or of no group when `groupId` is `null`, narrowed by the search. */
  function projectsInGroup(groupId: string | null): Project[] {
    const groupProjects = showInactiveProjects
      ? projects.projectsForGroupIncludingInactive(groupId)
      : projects.projectsForGroup(groupId);
    if (!normalizedSearch) return groupProjects;
    return groupProjects.filter((project) => projectMatchesSearch(project, normalizedSearch));
  }

  function projectsOfList(list: PickerProjectList): Project[] {
    return projectsInGroup(list.group?.id ?? null);
  }

  function groupVisible(group: ProjectGroup): boolean {
    if (!normalizedSearch) return true;
    return projectsInGroup(group.id).length > 0;
  }

  /** Accessible name of a project row, naming its group when it has one. */
  function selectProjectLabel(project: Project, group: ProjectGroup | null): string {
    return group
      ? t("projects.actions.selectProject", project.name, group.name)
      : t("projects.actions.selectUngroupedProject", project.name);
  }

  /** Height of one rendered row in a list, or undefined before any row renders. */
  function measuredRowHeight(content: HTMLElement | undefined): number | undefined {
    const row = content?.querySelector<HTMLElement>(".menu-item");
    return row && row.offsetHeight > 0 ? row.offsetHeight : undefined;
  }

  function rowHeight(): number {
    const measured = measuredRowHeight(groupScrollContentElement);
    if (measured !== undefined) return measured;
    const rootFontSize = Number.parseFloat(getComputedStyle(document.documentElement).fontSize);
    return Number.isFinite(rootFontSize)
      ? rootFontSize * PANEL_ROW_HEIGHT_REM
      : PANEL_FALLBACK_ROW_HEIGHT;
  }

  function cssPixelValue(value: string): number {
    const parsed = Number.parseFloat(value);
    return Number.isFinite(parsed) ? parsed : 0;
  }

  function scrollAreaVerticalPadding(element: HTMLElement | undefined, fallback: number): number {
    if (!element) return fallback;
    const style = getComputedStyle(element);
    return cssPixelValue(style.paddingTop) + cssPixelValue(style.paddingBottom);
  }

  function mainListEstimatedHeight(): number {
    const itemCount = searchActive
      ? searchRowCount
      : mobileLayout && mobilePane === "projects"
        ? mainProjects.length
        : mode === "projects" && directProjectList
          ? directProjects.length
          : visibleGroups.length + ungroupedProjects.length;
    return projectPickerPanelEstimatedListHeight({
      itemCount,
      visibleRows: mainVisibleRows,
      listPadding: PANEL_LIST_PADDING,
      rowHeight: rowHeight(),
    });
  }

  function updatePanelStyle(): void {
    if (mobileLayout) {
      panelHeight = panelRootElement?.clientHeight ?? 0;
      panelStyle = "height: 100%; max-height: 100%";
      return;
    }
    const headerHeight = (panelHeaderElement?.offsetHeight ?? PANEL_FALLBACK_HEADER_HEIGHT)
      + verticalBorderWidth(panelRootElement);
    const footerHeight = searchActive
      ? 0
      : panelFooterElement?.offsetHeight ?? PANEL_FALLBACK_FOOTER_HEIGHT;
    const measuredListHeight = groupScrollContentElement
      ? groupScrollContentElement.scrollHeight + scrollAreaVerticalPadding(
        groupScrollElement,
        PANEL_LIST_PADDING,
      )
      : undefined;
    const listHeight = measuredListHeight ?? mainListEstimatedHeight();
    panelHeight = projectPickerPanelHeight({
      headerHeight,
      footerHeight,
      listHeight,
      maxHeight: panelMaxHeight,
      visibleRows: mainVisibleRows,
      listPadding: PANEL_LIST_PADDING,
      rowHeight: rowHeight(),
    });
    panelStyle = [
      `height: ${panelHeight}px`,
      `max-height: ${panelHeight}px`,
    ].join("; ");
  }

  function currentPanelBounds(): ProjectPickerPanelBounds {
    if (pickerBounds) return pickerBounds;
    const margin = 8;
    const viewportBounds = {
      left: margin,
      right: window.innerWidth - margin,
      top: margin,
      bottom: window.innerHeight - margin,
    };
    const boundsElement = boundsSelector
      ? panelRootElement?.closest(boundsSelector)
      : null;
    const rect = boundsElement?.getBoundingClientRect();
    if (!rect) return viewportBounds;
    return {
      left: Math.max(rect.left, viewportBounds.left),
      right: Math.min(rect.right, viewportBounds.right),
      top: Math.max(rect.top, viewportBounds.top),
      bottom: Math.min(rect.bottom, viewportBounds.bottom),
    };
  }

  function pointerAimingAtProjectSubpanel(point: MenuAimPoint): boolean {
    if (!activeGroupAnchorElement || !projectSubpanelElement) return false;
    const anchorRect = activeGroupAnchorElement.getBoundingClientRect();
    const subpanelRect = projectSubpanelElement.getBoundingClientRect();
    const side = projectPickerSubpanelSide(anchorRect, subpanelRect);
    return isPointerAimingAtSubmenu({
      origin: projectPickerSubpanelAimOrigin(anchorRect),
      point,
      submenu: projectPickerMenuAimRect(subpanelRect),
      side,
      ...SUBMENU_AIM_TOLERANCES,
    });
  }

  function updateProjectSubpanelGeometry(): void {
    if (mobileLayout) return;
    if (!activeGroupAnchorElement || !panelRootElement) return;
    const anchorRect = activeGroupAnchorElement.getBoundingClientRect();
    const panelRect = panelRootElement.getBoundingClientRect();
    const bounds = currentPanelBounds();
    const footerHeight = (projectSubpanelFooterElement?.offsetHeight ?? SUBPANEL_FALLBACK_FOOTER_HEIGHT)
      + verticalBorderWidth(projectSubpanelElement);
    const projectCount = activeGroup ? projectsInGroup(activeGroup.id).length : 0;
    const measuredListHeight = projectScrollContentElement
      ? projectScrollContentElement.scrollHeight + scrollAreaVerticalPadding(
        projectScrollElement,
        SUBPANEL_LIST_PADDING,
      )
      : undefined;
    const geometry = projectPickerSubpanelGeometry({
      anchorRect,
      panelRect,
      bounds,
      gap: SUBPANEL_GAP,
      footerHeight,
      projectCount,
      visibleRows: subpanelVisibleRows,
      listHeight: measuredListHeight,
      listPadding: SUBPANEL_LIST_PADDING,
      rowHeight: measuredRowHeight(projectScrollContentElement) ?? SUBPANEL_ROW_HEIGHT,
    });

    projectSubpanelStyle = projectPickerPanelFrameStyle(geometry.panel);
    projectSubpanelBridgeStyle = projectPickerBridgeFrameStyle(geometry.bridge);
  }

  function refreshGroupScrollState(): void {
    groupScrollStateFrame = null;
    const element = groupScrollElement;
    if (!element) {
      groupScrollable = false;
      return;
    }
    groupScrollable = projectPickerScrollState(element).scrollable;
  }

  function requestGroupScrollStateRefresh(): void {
    if (groupScrollStateFrame !== null) cancelAnimationFrame(groupScrollStateFrame);
    groupScrollStateFrame = requestAnimationFrame(refreshGroupScrollState);
  }

  function refreshProjectScrollState(): void {
    projectScrollStateFrame = null;
    const element = projectScrollElement;
    if (!element) {
      projectScrollable = false;
      return;
    }
    projectScrollable = projectPickerScrollState(element).scrollable;
  }

  function requestProjectScrollStateRefresh(): void {
    if (projectScrollStateFrame !== null) cancelAnimationFrame(projectScrollStateFrame);
    projectScrollStateFrame = requestAnimationFrame(refreshProjectScrollState);
  }

  /** Closes the open group subpanel and its project creator; the creator for projects outside every group stays open. */
  function closeProjectSubpanel(): void {
    groupSubpanelDelay.cancel();
    activeGroupId = null;
    activeGroupAnchorElement = null;
    if (untrack(() => createProjectListKey) !== UNGROUPED_PROJECT_LIST_KEY) createProjectListKey = null;
    projectSubpanelFooterElement = undefined;
    projectSubpanelStyle = "";
    projectSubpanelBridgeStyle = "";
  }

  function showProjectSubpanel(
    group: ProjectGroup,
    target: EventTarget | null,
  ): void {
    groupSubpanelDelay.cancel();
    if (activeGroupId !== group.id) {
      if (mobileLayout || createProjectListKey !== UNGROUPED_PROJECT_LIST_KEY) createProjectListKey = null;
      projectPreviewDelay.cancel();
      onProjectPreviewClose?.();
    }
    activeGroupId = group.id;
    activeGroupAnchorElement = target instanceof HTMLElement ? target : null;
    if (mobileLayout) {
      void tick().then(() => mobileBackButtonElement?.focus());
      return;
    }
    updateProjectSubpanelGeometry();
    void tick().then(updateProjectSubpanelGeometry);
  }

  /** Switches to a hovered group now, or after the grace delay while the pointer is heading into the open subpanel. */
  function hoverGroup(group: ProjectGroup, event: PointerEvent): void {
    const target = event.currentTarget;
    if (activeGroupId && pointerAimingAtProjectSubpanel(projectPickerPointerPoint(event))) {
      groupSubpanelDelay.schedule(() => showProjectSubpanel(group, target));
      return;
    }
    showProjectSubpanel(group, target);
  }

  function setPictureEditing(editing: boolean): void {
    pictureEditing = editing;
    if (!editing) return;
    groupSubpanelDelay.cancel();
    projectPreviewDelay.cancel();
  }

  function handleGroupPointerEnter(group: ProjectGroup, event: PointerEvent): void {
    if (mobileLayout || pictureEditing || rowDragActive()) return;
    if (activeGroupId === group.id) {
      groupSubpanelDelay.cancel();
      return;
    }
    hoverGroup(group, event);
  }

  function handleGroupPointerMove(group: ProjectGroup, event: PointerEvent): void {
    if (mobileLayout || pictureEditing || rowDragActive() || activeGroupId === group.id) return;
    hoverGroup(group, event);
  }

  function isProjectSubpanelBoundaryTarget(target: EventTarget | null): boolean {
    if (!(target instanceof Node)) return false;
    return Boolean(
      activeGroupAnchorElement?.contains(target)
      || projectSubpanelBridgeElement?.contains(target)
      || projectSubpanelElement?.contains(target)
      || projectChildContainsTarget?.(target)
    );
  }

  function handleProjectSubpanelBoundaryLeave(event: PointerEvent): void {
    if (mobileLayout) return;
    if (pictureEditing || isProjectSubpanelBoundaryTarget(event.relatedTarget)) return;
    groupSubpanelDelay.schedule(() => {
      projectPreviewDelay.cancel();
      onProjectPreviewClose?.();
      closeProjectSubpanel();
    });
  }

  function previewProject(project: Project, target: EventTarget | null): void {
    if (mobileLayout || !showProjectChildren || !(target instanceof HTMLElement)) return;
    onProjectPreview?.(
      project,
      target,
      target.closest<HTMLDivElement>(".project-picker-panel"),
    );
  }

  /** Previews a hovered project now, or after the grace delay while the pointer is heading into the open child panel. */
  function hoverProject(project: Project, event: PointerEvent): void {
    const target = event.currentTarget;
    if (activeProjectId && pointerAimingAtProjectChild?.(projectPickerPointerPoint(event))) {
      projectPreviewDelay.schedule(() => previewProject(project, target));
      return;
    }
    projectPreviewDelay.cancel();
    previewProject(project, target);
  }

  function handleProjectPointerEnter(project: Project, event: PointerEvent): void {
    if (pictureEditing || rowDragActive()) return;
    if (activeProjectId === project.id) {
      projectPreviewDelay.cancel();
      return;
    }
    hoverProject(project, event);
  }

  function handleProjectPointerMove(project: Project, event: PointerEvent): void {
    if (pictureEditing || rowDragActive() || activeProjectId === project.id) return;
    hoverProject(project, event);
  }

  function handleProjectPointerLeave(event: PointerEvent): void {
    if (projectChildContainsTarget?.(event.relatedTarget)) return;
    projectPreviewDelay.schedule(() => onProjectPreviewClose?.());
  }

  /** Closes the open group subpanel and its preview, then previews a root project row in their place. */
  function leaveGroupSubpanelFor(project: Project, target: EventTarget | null): void {
    projectPreviewDelay.cancel();
    onProjectPreviewClose?.();
    closeProjectSubpanel();
    previewProject(project, target);
  }

  /**
   * Hovers a project outside every group in the groups pane. An open group subpanel closes now, or after the grace
   * delay while the pointer is heading into it.
   */
  function handleRootProjectPointer(project: Project, event: PointerEvent): void {
    if (mobileLayout || pictureEditing || rowDragActive()) return;
    if (activeGroupId === null) {
      if (event.type === "pointerenter") handleProjectPointerEnter(project, event);
      else handleProjectPointerMove(project, event);
      return;
    }
    const target = event.currentTarget;
    if (pointerAimingAtProjectSubpanel(projectPickerPointerPoint(event))) {
      groupSubpanelDelay.schedule(() => leaveGroupSubpanelFor(project, target));
      return;
    }
    leaveGroupSubpanelFor(project, target);
  }

  function handleRootProjectFocus(project: Project, target: EventTarget | null): void {
    if (mobileLayout) return;
    if (activeGroupId === null) previewProject(project, target);
    else leaveGroupSubpanelFor(project, target);
  }

  /** Route a row click to a new tab when the gesture asks for one, else select the project. */
  function handleProjectRowClick(event: MouseEvent, project: Project): void {
    const intent = onProjectOpenInNewTab ? openInNewTabIntent(event) : null;
    if (intent) {
      event.preventDefault();
      onProjectOpenInNewTab?.(project, intent);
      return;
    }
    if (event.type === "click") void activateProject(project);
  }

  async function activateProject(project: Project): Promise<void> {
    await onProjectSelected(project);
    projectSearch = "";
  }

  async function chooseGroup(group: Pick<ProjectGroup, "id">): Promise<void> {
    await groupChoice?.onSelect(group);
    projectSearch = "";
  }

  /** Chooses a group when the picker allows it. Its arrow still opens its projects, for a pointer that cannot hover. */
  function handleGroupRowClick(event: MouseEvent, group: ProjectGroup): void {
    const onArrow = event.target instanceof Element && event.target.closest("[data-open-project-group]") !== null;
    if (groupChoice && !onArrow) void chooseGroup(group);
    else showProjectSubpanel(group, event.currentTarget);
  }

  async function clearProject(): Promise<void> {
    await onClearProject?.();
    projectSearch = "";
  }

  function updateProjectSearch(value: string): void {
    projectSearch = value;
    if (!mobileLayout || value.trim().length === 0) return;
    createGroupOpen = false;
    createProjectListKey = null;
  }

  function showMobileGroups(): void {
    const previousGroupId = activeGroupId;
    onProjectPreviewClose?.();
    closeProjectSubpanel();
    if (!previousGroupId) return;
    void tick().then(() => {
      const groupButtons = panelRootElement?.querySelectorAll<HTMLButtonElement>(
        "[data-mobile-project-group-id]",
      );
      const previousButton = Array.from(groupButtons ?? []).find(
        (button) => button.dataset.mobileProjectGroupId === previousGroupId,
      );
      previousButton?.focus();
    });
  }

  function closeMobileGroupCreator(): void {
    createGroupOpen = false;
    void tick().then(() => {
      panelRootElement?.querySelector<HTMLButtonElement>(
        "[data-mobile-create-project-group]",
      )?.focus();
    });
  }

  function closeMobileProjectCreator(): void {
    const listKey = createProjectListKey;
    createProjectListKey = null;
    void tick().then(() => {
      const createButtons = panelRootElement?.querySelectorAll<HTMLButtonElement>("[data-mobile-create-project]");
      Array.from(createButtons ?? []).find((button) => button.dataset.mobileCreateProject === listKey)?.focus();
    });
  }

  /** Opens the creator for a group or for projects outside every group, closing the group creator. */
  function openProjectCreator(listKey: ProjectListKey): void {
    createGroupOpen = false;
    createProjectListKey = listKey;
  }

  /**
   * Runs the new item shortcut on the groups level: it clears a search, which hides the footer, and opens the creator
   * for a project outside every group. The key stays inside the picker so no view's own new item shortcut also runs.
   */
  function handlePanelKeydown(event: KeyboardEvent): void {
    if (mode !== "groups" || (mobileLayout && activeGroup) || !isNewItemShortcut(event)) return;
    event.preventDefault();
    event.stopPropagation();
    if (createProjectListKey === UNGROUPED_PROJECT_LIST_KEY) return;
    projectSearch = "";
    openProjectCreator(UNGROUPED_PROJECT_LIST_KEY);
  }

  function openGroupCreator(): void {
    if (createProjectListKey === UNGROUPED_PROJECT_LIST_KEY) createProjectListKey = null;
    createGroupOpen = true;
  }

  /** Closes the group creator or the ungrouped project creator in the groups footer. */
  function closeGroupsFooterCreator(): void {
    if (mobileLayout) {
      if (createGroupOpen) closeMobileGroupCreator();
      else closeMobileProjectCreator();
      return;
    }
    createGroupOpen = false;
    if (createProjectListKey === UNGROUPED_PROJECT_LIST_KEY) createProjectListKey = null;
  }

  function handleMobileNestedBack(): void {
    if (mobileNestedBackAction === "close-project-creator") {
      closeMobileProjectCreator();
      return;
    }
    if (mobileNestedBackAction === "close-group-creator") {
      closeMobileGroupCreator();
      return;
    }
    if (mobileNestedBackAction === "clear-search") {
      projectSearch = "";
      return;
    }
    if (mobileNestedBackAction === "show-groups") {
      showMobileGroups();
      return;
    }
    onClose?.();
  }

  async function submitGroup(): Promise<void> {
    const name = groupDraft.trim();
    if (!name) return;
    const groupId = await draftPictures.submit(GROUP_CREATOR, ({ color, ...picture }) => projects.addGroup(name, color, picture));
    groupDraft = "";
    if (mobileLayout) closeMobileGroupCreator();
    else createGroupOpen = false;
    if (groupChoice && groupId) await chooseGroup({ id: groupId });
  }

  function projectDraftError(listKey: ProjectListKey): string | null {
    const draft = projectDraftByList[listKey] ?? "";
    const groupId = projectListGroupId(listKey);
    const taken = isProjectNameTaken(projects.projects, groupId, draft)
      || (projectNameKey(draft) !== "" && refusedProjectNameByList[listKey] === projectNameKey(draft));
    if (!taken) return null;
    return groupId === null
      ? t("projects.navigator.ungroupedProjectNameTaken")
      : t("projects.navigator.projectNameTaken");
  }

  async function submitProject(listKey: ProjectListKey): Promise<void> {
    const name = (projectDraftByList[listKey] ?? "").trim();
    if (!name || projectDraftError(listKey)) return;
    try {
      await draftPictures.submit(listKey, ({ color, ...picture }) =>
        projects.addProject(projectListGroupId(listKey), name, color, picture));
    } catch (error: unknown) {
      if (!isProjectNameTakenError(error)) throw error;
      refusedProjectNameByList = { ...refusedProjectNameByList, [listKey]: projectNameKey(name) };
      return;
    }
    projectDraftByList = { ...projectDraftByList, [listKey]: "" };
    if (mobileLayout) closeMobileProjectCreator();
    else createProjectListKey = null;
    await onProjectCreated?.(projects.selectedProjectId);
    if (closeOnProjectCreate) {
      projectSearch = "";
    }
  }

  $effect(() => {
    if (mode === "projects") {
      closeProjectSubpanel();
      onProjectPreviewClose?.();
      return;
    }
    if (searchActive) {
      if (!mobileLayout) {
        closeProjectSubpanel();
        onProjectPreviewClose?.();
      }
      return;
    }
    if (!activeGroupId) return;
    const availableGroups = mobileLayout ? groups : visibleGroups;
    if (!availableGroups.some((group) => group.id === activeGroupId)) {
      closeProjectSubpanel();
    }
  });

  $effect(() => {
    const action = mobileNestedBackAction;
    if (!mobileLayout || action === "close-picker") return;
    return mobileBackStack.activate({ handle: handleMobileNestedBack });
  });

  $effect(() => {
    const maxHeight = panelMaxHeight;
    const activeSearch = searchActive;
    const panelMode = mode;
    const groupCount = visibleGroups.length;
    const ungroupedCount = ungroupedProjects.length;
    const resultCount = searchRowCount;
    const directProjectCount = directProjects.length;
    const mainProjectCount = mainProjects.length;
    const creatingGroup = createGroupOpen;
    const creatingProject = createProjectListKey;
    void maxHeight;
    void activeSearch;
    void panelMode;
    void groupCount;
    void ungroupedCount;
    void resultCount;
    void directProjectCount;
    void mainProjectCount;
    void creatingGroup;
    void creatingProject;
    requestAnimationFrame(() => {
      updatePanelStyle();
      requestGroupScrollStateRefresh();
      updateProjectSubpanelGeometry();
    });
  });

  $effect(() => {
    const scrollElement = groupScrollElement;
    if (!scrollElement) return;
    const resizeObserver = new ResizeObserver(() => {
      updatePanelStyle();
      requestGroupScrollStateRefresh();
      updateProjectSubpanelGeometry();
    });
    resizeObserver.observe(scrollElement);
    if (panelHeaderElement) resizeObserver.observe(panelHeaderElement);
    if (panelFooterElement) resizeObserver.observe(panelFooterElement);
    if (groupScrollContentElement) resizeObserver.observe(groupScrollContentElement);
    updatePanelStyle();
    requestGroupScrollStateRefresh();
    return () => {
      resizeObserver.disconnect();
      if (groupScrollStateFrame !== null) {
        cancelAnimationFrame(groupScrollStateFrame);
        groupScrollStateFrame = null;
      }
    };
  });

  $effect(() => {
    const scrollElement = projectScrollElement;
    if (!scrollElement) return;
    const resizeObserver = new ResizeObserver(() => {
      requestProjectScrollStateRefresh();
      updateProjectSubpanelGeometry();
    });
    resizeObserver.observe(scrollElement);
    if (projectScrollContentElement) resizeObserver.observe(projectScrollContentElement);
    if (projectSubpanelFooterElement) resizeObserver.observe(projectSubpanelFooterElement);
    requestProjectScrollStateRefresh();
    return () => {
      resizeObserver.disconnect();
      if (projectScrollStateFrame !== null) {
        cancelAnimationFrame(projectScrollStateFrame);
        projectScrollStateFrame = null;
      }
    };
  });
</script>

{#snippet projectCreator(listKey: ProjectListKey, onCancel: (() => void) | undefined)}
  <ProjectCreateForm
    bind:name={() => projectDraftByList[listKey] ?? "", (value) => { projectDraftByList = { ...projectDraftByList, [listKey]: value }; }}
    picture={draftPictures.get(listKey)}
    onPictureChange={(picture) => draftPictures.set(listKey, picture)}
    onPictureEditingChange={setPictureEditing}
    placeholder={t("projects.navigator.projectNamePlaceholder")}
    error={projectDraftError(listKey)}
    {mobileLayout}
    {iconStrokeWidth}
    onSubmit={() => void submitProject(listKey)}
    {onCancel}
  />
{/snippet}

{#snippet choiceProjectRow(project: Project, group: ProjectGroup | null, drag: SidebarOrderDrag)}
  <button
    type="button"
    {@attach drag.item(project.id)}
    onpointerdown={(event) => drag.pointerDown(event, project.id)}
    class={cn(
      "menu-item gap-2",
      mobileLayout && "min-h-12 px-3 text-base",
      group && (mobileLayout ? "pl-9.5" : "pl-8"),
      project.status === "active" ? "text-popover-foreground" : "text-popover-foreground/60",
    )}
    aria-label={selectProjectLabel(project, group)}
    onclick={() => void activateProject(project)}
  >
    <StarredIconBadge starred={projects.isProjectStarred(project.id)}><ProjectAvatar place={project} size={avatarSize} /></StarredIconBadge>
    <span class="min-w-0 flex-1 truncate">{project.name}</span>
  </button>
{/snippet}

<!-- Lists in one pane for a picker that can choose groups: each group is a row of its own with its projects indented under it. -->
{#snippet choiceLists(lists: readonly ProjectList<Project>[])}
  <div class="grid px-1">
    {#each lists as list (list.key)}
      {@const group = list.group}
      {#if group}
        <div class="px-1" {@attach groupDrag.item(group.id)}>
          <div class="flex items-center">
            <button
              type="button"
              onpointerdown={(event) => groupDrag.pointerDown(event, group.id)}
              class={cn("menu-item min-w-0 flex-1 gap-2", mobileLayout && "min-h-12 px-3 text-base")}
              aria-label={t("projects.actions.selectGroup", group.name)}
              onclick={() => void chooseGroup(group)}
            >
              <ProjectAvatar place={group} size={avatarSize} class="shrink-0" />
              <span class="min-w-0 flex-1 truncate">{group.name}</span>
            </button>
            {#if mobileLayout && !searchActive}
              <button
                type="button"
                data-mobile-create-project={list.key}
                class="flex size-12 shrink-0 items-center justify-center rounded-xl text-popover-foreground/60 active:bg-accent"
                aria-label={t("projects.navigator.createProjectInGroup", group.name)}
                onclick={() => openProjectCreator(list.key)}
              >
                <Plus size={iconSize} strokeWidth={iconStrokeWidth} aria-hidden="true" />
              </button>
            {/if}
          </div>
          {#if list.projects.length > 0}
            <div class="grid">
              {#each list.projects as project (project.id)}
                {@render choiceProjectRow(project, group, projectDrag)}
              {/each}
            </div>
          {/if}
          {#if createProjectListKey === list.key && !searchActive}
            <div class="py-1 pl-9.5 pr-1">
              {@render projectCreator(list.key, closeMobileProjectCreator)}
            </div>
          {/if}
        </div>
      {:else}
        <div class="grid px-1">
          {#each list.projects as project (project.id)}
            {@render choiceProjectRow(project, null, rootProjectDrag)}
          {/each}
        </div>
      {/if}
    {/each}
  </div>
{/snippet}

<svelte:window
  onkeydown={(event) => {
    if (!mobileLayout || event.key !== "Escape") return;
    event.preventDefault();
    event.stopPropagation();
    handleMobileNestedBack();
  }}
/>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  bind:this={panelRootElement}
  data-floating-root
  data-app-shortcuts="ignore"
  onkeydown={handlePanelKeydown}
  class={cn(
    "project-picker-panel surface-floating flex min-h-0 w-full flex-col overflow-hidden",
    mobileLayout && "h-full rounded-2xl",
  )}
  style={panelStyle}
>
  <div bind:this={panelHeaderElement} class={mobileLayout ? "border-b border-border/70 p-2" : "px-1.5 pb-0.5 pt-1.5"}>
    {#if mobileLayout}
      <div class="flex min-h-14 items-center gap-1">
        {#if mode === "groups" && activeGroup && !searchActive}
          <button
            bind:this={mobileBackButtonElement}
            type="button"
            class="flex min-h-12 min-w-12 items-center justify-center rounded-xl active:bg-accent"
            aria-label={t("projects.navigator.backToGroups")}
            onclick={showMobileGroups}
          >
            <ChevronLeft size={22} strokeWidth={iconStrokeWidth} aria-hidden="true" />
          </button>
        {/if}
        <h2 class="min-w-0 flex-1 truncate px-2 text-base font-semibold">
          {searchActive
            ? searchPlaceholder ?? t("calendar.eventPanel.searchProjects")
            : mainProjectList
              ? mainProjectList.group?.name ?? t("projects.navigator.noGroup")
              : t("projects.navigator.pickerLabel")}
        </h2>
        {#if onClose}
          <button
            type="button"
            data-project-picker-initial-focus="true"
            class="flex min-h-12 min-w-12 items-center justify-center rounded-xl active:bg-accent"
            aria-label={t("projects.navigator.closePicker")}
            onclick={onClose}
          >
            <X size={22} strokeWidth={iconStrokeWidth} aria-hidden="true" />
          </button>
        {/if}
      </div>
    {/if}
    <div class={cn(
      "flex items-center gap-1.5",
      showSearch ? "field" : "justify-end empty:hidden",
      showSearch && (mobileLayout ? "min-h-12 rounded-xl pl-3" : "py-0 pl-2 pr-1"),
    )}>
      {#if showSearch}
        <Search size={mobileLayout ? 18 : 13} strokeWidth={iconStrokeWidth} class="shrink-0 text-popover-foreground/60" />
        <input
          type="search"
          value={projectSearch}
          oninput={(event) => updateProjectSearch(event.currentTarget.value)}
          placeholder={searchPlaceholder ?? t("calendar.eventPanel.searchProjects")}
          class={cn(
            "project-picker-search field-bare text-popover-foreground",
            mobileLayout && "h-12 text-base",
          )}
        />
      {/if}
      {#if showOrderMenu || showInactiveToggle}
        <div class="flex shrink-0 items-center">
          {#if showOrderMenu}
            <SidebarOrderMenu
              order={preferences.projectsSidebarOrder}
              label={t("projects.navigator.sortGroupsAndProjects")}
              buttonClass={cn(
                "flex shrink-0 items-center justify-center text-popover-foreground/60 hover:bg-accent hover:text-accent-foreground",
                mobileLayout ? "h-12 w-12 rounded-xl" : "h-6 w-6 rounded",
              )}
              activeClass="bg-accent text-accent-foreground"
              iconSize={mobileLayout ? 18 : 13}
              {iconStrokeWidth}
              menuZIndexClass="z-90"
              onSelect={(order) => { if (order) preferences.setProjectsSidebarOrder(order); }}
            />
          {/if}
          {#if showInactiveToggle}
            <button
              type="button"
              class={cn(
                "flex shrink-0 items-center justify-center text-popover-foreground/60 hover:bg-accent hover:text-accent-foreground",
                mobileLayout ? "h-12 w-12 rounded-xl" : "h-6 w-6 rounded",
              )}
              aria-label={showInactiveProjects ? t("projects.navigator.hideInactive") : t("projects.navigator.showInactive")}
              title={showInactiveProjects ? t("projects.navigator.hideInactive") : t("projects.navigator.showInactive")}
              onclick={() => {
                onShowInactiveProjectsChange?.(!showInactiveProjects);
              }}
            >
              {#if showInactiveProjects}
                <EyeOff size={mobileLayout ? 18 : 13} strokeWidth={iconStrokeWidth} />
              {:else}
                <Eye size={mobileLayout ? 18 : 13} strokeWidth={iconStrokeWidth} />
              {/if}
            </button>
          {/if}
        </div>
      {/if}
      {#if mobileLayout && searchActive}
        <button
          type="button"
          onclick={() => { projectSearch = ""; }}
          class="flex h-12 w-12 shrink-0 items-center justify-center rounded-xl text-popover-foreground/60 active:bg-accent"
          aria-label={t("projects.navigator.clearSearch")}
        >
          <X size={18} strokeWidth={iconStrokeWidth} />
        </button>
      {:else if showClearProject && (selectedProjectId || groupChoice?.selectedGroupId)}
        <button
          type="button"
          onclick={() => { void clearProject(); }}
          class={cn(
            "flex shrink-0 items-center justify-center text-popover-foreground/60 hover:bg-accent hover:text-accent-foreground",
            mobileLayout ? "h-12 w-12 rounded-xl" : "h-6 w-6 rounded",
          )}
          aria-label={t("calendar.eventPanel.projectPlaceholder")}
        >
          <Trash2 size={mobileLayout ? 18 : 13} strokeWidth={iconStrokeWidth} />
        </button>
      {/if}
    </div>
  </div>

  <div class="relative min-h-0 flex-1">
    <div
      bind:this={groupScrollElement}
      use:scrollEdgeFadeAction
      class={cn(
        "hide-scrollbar h-full min-h-0 overflow-y-auto",
        mobileLayout ? "overscroll-contain px-1 py-2" : "pb-1 pt-0.5",
        groupScrollable && "pr-2",
      )}
    >
      <div bind:this={groupScrollContentElement} class="flow-root">
        {#if projects.loading && !projects.loaded}
          <Loading layout="rows" rows={3} label={t("projects.loading")} />
        {:else if projects.loadError}
          <Notice class="px-3 py-2" message={t("projects.loadFailed")} copy={projects.loadError ?? false} onRetry={() => projects.load()} />
        {:else if searchActive && searchResults}
          {@render searchResults()}
        {:else if searchActive && searchResultLists.length === 0}
          <div class="px-3 py-2 text-popover-foreground/60">
            {t("calendar.eventPanel.noProjectsFound")}
          </div>
        {:else if searchActive && groupChoice}
          {@render choiceLists(searchResultLists)}
        {:else if searchActive}
          <div class="grid px-1">
            {#each searchResultLists as resultList (resultList.key)}
              <div class="px-1 pb-1">
                <div class="menu-label">
                  {resultList.group?.name ?? t("projects.navigator.noGroup")}
                </div>
                <div class="grid">
                  {#each resultList.projects as project (project.id)}
                    <button
                      type="button"
                      class={cn(
                        "menu-item gap-2",
                        mobileLayout && "min-h-12 px-3 text-base",
                        project.status === "active" ? "text-popover-foreground" : "text-popover-foreground/60",
                      )}
                      aria-label={selectProjectLabel(project, resultList.group)}
                      onmousedown={preventMiddleClickAutoscroll}
                  onclick={(event) => handleProjectRowClick(event, project)}
                  onauxclick={(event) => handleProjectRowClick(event, project)}
                    >
                      <StarredIconBadge starred={projects.isProjectStarred(project.id)}><ProjectAvatar place={project} size={avatarSize} /></StarredIconBadge>
                      <span class="min-w-0 flex-1 truncate">{project.name}</span>
                      {#if showLifecycleBadges && project.status !== "active"}
                        <ProjectLifecycleIcon status={project.status} size={iconSize} strokeWidth={iconStrokeWidth} class="text-popover-foreground/60" />
                      {/if}
                      {#if projectRowsHaveChildren}
                        <ChevronRight size={mobileLayout ? 18 : 13} strokeWidth={iconStrokeWidth} class="shrink-0 text-popover-foreground/60" />
                      {/if}
                    </button>
                  {/each}
                </div>
              </div>
            {/each}
          </div>
        {:else if groupsPaneShown}
          {#if visibleGroups.length === 0 && ungroupedProjects.length === 0}
            <div class="px-3 py-2 text-popover-foreground/60">
              {t("calendar.eventPanel.noProjectsFound")}
            </div>
          {:else if flatLists}
            {@render choiceLists(flatLists)}
          {:else}
            <div class={mobileLayout ? "grid px-1" : "grid pl-1"}>
              {#each visibleGroups as group (group.id)}
                <div class={mobileLayout ? "px-1" : "pl-1 pr-1"} {@attach groupDrag.item(group.id)}>
                  <button
                    type="button"
                    data-mobile-project-group-id={mobileLayout ? group.id : undefined}
                    onpointerdown={(event) => groupDrag.pointerDown(event, group.id)}
                    class={cn(
                      "menu-item grid gap-2",
                      mobileLayout
                        ? "min-h-12 grid-cols-[1.125rem_minmax(0,1fr)_1.5rem] px-3"
                        : "grid-cols-[1rem_minmax(0,1fr)_1rem]",
                    )}
                    aria-expanded={mobileLayout ? undefined : activeGroupId === group.id}
                    onpointerenter={(event) => handleGroupPointerEnter(group, event)}
                    onpointermove={(event) => handleGroupPointerMove(group, event)}
                    onpointerleave={handleProjectSubpanelBoundaryLeave}
                    onfocus={(event) => {
                      if (!mobileLayout) showProjectSubpanel(group, event.currentTarget);
                    }}
                    onclick={(event) => handleGroupRowClick(event, group)}
                  >
                    <ProjectAvatar place={group} size={avatarSize} class="shrink-0" />
                    <span class={cn("truncate", mobileLayout && "text-base")}>{group.name}</span>
                    <span data-open-project-group class="flex items-center justify-end self-stretch">
                      <ChevronRight size={mobileLayout ? 18 : 13} strokeWidth={iconStrokeWidth} class="size-4 text-popover-foreground/60" />
                    </span>
                  </button>
                </div>
              {/each}
              {#each ungroupedProjects as project (project.id)}
                <div class={mobileLayout ? "px-1" : "pl-1 pr-1"} {@attach rootProjectDrag.item(project.id)}>
                  <button
                    type="button"
                    onpointerdown={(event) => rootProjectDrag.pointerDown(event, project.id)}
                    class={cn(
                      "menu-item gap-2",
                      mobileLayout && "min-h-12 px-3 text-base",
                      projectRowsHaveChildren
                        ? mobileLayout
                          ? "grid grid-cols-[1.125rem_minmax(0,1fr)_auto]"
                          : "grid grid-cols-[1rem_minmax(0,1fr)_auto]"
                        : "flex",
                      project.status === "active" ? "text-popover-foreground" : "text-popover-foreground/60",
                    )}
                    data-highlighted={activeProjectId === project.id || undefined}
                    aria-label={selectProjectLabel(project, null)}
                    onpointerenter={(event) => handleRootProjectPointer(project, event)}
                    onpointermove={(event) => handleRootProjectPointer(project, event)}
                    onpointerleave={handleProjectPointerLeave}
                    onfocus={(event) => handleRootProjectFocus(project, event.currentTarget)}
                    onmousedown={preventMiddleClickAutoscroll}
                    onclick={(event) => handleProjectRowClick(event, project)}
                    onauxclick={(event) => handleProjectRowClick(event, project)}
                  >
                    <StarredIconBadge starred={projects.isProjectStarred(project.id)}><ProjectAvatar place={project} size={avatarSize} /></StarredIconBadge>
                    <span class="min-w-0 flex-1 truncate">{project.name}</span>
                    {#if projectRowsHaveChildren || (showLifecycleBadges && project.status !== "active")}
                      <span class="flex min-w-0 items-center justify-end gap-1">
                        {#if showLifecycleBadges && project.status !== "active"}
                          <ProjectLifecycleIcon status={project.status} size={iconSize} strokeWidth={iconStrokeWidth} class="text-popover-foreground/60" />
                        {/if}
                        {#if projectRowsHaveChildren}<ChevronRight size={mobileLayout ? 18 : 13} strokeWidth={iconStrokeWidth} class="shrink-0 text-popover-foreground/60" />{/if}
                      </span>
                    {/if}
                  </button>
                </div>
              {/each}
            </div>
          {/if}
        {:else if !mainProjectList}
          <div class="px-3 py-2 text-popover-foreground/60">
            {t("projects.navigator.empty")}
          </div>
        {:else if mainProjects.length === 0}
          <div class="px-3 py-2 text-popover-foreground/60">
            {t("calendar.eventPanel.noProjectsFound")}
          </div>
        {:else}
          <div class="grid px-1">
            {#each mainProjects as project (project.id)}
              <div class="px-1" {@attach projectDrag.item(project.id)}>
                <button
                  type="button"
                  onpointerdown={(event) => projectDrag.pointerDown(event, project.id)}
                  class={cn(
                    "menu-item gap-2",
                    mobileLayout && "min-h-12 px-3 text-base",
                    projectRowsHaveChildren
                      ? mobileLayout
                        ? "grid grid-cols-[1.5rem_minmax(0,1fr)_auto]"
                        : "grid grid-cols-[1rem_minmax(0,1fr)_auto]"
                      : "flex",
                    project.status === "active" ? "text-popover-foreground" : "text-popover-foreground/60",
                  )}
                  data-highlighted={activeProjectId === project.id || undefined}
                  aria-label={selectProjectLabel(project, mainProjectList.group)}
                  onpointerenter={(event) => handleProjectPointerEnter(project, event)}
                  onpointermove={(event) => handleProjectPointerMove(project, event)}
                  onpointerleave={handleProjectPointerLeave}
                  onfocus={(event) => previewProject(project, event.currentTarget)}
                  onmousedown={preventMiddleClickAutoscroll}
                  onclick={(event) => handleProjectRowClick(event, project)}
                  onauxclick={(event) => handleProjectRowClick(event, project)}
                >
                  <StarredIconBadge starred={projects.isProjectStarred(project.id)}><ProjectAvatar place={project} size={avatarSize} /></StarredIconBadge>
                  <span class="min-w-0 flex-1 truncate">{project.name}</span>
                  {#if projectRowsHaveChildren || (showLifecycleBadges && project.status !== "active")}
                    <span class="flex min-w-0 items-center justify-end gap-1">
                      {#if showLifecycleBadges && project.status !== "active"}
                        <ProjectLifecycleIcon status={project.status} size={iconSize} strokeWidth={iconStrokeWidth} class="text-popover-foreground/60" />
                      {/if}
                      {#if projectRowsHaveChildren}<ChevronRight size={mobileLayout ? 18 : 13} strokeWidth={iconStrokeWidth} class="shrink-0 text-popover-foreground/60" />{/if}
                    </span>
                  {/if}
                </button>
              </div>
            {/each}
          </div>
        {/if}
        {#if groupsFooter && groupsPaneShown && !searchActive}{@render groupsFooter()}{/if}
      </div>
    </div>
    {#if !mobileLayout}
      <CalendarScrollbar
        scrollContainer={groupScrollElement}
        stickyTop={4}
        stickyBottom={4}
        wheelPassthrough
      />
    {/if}
  </div>

  {#if !searchActive}
    <div
      bind:this={panelFooterElement}
      class={cn(
        "relative z-10 shrink-0 bg-popover",
        mobileLayout ? "max-h-[55%] overflow-y-auto overscroll-contain p-2" : "p-1.5",
      )}
    >
      <div class="pointer-events-none absolute left-1.5 right-1.5 top-0 border-t border-border/70"></div>
      {#if mode === "groups" && (!mobileLayout || !activeGroup)}
        {#if createGroupOpen}
          <ProjectCreateForm
            bind:name={groupDraft}
            picture={draftPictures.get(GROUP_CREATOR)}
            onPictureChange={(picture) => draftPictures.set(GROUP_CREATOR, picture)}
            onPictureEditingChange={setPictureEditing}
            placeholder={t("projects.navigator.groupNamePlaceholder")}
            {mobileLayout}
            {iconStrokeWidth}
            onSubmit={() => void submitGroup()}
            onCancel={closeGroupsFooterCreator}
          />
        {:else if createProjectListKey === UNGROUPED_PROJECT_LIST_KEY}
          {@render projectCreator(UNGROUPED_PROJECT_LIST_KEY, closeGroupsFooterCreator)}
        {:else}
          <div class={cn("flex items-center", mobileLayout ? "min-h-12" : "min-h-8")}>
            <button
              type="button"
              data-mobile-create-project-group={mobileLayout ? "true" : undefined}
              class={footerCreateButtonClass}
              onclick={openGroupCreator}
            >
              <Plus size={mobileLayout ? 18 : 13} strokeWidth={iconStrokeWidth} class="shrink-0" aria-hidden="true" />
              <span class="truncate">{t("calendar.eventPanel.newGroup")}</span>
            </button>
            <div class="mx-1 h-5 border-l border-border/70" aria-hidden="true"></div>
            <button
              type="button"
              data-mobile-create-project={mobileLayout ? UNGROUPED_PROJECT_LIST_KEY : undefined}
              class={footerCreateButtonClass}
              aria-keyshortcuts="Control+N Meta+N"
              onclick={() => openProjectCreator(UNGROUPED_PROJECT_LIST_KEY)}
            >
              <Plus size={mobileLayout ? 18 : 13} strokeWidth={iconStrokeWidth} class="shrink-0" aria-hidden="true" />
              <span class="truncate">{t("calendar.eventPanel.newProject")}</span>
            </button>
          </div>
        {/if}
      {:else if mainProjectList}
        {#if createProjectListKey === mainProjectList.key}
          {@render projectCreator(mainProjectList.key, mobileLayout ? closeMobileProjectCreator : undefined)}
        {:else}
          <button
            type="button"
            data-mobile-create-project={mobileLayout ? mainProjectList.key : undefined}
            class={cn(
              "menu-item justify-center",
              mobileLayout && "min-h-12 rounded-xl text-base [&>svg]:size-4.5",
            )}
            onclick={() => openProjectCreator(mainProjectList.key)}
          >
            <Plus size={mobileLayout ? 18 : 13} strokeWidth={iconStrokeWidth} class="shrink-0" aria-hidden="true" />
            <span class="truncate">{t("calendar.eventPanel.newProject")}</span>
          </button>
        {/if}
      {/if}
    </div>
  {/if}
</div>

{#if !mobileLayout && mode === "groups" && !searchActive && activeGroup && activeGroupAnchorElement}
  {@const activeGroupProjects = projectsInGroup(activeGroup.id)}
  {@const activeGroupListKey = projectListKey(activeGroup.id)}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    bind:this={projectSubpanelBridgeElement}
    aria-hidden="true"
    class={cn("fixed bg-transparent", zIndexClass)}
    style={projectSubpanelBridgeStyle}
    onpointerenter={groupSubpanelDelay.cancel}
    onpointerleave={handleProjectSubpanelBoundaryLeave}
  ></div>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    bind:this={projectSubpanelElement}
    data-floating-root
    class={cn("project-picker-panel surface-floating fixed flex min-h-0 flex-col overflow-hidden", zIndexClass)}
    style={projectSubpanelStyle}
    onpointerenter={groupSubpanelDelay.cancel}
    onpointerleave={handleProjectSubpanelBoundaryLeave}
  >
    <div class="relative min-h-0 flex-1">
      <div
        bind:this={projectScrollElement}
        use:scrollEdgeFadeAction
        class={cn(
          "hide-scrollbar h-full min-h-0 overflow-y-auto py-1",
          projectScrollable ? "px-1 pr-2" : "px-1",
        )}
      >
        <div bind:this={projectScrollContentElement} class="flow-root">
          {#if activeGroupProjects.length === 0}
            <div class="px-3 py-2 text-popover-foreground/60">
              {t("calendar.eventPanel.noProjectsFound")}
            </div>
          {:else}
            <div class="grid">
              {#each activeGroupProjects as project (project.id)}
                <button
                  type="button"
                  {@attach projectDrag.item(project.id)}
                  onpointerdown={(event) => projectDrag.pointerDown(event, project.id)}
                  class={cn(
                    "menu-item gap-2",
                    showProjectChildren
                      ? "grid grid-cols-[1rem_minmax(0,1fr)_auto]"
                      : "flex",
                    project.status === "active" ? "text-popover-foreground" : "text-popover-foreground/60",
                  )}
                  data-highlighted={activeProjectId === project.id || undefined}
                  aria-label={t("projects.actions.selectProject", project.name, activeGroup.name)}
                  onpointerenter={(event) => handleProjectPointerEnter(project, event)}
                  onpointermove={(event) => handleProjectPointerMove(project, event)}
                  onpointerleave={handleProjectPointerLeave}
                  onfocus={(event) => previewProject(project, event.currentTarget)}
                  onmousedown={preventMiddleClickAutoscroll}
                  onclick={(event) => handleProjectRowClick(event, project)}
                  onauxclick={(event) => handleProjectRowClick(event, project)}
                >
                  <StarredIconBadge starred={projects.isProjectStarred(project.id)}><ProjectAvatar place={project} size={avatarSize} /></StarredIconBadge>
                  <span class="min-w-0 flex-1 truncate">{project.name}</span>
                  {#if showProjectChildren || (showLifecycleBadges && project.status !== "active")}
                    <span class="flex min-w-0 items-center justify-end gap-1">
                      {#if showLifecycleBadges && project.status !== "active"}
                        <ProjectLifecycleIcon status={project.status} size={iconSize} strokeWidth={iconStrokeWidth} class="text-popover-foreground/60" />
                      {/if}
                      {#if showProjectChildren}<ChevronRight size={13} strokeWidth={iconStrokeWidth} class="shrink-0 text-popover-foreground/60" />{/if}
                    </span>
                  {/if}
                </button>
              {/each}
            </div>
          {/if}
        </div>
      </div>
      <CalendarScrollbar
        scrollContainer={projectScrollElement}
        stickyTop={4}
        stickyBottom={4}
        wheelPassthrough
      />
    </div>

    <div bind:this={projectSubpanelFooterElement} class="relative z-10 shrink-0 bg-popover p-1.5">
      <div class="pointer-events-none absolute left-1.5 right-1.5 top-0 border-t border-border/70"></div>
      {#if createProjectListKey === activeGroupListKey}
        {@render projectCreator(activeGroupListKey, undefined)}
      {:else}
        <button
          type="button"
          class="menu-item justify-center"
          onclick={() => {
            openProjectCreator(activeGroupListKey);
            void tick().then(updateProjectSubpanelGeometry);
          }}
        >
          <Plus size={13} strokeWidth={iconStrokeWidth} class="shrink-0" aria-hidden="true" />
          <span class="truncate">{t("calendar.eventPanel.newProject")}</span>
        </button>
      {/if}
    </div>
  </div>
{/if}

<style>
  /* The search row is short on room beside the order and inactive buttons, so it has no native clear button. */
  .project-picker-search::-webkit-search-cancel-button {
    display: none;
  }

  .project-picker-panel {
    --cal-scrollbar-thumb: color-mix(in srgb, var(--popover-foreground) 18%, var(--popover));
    --cal-scrollbar-thumb-hover: color-mix(in srgb, var(--popover-foreground) 36%, var(--popover));
  }
</style>
