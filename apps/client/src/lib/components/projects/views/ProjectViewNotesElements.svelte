<script lang="ts">
  import { onMount, untrack } from "svelte";
  import NotesHierarchyPickerPanel from "$lib/components/notes/navigation/NotesHierarchyPickerPanel.svelte";
  import {
    NOTES_HIERARCHY_PANEL_LIST_PADDING,
    NOTES_HIERARCHY_PANEL_ROW_HEIGHT,
    notesHierarchyPanelChromeHeight,
  } from "$lib/notes/navigation/hierarchy-menu";
  import { useNotesWorkspace } from "$lib/stores/notes.svelte";
  import { openPlaceInTab } from "$lib/stores/place-opener";
  import { getWorkspaceTabs } from "$lib/stores/workspace-tabs.svelte";
  import type { OpenInNewTabIntent } from "$lib/workspace-tabs/gestures";
  import type { ProjectViewElementsListProps } from "./project-view-elements-loader";

  /** The pages and folders of a project, beside its Notes view in the breadcrumb panel. */
  let {
    view,
    frameStyle,
    rootElement = $bindable(),
    onPick,
    onClose,
    onRoomChange,
    onLayoutChange,
    onPointerEnter,
    onPointerLeave,
  }: ProjectViewElementsListProps = $props();

  const notes = useNotesWorkspace();
  const tabs = getWorkspaceTabs();

  /** A pick that ends after the panel closed still needs its view. */
  const shownView = untrack(() => view);

  onMount(() => {
    // The hierarchy panel shows the store's own loading and failed states.
    notes.ensureLoaded().catch((error: unknown) => console.error("Failed to load notes for the breadcrumb", error));
  });

  function reportRoom(rowCount: number): void {
    onRoomChange({
      rowCount,
      rowHeight: NOTES_HIERARCHY_PANEL_ROW_HEIGHT,
      listPadding: NOTES_HIERARCHY_PANEL_LIST_PADDING,
      chromeHeight: notesHierarchyPanelChromeHeight({ kind: "root" }, false),
    });
  }

  function openInNewTab(id: string, intent: OpenInNewTabIntent): void {
    openPlaceInTab("notes", shownView.projectId, { type: "notes-page", id }, intent);
    if (!intent.background) onClose();
  }
</script>

<NotesHierarchyPickerPanel
  bind:rootElement
  projectId={view.projectId}
  {frameStyle}
  showSearch={false}
  onPageSelected={() => onPick(shownView)}
  onPageOpenInNewTab={tabs.canOpenTabs ? openInNewTab : undefined}
  onItemCountChange={reportRoom}
  {onLayoutChange}
  {onPointerEnter}
  {onPointerLeave}
/>
