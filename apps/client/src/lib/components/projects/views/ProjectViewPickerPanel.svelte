<script lang="ts">
  import { onDestroy, tick, untrack } from "svelte";
  import Check from "@lucide/svelte/icons/check";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import Plus from "@lucide/svelte/icons/plus";
  import ProjectNameDraftForm from "$lib/components/projects/pickers/ProjectNameDraftForm.svelte";
  import {
    PROJECT_VIEW_TYPE_ICONS,
    projectViewLabel,
    projectViewTypeLabel,
  } from "$lib/components/projects/sidebar/project-view-presentation";
  import StarredIconBadge from "$lib/components/ui/StarredIconBadge.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { formatShortcut, isNewItemShortcut, SHORTCUT_MODIFIER_TOKEN } from "$lib/keyboard-shortcuts";
  import { projectEditAccess } from "$lib/projects/edit-access";
  import {
    projectPickerMenuAimRect,
    projectPickerPointerPoint,
    projectPickerSubpanelAimOrigin,
    projectPickerSubpanelSide,
  } from "$lib/projects/picker-panels";
  import { PROJECT_CONTENT_VIEW_TYPES, type ProjectView, type ProjectViewType } from "$lib/projects/types";
  import { isProjectContentViewType, projectViewAddOptions, projectViewsFor } from "$lib/projects/views";
  import { getProjectPeople } from "$lib/stores/project-people.svelte";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { getWorkspaceTabs } from "$lib/stores/workspace-tabs.svelte";
  import { anchoredPopover } from "$lib/utils/anchored-popover";
  import { createHoverDelay, isPointerAimingAtSubmenu, SUBMENU_AIM_TOLERANCES } from "$lib/utils/menu-aim";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";
  import { openInNewTabIntent, preventMiddleClickAutoscroll, type OpenInNewTabIntent } from "$lib/workspace-tabs/gestures";
  import ProjectViewElementsPanel from "./ProjectViewElementsPanel.svelte";

  /**
   * The breadcrumb panel of a project's views. A row opens its view and shows the shortcut that opens it from anywhere
   * in the project; a Notes or Chat row also shows its pages or channels beside it. The footer adds a view, whose type
   * is chosen from the button before its name. Project settings rename, order, star, and remove views.
   */
  let {
    projectId,
    maxHeight,
    onSelectView,
    onClose,
    onCreateChannel = undefined,
  }: {
    projectId: string;
    maxHeight: number;
    onSelectView: (view: ProjectView) => void;
    onClose: () => void;
    /** Starts a new channel, where the host shows the Chat that hears it. */
    onCreateChannel?: () => void;
  } = $props();

  /** What the panel shows beside or in place of its rows. The name being typed lives in `nameDraft`. */
  type PanelState =
    | { readonly kind: "list" }
    | { readonly kind: "elements"; readonly viewId: string; readonly anchor: HTMLElement }
    | {
      readonly kind: "create";
      readonly viewType: ProjectViewType;
      readonly phase: "editing" | "choosing-type" | "saving" | "failed";
    };

  const LIST: PanelState = { kind: "list" };
  /** The Ctrl and digit shortcut reaches the first nine views. */
  const SHORTCUT_VIEW_COUNT = 9;

  const projects = useProjects();
  const projectPeople = getProjectPeople();
  const tabs = getWorkspaceTabs();
  const { t } = getLocalization();
  const hoverDelay = createHoverDelay();

  let panel = $state.raw<PanelState>(LIST);
  let nameDraft = $state("");
  let rootElement = $state<HTMLDivElement | null>(null);
  let elementsElement = $state<HTMLDivElement | undefined>();
  let typeButton = $state<HTMLButtonElement | null>(null);
  let typeMenuElement = $state<HTMLDivElement | null>(null);

  const views = $derived(projects.viewsForProject(projectId));
  /** Every view of the project, including content views this window hides, so a content view already present stays unavailable. */
  const allProjectViews = $derived(projectViewsFor(projects.views, projectId, PROJECT_CONTENT_VIEW_TYPES));
  const addOptions = $derived(projectViewAddOptions(allProjectViews, projects.contentViewTypes));
  const structureEditable = $derived(projectEditAccess(projectPeople.read(projectId)).structure);
  const managersOnlyReason = $derived(structureEditable ? undefined : t("projects.access.managersOnly"));
  const elementsView = $derived.by(() => {
    const current = panel;
    return current.kind === "elements" ? views.find((view) => view.id === current.viewId) ?? null : null;
  });

  $effect(() => {
    projectPeople.ensure(projectId);
  });

  onDestroy(() => {
    hoverDelay.cancel();
    // A view still being added must not open once the panel is gone.
    panel = LIST;
  });

  // A shortcut can open another view while the panel is shown, which makes the panel's place stale.
  const openedViewId = untrack(() => projects.activeViewId);
  $effect(() => {
    if (projects.activeViewId !== openedViewId) onClose();
  });

  /** The side panel and the bridge that joins it to its row, which share a wrapper. */
  function elementsContain(target: Node): boolean {
    return elementsElement?.closest("[data-project-view-elements]")?.contains(target) ?? false;
  }

  /**
   * Shows what a Notes or Chat view holds beside its row, and nothing beside other rows. A name being typed for a new
   * view stays, since a passing pointer must not discard it.
   */
  function showElements(view: ProjectView, anchor: HTMLElement, focusFirst = false): void {
    hoverDelay.cancel();
    if (panel.kind === "create") return;
    if (!isProjectContentViewType(view.viewType)) {
      panel = LIST;
      return;
    }
    if (panel.kind !== "elements" || panel.viewId !== view.id) panel = { kind: "elements", viewId: view.id, anchor };
    if (focusFirst) void tick().then(() => elementsElement?.querySelector<HTMLElement>("button")?.focus());
  }

  function closeElements(refocus = false): void {
    hoverDelay.cancel();
    if (panel.kind !== "elements") return;
    const { anchor } = panel;
    panel = LIST;
    if (refocus) anchor.focus();
  }

  function pointerAimsAtElements(event: PointerEvent): boolean {
    if (panel.kind !== "elements" || !elementsElement) return false;
    const anchorRect = panel.anchor.getBoundingClientRect();
    const submenu = elementsElement.getBoundingClientRect();
    return isPointerAimingAtSubmenu({
      origin: projectPickerSubpanelAimOrigin(anchorRect),
      point: projectPickerPointerPoint(event),
      submenu: projectPickerMenuAimRect(submenu),
      side: projectPickerSubpanelSide(anchorRect, submenu),
      ...SUBMENU_AIM_TOLERANCES,
    });
  }

  function handleRowPointer(event: PointerEvent, view: ProjectView): void {
    if (event.pointerType === "touch" || !(event.currentTarget instanceof HTMLElement)) return;
    const anchor = event.currentTarget;
    if (panel.kind === "elements" && panel.viewId === view.id) hoverDelay.cancel();
    else if (pointerAimsAtElements(event)) hoverDelay.schedule(() => showElements(view, anchor));
    else showElements(view, anchor);
  }

  function handleElementsBoundaryLeave(event: PointerEvent): void {
    if (panel.kind !== "elements") return;
    const next = event.relatedTarget;
    if (next instanceof Node && (panel.anchor.contains(next) || elementsContain(next))) return;
    hoverDelay.schedule(() => closeElements());
  }

  function openInNewTab(view: ProjectView, intent: OpenInNewTabIntent): void {
    if (!intent.background) onClose();
    tabs.openLocation({
      kind: "projects",
      projectId: view.projectId,
      item: { type: "project-view", id: view.id },
    }, intent);
  }

  function selectView(view: ProjectView): void {
    onClose();
    onSelectView(view);
  }

  /** Shows the view a page or channel was picked for; the open view already shows the pick. */
  function handleElementPick(view: ProjectView): void {
    if (view.id === projects.activeViewId) onClose();
    else selectView(view);
  }

  /** Opens the view, a new tab when the gesture asks for one, or the side panel when its arrow is pressed. */
  function handleRowClick(event: MouseEvent, view: ProjectView): void {
    const intent = tabs.canOpenTabs ? openInNewTabIntent(event) : null;
    if (intent) {
      event.preventDefault();
      openInNewTab(view, intent);
      return;
    }
    if (event.type !== "click") return;
    const onArrow = event.target instanceof Element && event.target.closest("[data-project-view-arrow]") !== null;
    if (onArrow && event.currentTarget instanceof HTMLElement) showElements(view, event.currentTarget);
    else selectView(view);
  }

  function handleRowKeydown(event: KeyboardEvent, view: ProjectView): void {
    if (event.key !== "ArrowRight" || !(event.currentTarget instanceof HTMLElement)) return;
    event.preventDefault();
    showElements(view, event.currentTarget, true);
  }

  function openCreator(): void {
    const first = addOptions.find((option) => option.available);
    if (!structureEditable || !first || panel.kind === "create") return;
    hoverDelay.cancel();
    nameDraft = "";
    panel = { kind: "create", viewType: first.viewType, phase: "editing" };
  }

  function toggleTypeMenu(): void {
    if (panel.kind !== "create" || panel.phase === "saving") return;
    const opening = panel.phase !== "choosing-type";
    panel = { ...panel, phase: opening ? "choosing-type" : "editing" };
    if (opening) void tick().then(() => focusMenuItem(typeMenuElement, 0));
  }

  function closeTypeMenu(): void {
    if (panel.kind === "create" && panel.phase === "choosing-type") panel = { ...panel, phase: "editing" };
  }

  function chooseType(viewType: ProjectViewType): void {
    panel = { kind: "create", viewType, phase: "editing" };
    rootElement?.querySelector<HTMLInputElement>("[data-project-view-creator] input")?.focus();
  }

  /** Adds the view, named after its type while the name is blank, then opens it unless the panel closed meanwhile. */
  async function createView(): Promise<void> {
    if (panel.kind !== "create" || panel.phase === "saving" || !structureEditable) return;
    const saving: PanelState = { kind: "create", viewType: panel.viewType, phase: "saving" };
    panel = saving;
    try {
      const viewId = await projects.addView(projectId, saving.viewType, nameDraft.trim() || null);
      if (panel !== saving) return;
      const view = projects.viewsForProject(projectId).find((entry) => entry.id === viewId);
      if (view) selectView(view);
      else panel = LIST;
    } catch (error: unknown) {
      console.error("Failed to add a project view from the breadcrumb", error);
      if (panel === saving) panel = { ...saving, phase: "failed" };
    }
  }

  function menuItems(menu: HTMLElement | null): HTMLElement[] {
    return [...(menu?.querySelectorAll<HTMLElement>("[role='menuitem']:not([aria-disabled])") ?? [])];
  }

  function focusMenuItem(menu: HTMLElement | null, index: number): void {
    menuItems(menu)[index]?.focus();
  }

  function handleMenuKeydown(event: KeyboardEvent, menu: HTMLElement | null, close: () => void): void {
    if (event.key === "Escape" || event.key === "ArrowLeft") {
      event.preventDefault();
      event.stopPropagation();
      close();
      return;
    }
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    event.preventDefault();
    const items = menuItems(menu);
    if (items.length === 0) return;
    const current = items.findIndex((item) => item === document.activeElement);
    const step = event.key === "ArrowDown" ? 1 : -1;
    focusMenuItem(menu, (current + step + items.length) % items.length);
  }

  /** The new item shortcut adds a view; it and Escape stay inside the panel, so the view behind does not also act. */
  function handlePanelKeydown(event: KeyboardEvent): void {
    if (isNewItemShortcut(event)) {
      event.preventDefault();
      event.stopPropagation();
      openCreator();
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      if (panel.kind === "list") onClose();
      else if (panel.kind === "elements") closeElements(true);
      else panel = LIST;
    }
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  bind:this={rootElement}
  class="surface-floating flex min-h-0 w-full flex-col overflow-hidden"
  style={`max-height: ${maxHeight}px`}
  data-floating-root
  data-app-shortcuts="ignore"
  data-project-view-panel
  onkeydown={handlePanelKeydown}
>
  <nav
    class="hide-scrollbar surface-floating-body min-h-0 flex-1 overflow-y-auto"
    aria-label={t("projects.toolbar.views")}
    use:scrollEdgeFadeAction
    onscroll={() => closeElements()}
  >
    {#each views as view, index (view.id)}
      {@const Icon = PROJECT_VIEW_TYPE_ICONS[view.viewType]}
      {@const current = view.id === projects.activeViewId}
      {@const hasElements = isProjectContentViewType(view.viewType)}
      <button
        type="button"
        class="menu-item"
        aria-current={current ? "page" : undefined}
        aria-haspopup={hasElements ? "dialog" : undefined}
        aria-expanded={hasElements ? panel.kind === "elements" && panel.viewId === view.id : undefined}
        aria-keyshortcuts={index < SHORTCUT_VIEW_COUNT ? `Control+${index + 1} Meta+${index + 1}` : undefined}
        data-project-view-id={view.id}
        data-project-place={view.viewType}
        onpointerenter={(event) => handleRowPointer(event, view)}
        onpointermove={(event) => handleRowPointer(event, view)}
        onpointerleave={handleElementsBoundaryLeave}
        onmousedown={preventMiddleClickAutoscroll}
        onclick={(event) => handleRowClick(event, view)}
        onauxclick={(event) => handleRowClick(event, view)}
        onkeydown={(event) => handleRowKeydown(event, view)}
      >
        <StarredIconBadge starred={projects.isViewStarred(view.id)}><Icon size={16} strokeWidth={1.6} /></StarredIconBadge>
        <span class="min-w-0 flex-1 truncate">{projectViewLabel(t, view)}</span>
        {#if current}<Check class="size-3.5 shrink-0" aria-hidden="true" />{/if}
        {#if index < SHORTCUT_VIEW_COUNT}
          <span class="shrink-0 text-panel-detail text-muted-foreground tabular-nums" aria-hidden="true" data-project-view-shortcut>{formatShortcut(`${SHORTCUT_MODIFIER_TOKEN} + ${index + 1}`)}</span>
        {/if}
        <!-- Every row keeps the arrow's width, so the shortcuts line up. -->
        <span class="-my-1 -me-2 flex shrink-0 self-stretch items-center pe-2" data-project-view-arrow-slot>
          {#if hasElements}
            <span class="flex self-stretch items-center" data-project-view-arrow>
              <ChevronRight size={13} strokeWidth={1.6} class="text-popover-foreground/60" aria-hidden="true" />
            </span>
          {:else}
            <span class="w-[13px]" aria-hidden="true"></span>
          {/if}
        </span>
      </button>
    {:else}
      <div class="px-2 py-1.5 text-muted-foreground">{t("projects.sidebar.noViews")}</div>
    {/each}
  </nav>
  <div class="relative shrink-0 p-1.5">
    <div class="pointer-events-none absolute left-1.5 right-1.5 top-0 border-t border-border/70"></div>
    {#if panel.kind === "create"}
      {@const TypeIcon = PROJECT_VIEW_TYPE_ICONS[panel.viewType]}
      {@const typeLabel = projectViewTypeLabel(t, panel.viewType)}
      <div data-project-view-creator>
        <ProjectNameDraftForm
          bind:name={nameDraft}
          placeholder={typeLabel}
          error={panel.phase === "failed" ? t("projects.sidebar.addViewFailed") : null}
          onSubmit={() => void createView()}
          onCancel={() => { panel = LIST; }}
        >
          {#snippet leading()}
            <button
              bind:this={typeButton}
              type="button"
              class="flex size-(--panel-row-height) shrink-0 items-center justify-center rounded-floating-item text-popover-foreground hover:bg-accent aria-expanded:bg-accent"
              aria-label={t("projects.sidebar.viewType", typeLabel)}
              title={t("projects.sidebar.viewType", typeLabel)}
              aria-haspopup="menu"
              aria-expanded={panel.kind === "create" && panel.phase === "choosing-type"}
              data-project-view-type-button
              onclick={toggleTypeMenu}
            >
              <TypeIcon size={16} strokeWidth={1.6} />
            </button>
          {/snippet}
        </ProjectNameDraftForm>
      </div>
    {:else}
      <button
        type="button"
        class="menu-item justify-center"
        aria-disabled={structureEditable ? undefined : "true"}
        data-app-tooltip={managersOnlyReason}
        data-project-add-view-button
        onclick={openCreator}
      >
        <Plus size={13} strokeWidth={1.6} />
        <span class="truncate">{t("projects.sidebar.addView")}</span>
      </button>
    {/if}
  </div>
</div>

{#if panel.kind === "create" && panel.phase === "choosing-type"}
  <div
    bind:this={typeMenuElement}
    use:anchoredPopover={{ anchor: typeButton ?? undefined, onOutside: closeTypeMenu }}
    class="surface-floating fixed z-90 flex w-floating-sm flex-col overflow-hidden"
    role="menu"
    tabindex="-1"
    aria-label={t("projects.sidebar.viewType", projectViewTypeLabel(t, panel.viewType))}
    data-app-floating-surface
    data-project-view-type-menu
    onkeydown={(event) => handleMenuKeydown(event, typeMenuElement, () => {
      closeTypeMenu();
      typeButton?.focus();
    })}
  >
    <div class="surface-floating-body flex min-h-0 flex-1 flex-col overflow-y-auto overflow-x-hidden" use:scrollEdgeFadeAction>
      {#each addOptions as option (option.viewType)}
        {@const Icon = PROJECT_VIEW_TYPE_ICONS[option.viewType]}
        <button
          type="button"
          role="menuitem"
          class="menu-item"
          aria-disabled={option.available ? undefined : "true"}
          data-app-tooltip={option.available ? undefined : t("projects.sidebar.viewAlreadyAdded")}
          data-project-add-view={option.viewType}
          onclick={() => {
            if (option.available) chooseType(option.viewType);
          }}
        >
          <Icon />
          <span class="min-w-0 flex-1 truncate">{projectViewTypeLabel(t, option.viewType)}</span>
          {#if option.viewType === panel.viewType}<Check class="size-3.5 shrink-0" aria-hidden="true" />{/if}
        </button>
      {/each}
    </div>
  </div>
{:else if elementsView && panel.kind === "elements" && rootElement}
  {@const view = elementsView}
  {#key view.id}
    <ProjectViewElementsPanel
      bind:rootElement={elementsElement}
      {view}
      anchor={panel.anchor}
      sourcePanel={rootElement}
      onPick={handleElementPick}
      {onClose}
      onBack={() => closeElements(true)}
      {onCreateChannel}
      onPointerEnter={hoverDelay.cancel}
      onPointerLeave={handleElementsBoundaryLeave}
    />
  {/key}
{/if}
