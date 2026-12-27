<script lang="ts">
  import { onDestroy, onMount, tick, untrack } from "svelte";
  import { projectViewLabel } from "$lib/components/projects/sidebar/project-view-presentation";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import {
    projectPickerBridgeFrameStyle,
    projectPickerPanelFrameStyle,
    projectPickerSubpanelGeometry,
  } from "$lib/projects/picker-panels";
  import type { ProjectContentViewType, ProjectView } from "$lib/projects/types";
  import {
    loadProjectViewElements,
    readProjectViewElements,
    type ProjectViewElementsList,
    type ProjectViewElementsRoom,
  } from "./project-view-elements-loader";
  import ProjectViewElementsStatus from "./ProjectViewElementsStatus.svelte";

  /**
   * What a Notes or Chat view holds, beside its row in the breadcrumb panel of a project's views: the project's pages
   * and folders, or its channels. A pick opens in the view, which the host then shows. This frame places the panel; the
   * list inside it loads on demand.
   */
  let {
    view,
    viewType,
    anchor,
    sourcePanel,
    focusFirst = false,
    rootElement = $bindable(),
    onPick,
    onClose,
    onBack,
    onCreateChannel = undefined,
    onPointerEnter,
    onPointerLeave,
  }: {
    /** The view whose content shows. The host mounts one panel per view. */
    view: ProjectView;
    viewType: ProjectContentViewType;
    /** The view's row, which this panel opens beside. */
    anchor: HTMLElement;
    sourcePanel: HTMLElement;
    /** Whether the first row takes the keyboard focus once the list shows. */
    focusFirst?: boolean;
    /** The panel's surface; it and the bridge to the row sit in a wrapper the host reaches with `closest`. */
    rootElement?: HTMLDivElement;
    /** Shows the view, whose store already holds the picked page or channel. */
    onPick: (view: ProjectView) => void;
    /** Closes the whole breadcrumb panel. */
    onClose: () => void;
    /** Closes this panel and returns to the view's row. */
    onBack: () => void;
    /** Starts a new channel; without it the channels carry no button for one. */
    onCreateChannel?: () => void;
    onPointerEnter: () => void;
    onPointerLeave: (event: PointerEvent) => void;
  } = $props();

  type ListLoad =
    | { readonly phase: "loading" }
    | { readonly phase: "ready"; readonly List: ProjectViewElementsList }
    | { readonly phase: "failed" };

  const PANEL_GAP = 4;
  const VIEWPORT_MARGIN = 8;
  /** The room taken until the list reports its own. */
  const LOADING_ROOM: ProjectViewElementsRoom = { rowCount: 1, rowHeight: 32, listPadding: 8, chromeHeight: 0 };

  const { t } = getLocalization();

  let frameStyle = $state("");
  let bridgeStyle = $state("");
  let room = $state.raw(LOADING_ROOM);
  let listLoad = $state.raw<ListLoad>(untrack(() => {
    const List = readProjectViewElements(viewType);
    return List ? { phase: "ready", List } : { phase: "loading" };
  }));
  /** Set once the panel is gone, when a layout pass still queued has no row to measure. */
  let closed = false;

  onDestroy(() => { closed = true; });

  onMount(() => {
    if (listLoad.phase === "loading") void loadList();
    window.addEventListener("resize", updateGeometry);
    return () => window.removeEventListener("resize", updateGeometry);
  });

  $effect(() => {
    void [anchor, listLoad, room];
    updateGeometry();
    void tick().then(updateGeometry);
  });

  $effect(() => {
    if (!focusFirst || listLoad.phase !== "ready") return;
    void tick().then(() => rootElement?.querySelector<HTMLElement>("button")?.focus());
  });

  async function loadList(): Promise<void> {
    listLoad = { phase: "loading" };
    try {
      listLoad = { phase: "ready", List: await loadProjectViewElements(viewType) };
    } catch (error: unknown) {
      console.error("Failed to load the list of a project view for the breadcrumb", error);
      listLoad = { phase: "failed" };
    }
  }

  function updateGeometry(): void {
    if (closed) return;
    const geometry = projectPickerSubpanelGeometry({
      anchorRect: anchor.getBoundingClientRect(),
      panelRect: sourcePanel.getBoundingClientRect(),
      bounds: {
        left: VIEWPORT_MARGIN,
        right: window.innerWidth - VIEWPORT_MARGIN,
        top: VIEWPORT_MARGIN,
        bottom: window.innerHeight - VIEWPORT_MARGIN,
      },
      gap: PANEL_GAP,
      footerHeight: room.chromeHeight,
      panelHeight: rootElement?.getBoundingClientRect().height || undefined,
      projectCount: Math.max(1, room.rowCount),
      visibleRows: null,
      listPadding: room.listPadding,
      rowHeight: room.rowHeight,
    });
    frameStyle = projectPickerPanelFrameStyle(geometry.panel);
    bridgeStyle = projectPickerBridgeFrameStyle(geometry.bridge);
  }

  /** Escape and the left arrow go back to the row, except while a name is being typed. */
  function handleKeydown(event: KeyboardEvent): void {
    if (event.defaultPrevented || event.target instanceof HTMLInputElement) return;
    if (event.key !== "Escape" && event.key !== "ArrowLeft") return;
    event.preventDefault();
    event.stopPropagation();
    onBack();
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="contents" data-app-shortcuts="ignore" data-project-view-elements={view.id} onkeydown={handleKeydown}>
  <div
    aria-hidden="true"
    class="fixed z-81 bg-transparent"
    style={bridgeStyle}
    onpointerenter={onPointerEnter}
    onpointerleave={onPointerLeave}
  ></div>
  {#if listLoad.phase === "ready"}
    {@const List = listLoad.List}
    <List
      bind:rootElement
      {view}
      {frameStyle}
      {onPick}
      {onClose}
      {onCreateChannel}
      onRoomChange={(next) => { room = next; }}
      onLayoutChange={updateGeometry}
      {onPointerEnter}
      {onPointerLeave}
    />
  {:else}
    <ProjectViewElementsStatus
      bind:rootElement
      {frameStyle}
      failure={listLoad.phase === "failed"
        ? { message: t("common.viewLoadFailed", projectViewLabel(t, view)), retry: () => void loadList() }
        : null}
      {onPointerEnter}
      {onPointerLeave}
    />
  {/if}
</div>
