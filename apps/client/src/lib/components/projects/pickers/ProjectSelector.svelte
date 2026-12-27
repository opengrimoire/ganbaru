<script lang="ts">
  import { onMount, tick } from "svelte";
  import SquareDashedPlus from "@lucide/svelte/icons/square-dashed-plus";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { cn } from "$lib/utils";
  import { portal } from "$lib/utils/portal";
  import ProjectAvatar from "$lib/components/projects/ProjectAvatar.svelte";
  import ProjectPickerPanels from "./ProjectPickerPanels.svelte";
  import ProjectPickerMobileDialog from "./ProjectPickerMobileDialog.svelte";
  import TapTooltip from "$lib/components/ui/TapTooltip.svelte";
  import { eventPlaceIds, NO_EVENT_PLACE, type EventPlace } from "$lib/calendar/event-place";
  import type { Project, ProjectGroup } from "$lib/projects/types";

  let {
    place,
    disabled = false,
    readOnly = false,
    triggerClass = undefined,
    mobileLayout = false,
    onSelect,
  }: {
    /** Project or group the event belongs to, if any. */
    place: EventPlace;
    disabled?: boolean;
    /** Shows the name of the selected project or group instead of opening the picker: on hover, or on a tap in the touch layout. */
    readOnly?: boolean;
    triggerClass?: string;
    mobileLayout?: boolean;
    onSelect: (place: EventPlace) => void;
  } = $props();

  const projects = useProjects();
  const { t } = getLocalization();
  const ICON_SIZE = 18;
  const EMPTY_ICON_STROKE_WIDTH = 1.6;
  const PANEL_MIN_WIDTH = 202;
  const PANEL_MAX_WIDTH = 259;
  const PANEL_RIGHT_NUDGE = 4;

  interface DropdownBounds {
    left: number;
    right: number;
    top: number;
    bottom: number;
  }

  let open = $state(false);
  let nameShown = $state(false);
  let search = $state("");
  let rootEl: HTMLDivElement | undefined = $state();
  let triggerEl: HTMLButtonElement | undefined = $state();
  let dropdownStyle = $state("");
  let pickerMaxHeight = $state(0);
  let pickerHeight = $state(0);

  const placeIds = $derived(eventPlaceIds(place));
  const selectedProject = $derived(projects.projectById(placeIds.projectId));
  const selectedGroup = $derived(projects.groupById(selectedProject?.groupId ?? placeIds.projectGroupId));
  const selectedPlace = $derived(selectedProject ?? selectedGroup);

  const pickerTitle = $derived.by(() => {
    if (!selectedPlace) return t("calendar.eventPanel.projectPlaceholder");
    return selectedProject && selectedGroup ? `${selectedGroup.name} → ${selectedProject.name}` : selectedPlace.name;
  });

  onMount(() => {
    void projects.ensureLoaded().catch((error) => {
      console.error("load projects failed", error);
    });

    const updateWhenOpen = () => {
      if (!open) return;
      updateDropdownGeometry();
    };
    window.addEventListener("resize", updateWhenOpen);
    window.addEventListener("scroll", updateWhenOpen, true);
    return () => {
      window.removeEventListener("resize", updateWhenOpen);
      window.removeEventListener("scroll", updateWhenOpen, true);
    };
  });

  function dropdownBounds(): DropdownBounds {
    const margin = 8;
    const panelRect = triggerEl?.closest(".event-panel-scroll")?.getBoundingClientRect();
    const viewportBounds = {
      left: margin,
      right: window.innerWidth - margin,
      top: margin,
      bottom: window.innerHeight - margin,
    };
    if (!panelRect) return viewportBounds;
    return {
      left: Math.max(panelRect.left, viewportBounds.left),
      right: Math.min(panelRect.right, viewportBounds.right),
      top: Math.max(panelRect.top, viewportBounds.top),
      bottom: Math.min(panelRect.bottom, viewportBounds.bottom),
    };
  }

  function dropdownAnchorRect(): DOMRect {
    const colorPickerEl = rootEl?.nextElementSibling;
    if (colorPickerEl instanceof HTMLElement) return colorPickerEl.getBoundingClientRect();
    return triggerEl?.getBoundingClientRect() ?? new DOMRect();
  }

  function updateDropdownGeometry(): void {
    if (mobileLayout) {
      dropdownStyle = "";
      pickerMaxHeight = 0;
      return;
    }
    if (!triggerEl) return;
    const anchorRect = dropdownAnchorRect();
    const bounds = dropdownBounds();
    const edge = 8;
    const gap = 4;
    const boundsWidth = Math.max(0, bounds.right - bounds.left);
    const width = Math.min(
      PANEL_MAX_WIDTH,
      Math.max(PANEL_MIN_WIDTH, boundsWidth),
    );
    const left = Math.min(
      Math.max(anchorRect.right + PANEL_RIGHT_NUDGE - width, bounds.left),
      bounds.right - width,
    );
    const maxHeight = Math.max(0, window.innerHeight - edge * 2);
    const height = Math.min(pickerHeight || maxHeight, maxHeight);
    const spaceBelow = window.innerHeight - edge - anchorRect.bottom - gap;
    const spaceAbove = anchorRect.top - edge - gap;
    const openAbove = spaceBelow < height && spaceAbove > spaceBelow;
    const preferredTop = openAbove
      ? anchorRect.top - gap - height
      : anchorRect.bottom + gap;
    const top = Math.min(
      Math.max(edge, preferredTop),
      Math.max(edge, window.innerHeight - edge - height),
    );

    pickerMaxHeight = maxHeight;
    dropdownStyle = [
      `left: ${Math.round(left)}px`,
      `top: ${Math.round(top)}px`,
      `width: ${Math.round(width)}px`,
    ].join("; ");
  }

  async function openDropdown(): Promise<void> {
    updateDropdownGeometry();
    open = true;
    await tick();
    updateDropdownGeometry();
  }

  function closeDropdown(): void {
    open = false;
  }

  function toggleDropdown(): void {
    if (open) closeDropdown();
    else void openDropdown();
  }

  function choosePlace(next: EventPlace): void {
    onSelect(next);
    closeDropdown();
  }

  const selectProject = (project: Project): void => choosePlace({ kind: "project", id: project.id });
  const selectGroup = (group: Pick<ProjectGroup, "id">): void => choosePlace({ kind: "group", id: group.id });
  const groupChoice = $derived({ selectedGroupId: placeIds.projectGroupId ?? null, onSelect: selectGroup });
  const clearSelection = (): void => choosePlace(NO_EVENT_PLACE);
  const handleProjectCreated = (projectId: string | null): void =>
    choosePlace(projectId ? { kind: "project", id: projectId } : NO_EVENT_PLACE);

  $effect(() => {
    if (!open) return;
    const height = pickerHeight;
    void height;
    requestAnimationFrame(updateDropdownGeometry);
  });

</script>

<div bind:this={rootEl} class="relative flex items-center" data-app-shortcuts="ignore">
  <button
    bind:this={triggerEl}
    type="button"
    disabled={disabled}
    class={cn(
      "flex shrink-0 items-center justify-center text-event-panel-muted-text transition-colors hover:text-event-panel-input-text",
      "event-identity-trigger",
      mobileLayout ? "min-h-12 min-w-12 rounded-xl active:bg-accent" : "size-4.5 rounded-sm",
      disabled && "cursor-not-allowed opacity-60",
      readOnly && "cursor-default",
      triggerClass,
    )}
    title={pickerTitle}
    aria-label={pickerTitle}
    aria-haspopup={readOnly ? undefined : "dialog"}
    aria-expanded={readOnly ? undefined : open}
    data-app-tooltip-focus-disabled="true"
    onclick={() => {
      if (disabled) return;
      if (!readOnly) toggleDropdown();
      else if (mobileLayout) nameShown = true;
    }}
  >
    {#if selectedPlace}
      <ProjectAvatar place={selectedPlace} size={ICON_SIZE} />
    {:else}
      <SquareDashedPlus size={ICON_SIZE} strokeWidth={EMPTY_ICON_STROKE_WIDTH} />
    {/if}
  </button>

  {#if nameShown && triggerEl}
    <TapTooltip anchor={triggerEl} text={pickerTitle} onClose={() => { nameShown = false; }} />
  {/if}

  {#if open}
    {#if mobileLayout}
      <ProjectPickerMobileDialog
        label={t("projects.navigator.pickerLabel")}
        closeLabel={t("projects.navigator.closePicker")}
        onClose={closeDropdown}
      >
        <ProjectPickerPanels
          selectedProjectId={placeIds.projectId ?? null}
          {groupChoice}
          bind:projectSearch={search}
          showClearProject
          closeOnProjectCreate
          onProjectSelected={selectProject}
          onProjectCreated={handleProjectCreated}
          onClearProject={clearSelection}
          mobileLayout
          onClose={closeDropdown}
        />
      </ProjectPickerMobileDialog>
    {:else}
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div use:portal class="fixed inset-0 z-60" onclick={closeDropdown}></div>
      <div
        use:portal
        class="fixed z-61"
        style={dropdownStyle}
        role="dialog"
        tabindex="-1"
        aria-label={t("projects.navigator.pickerLabel")}
      >
        <ProjectPickerPanels
          selectedProjectId={placeIds.projectId ?? null}
          {groupChoice}
          bind:projectSearch={search}
          bind:panelHeight={pickerHeight}
          panelMaxHeight={pickerMaxHeight}
          showClearProject
          closeOnProjectCreate
          onProjectSelected={selectProject}
          onProjectCreated={handleProjectCreated}
          onClearProject={clearSelection}
        />
      </div>
    {/if}
  {/if}
</div>
