<script lang="ts">
  import { tick } from "svelte";
  import ArrowDown from "@lucide/svelte/icons/arrow-down";
  import ArrowUp from "@lucide/svelte/icons/arrow-up";
  import Check from "@lucide/svelte/icons/check";
  import ChevronDown from "@lucide/svelte/icons/chevron-down";
  import ChevronLeft from "@lucide/svelte/icons/chevron-left";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import Ellipsis from "@lucide/svelte/icons/ellipsis";
  import Pencil from "@lucide/svelte/icons/pencil";
  import Plus from "@lucide/svelte/icons/plus";
  import Star from "@lucide/svelte/icons/star";
  import Trash2 from "@lucide/svelte/icons/trash";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { PROJECT_CONTENT_VIEW_TYPES, type ProjectView, type ProjectViewType } from "$lib/projects/types";
  import { projectViewAddOptions, projectViewsFor } from "$lib/projects/views";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { cn } from "$lib/utils";
  import { anchoredPopover } from "$lib/utils/anchored-popover";
  import { portal } from "$lib/utils/portal";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";
  import ProjectViewRemoveDialog from "./ProjectViewRemoveDialog.svelte";
  import { PROJECT_VIEW_TYPE_ICONS, projectViewLabel, projectViewTypeLabel } from "./sidebar/project-view-presentation";
  import { createProjectViewActions } from "./view-actions.svelte";

  /**
   * Phone toolbar switcher for the selected project's views: it names the open view, and its menu lists the views and
   * ends with an Add view row that expands the view types in place, so a new view is created and opened from the same
   * menu. Each view's trailing button turns the menu into that view's actions, which rename, move, star, or remove it.
   */
  let {
    projectId,
    onSelectView,
  }: {
    projectId: string;
    /** Opens a view of the selected project. */
    onSelectView: (view: ProjectView) => void;
  } = $props();

  /** The menu is closed, lists the views with the view types expanded or not, or shows one view's actions. */
  type MenuState =
    | { page: "closed" }
    | { page: "list"; addOpen: boolean }
    | { page: "view"; viewId: string; renaming: boolean };

  const projects = useProjects();
  const mobileBackStack = getMobileBackStack();
  const { t } = getLocalization();
  const actions = createProjectViewActions(() => projectId, "phone toolbar");

  let menu = $state.raw<MenuState>({ page: "closed" });
  let nameDraft = $state("");
  let switcherButton = $state<HTMLButtonElement | null>(null);
  let menuElement = $state<HTMLDivElement | null>(null);
  let addGroup = $state<HTMLDivElement | null>(null);
  let renameInput = $state<HTMLInputElement | null>(null);

  const views = $derived(actions.views);
  const activeView = $derived(views.find((view) => view.id === projects.activeViewId) ?? null);
  const activeLabel = $derived(activeView ? actions.viewName(activeView) : t("projects.toolbar.views"));
  const ActiveIcon = $derived(activeView ? PROJECT_VIEW_TYPE_ICONS[activeView.viewType] : null);
  const menuOpen = $derived(menu.page !== "closed");
  const menuView = $derived.by(() => {
    const current = menu;
    return current.page === "view" ? views.find((view) => view.id === current.viewId) ?? null : null;
  });
  /**
   * Types a view can still be added for. Every view of the project counts, including content views this window hides, and
   * a content type the project already has is left out because touch has no tooltip to explain why it is unavailable.
   */
  const addableViewTypes = $derived(
    actions.structureEditable
      ? projectViewAddOptions(projectViewsFor(projects.views, projectId, PROJECT_CONTENT_VIEW_TYPES), projects.contentViewTypes)
        .filter((option) => option.available)
        .map((option) => option.viewType)
      : [],
  );

  $effect(() => {
    if (!menuOpen) return;
    return mobileBackStack.activate({ handle: goBack });
  });

  $effect(() => {
    if (menu.page === "view" && !menuView) menu = { page: "list", addOpen: false };
  });

  function closeMenu(): void {
    menu = { page: "closed" };
  }

  /** Returns from a view's actions to the list, or closes the list. */
  function goBack(): void {
    if (menu.page === "view") {
      menu = { page: "list", addOpen: false };
      focusFirstMenuItem();
    } else {
      closeMenu();
    }
  }

  function toggleMenu(): void {
    if (menuOpen) closeMenu();
    else menu = { page: "list", addOpen: false };
  }

  function focusFirstMenuItem(): void {
    void tick().then(() => menuElement?.querySelector<HTMLElement>("button:not([aria-disabled])")?.focus({ preventScroll: true }));
  }

  /** Expands or collapses the view types, keeping them in sight when the menu scrolls. */
  function toggleAdd(): void {
    if (menu.page !== "list") return;
    const addOpen = !menu.addOpen;
    menu = { page: "list", addOpen };
    if (!addOpen) return;
    void tick().then(() => addGroup?.scrollIntoView?.({ block: "nearest" }));
  }

  function selectView(view: ProjectView): void {
    closeMenu();
    if (view.id !== activeView?.id) onSelectView(view);
  }

  function showViewActions(view: ProjectView): void {
    menu = { page: "view", viewId: view.id, renaming: false };
    focusFirstMenuItem();
  }

  /** Adds a view of the chosen type with its type label as name, then opens it. */
  async function addView(viewType: ProjectViewType): Promise<void> {
    closeMenu();
    try {
      const viewId = await projects.addView(projectId, viewType);
      const view = projects.viewsForProject(projectId).find((entry) => entry.id === viewId);
      if (view) onSelectView(view);
    } catch (error: unknown) {
      console.error("Failed to add a project view from the phone toolbar", error);
    }
  }

  function beginRename(view: ProjectView): void {
    if (menu.page !== "view" || !actions.structureEditable) return;
    nameDraft = projectViewLabel(t, view);
    menu = { ...menu, renaming: true };
    void tick().then(() => {
      renameInput?.focus();
      renameInput?.select();
    });
  }

  function saveRename(view: ProjectView): void {
    if (menu.page !== "view" || !menu.renaming) return;
    menu = { ...menu, renaming: false };
    actions.rename(view, nameDraft);
  }

  function handleRenameKeydown(event: KeyboardEvent, view: ProjectView): void {
    if (event.key === "Enter") {
      event.preventDefault();
      saveRename(view);
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      if (menu.page === "view") menu = { ...menu, renaming: false };
    }
  }

  function removeView(view: ProjectView): void {
    closeMenu();
    actions.requestRemove(view);
  }

  function handleMenuKeydown(event: KeyboardEvent): void {
    if (event.key !== "Escape") return;
    event.stopPropagation();
    if (menu.page === "view") {
      goBack();
      return;
    }
    closeMenu();
    switcherButton?.focus();
  }
</script>

<button
  bind:this={switcherButton}
  type="button"
  class={cn(
    "mobile-chrome-button flex min-w-0 items-center justify-start gap-1.5 px-1.5 text-foreground transition-colors hover:bg-accent",
    menuOpen && "bg-accent",
  )}
  aria-label={activeLabel}
  title={activeLabel}
  aria-haspopup="menu"
  aria-expanded={menuOpen}
  data-project-mobile-view-switcher
  onclick={toggleMenu}
>
  {#if ActiveIcon}<ActiveIcon class="shrink-0" size={16} strokeWidth={1.75} aria-hidden="true" />{/if}
  <span class="min-w-0 truncate text-xs font-medium">{activeLabel}</span>
  <ChevronDown class="shrink-0" size={11} aria-hidden="true" />
</button>

{#if menu.page === "list"}
  <div
    bind:this={menuElement}
    use:portal
    use:anchoredPopover={{ anchor: switcherButton ?? undefined, onOutside: closeMenu }}
    class="surface-floating fixed z-90 flex w-floating-sm flex-col overflow-hidden"
    role="menu"
    tabindex="-1"
    aria-label={t("projects.toolbar.views")}
    data-app-floating-surface
    onkeydown={handleMenuKeydown}
  >
    <div class="surface-floating-body flex min-h-0 flex-1 flex-col overflow-y-auto overflow-x-hidden" use:scrollEdgeFadeAction>
      {#each views as view (view.id)}
        {@const Icon = PROJECT_VIEW_TYPE_ICONS[view.viewType]}
        {@const active = view.id === activeView?.id}
        {@const name = actions.viewName(view)}
        <div class="flex shrink-0 items-center">
          <button
            type="button"
            role="menuitemradio"
            aria-checked={active}
            class="menu-item min-w-0 flex-1"
            onclick={() => selectView(view)}
          >
            <Icon class="text-muted-foreground" />
            <span class="min-w-0 flex-1 truncate">{name}</span>
            {#if active}<Check class="size-3.5 shrink-0" aria-hidden="true" />{/if}
          </button>
          <button
            type="button"
            role="menuitem"
            class="flex aspect-square min-h-(--panel-row-height) shrink-0 items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-accent focus-visible:bg-accent focus-visible:outline-none"
            aria-label={t("projects.sidebar.viewActions", name)}
            data-project-mobile-view-actions={view.id}
            onclick={() => showViewActions(view)}
          >
            <Ellipsis size={16} aria-hidden="true" />
          </button>
        </div>
      {:else}
        <p class="px-2 py-1 text-panel-detail text-muted-foreground">{t("projects.sidebar.noViews")}</p>
      {/each}
      {#if addableViewTypes.length > 0}
        <div role="separator" class="menu-separator"></div>
        <button
          type="button"
          role="menuitem"
          class="menu-item"
          aria-expanded={menu.addOpen}
          data-project-mobile-add-view
          onclick={toggleAdd}
        >
          <Plus class="text-muted-foreground" />
          <span class="min-w-0 flex-1 truncate">{t("projects.sidebar.addView")}</span>
          {#if menu.addOpen}<ChevronDown aria-hidden="true" />{:else}<ChevronRight aria-hidden="true" />{/if}
        </button>
        {#if menu.addOpen}
          <div
            bind:this={addGroup}
            class="flex flex-col border-y border-border bg-muted/25 py-1"
            role="group"
            aria-label={t("projects.sidebar.addView")}
          >
            {#each addableViewTypes as viewType (viewType)}
              {@const Icon = PROJECT_VIEW_TYPE_ICONS[viewType]}
              <button
                type="button"
                role="menuitem"
                class="menu-item"
                data-project-add-view={viewType}
                onclick={() => void addView(viewType)}
              >
                <Icon class="text-muted-foreground" />
                <span class="min-w-0 flex-1 truncate">{projectViewTypeLabel(t, viewType)}</span>
              </button>
            {/each}
          </div>
        {/if}
      {/if}
    </div>
  </div>
{:else if menu.page === "view" && menuView}
  {@const view = menuView}
  {@const name = actions.viewName(view)}
  {@const starred = projects.isViewStarred(view.id)}
  {@const editable = actions.structureEditable}
  <div
    bind:this={menuElement}
    use:portal
    use:anchoredPopover={{ anchor: switcherButton ?? undefined, onOutside: closeMenu }}
    class="surface-floating fixed z-90 flex w-floating-sm flex-col overflow-hidden"
    role="menu"
    tabindex="-1"
    aria-label={t("projects.sidebar.viewActions", name)}
    data-app-floating-surface
    data-project-mobile-view-menu={view.id}
    onkeydown={handleMenuKeydown}
  >
    <div class="surface-floating-body flex min-h-0 flex-1 flex-col overflow-y-auto overflow-x-hidden" use:scrollEdgeFadeAction>
      <button type="button" role="menuitem" class="menu-item font-medium" aria-label={t("common.back")} onclick={goBack}>
        <ChevronLeft class="text-muted-foreground" />
        <span class="min-w-0 flex-1 truncate">{name}</span>
      </button>
      <div role="separator" class="menu-separator"></div>
      {#if editable}
        {#if menu.renaming}
          <input
            bind:this={renameInput}
            bind:value={nameDraft}
            class="field shrink-0 text-foreground"
            data-app-shortcuts="ignore"
            aria-label={t("projects.sidebar.viewName")}
            placeholder={projectViewTypeLabel(t, view.viewType)}
            onkeydown={(event) => handleRenameKeydown(event, view)}
            onblur={() => saveRename(view)}
          />
        {:else}
          <button type="button" role="menuitem" class="menu-item" onclick={() => beginRename(view)}>
            <Pencil />
            <span>{t("projects.sidebar.renameView")}</span>
          </button>
        {/if}
        <button
          type="button"
          role="menuitem"
          class="menu-item"
          aria-disabled={actions.canMove(view.id, -1) ? undefined : "true"}
          onclick={() => actions.move(view.id, -1)}
        >
          <ArrowUp />
          <span>{t("projects.toolbar.moveViewUp")}</span>
        </button>
        <button
          type="button"
          role="menuitem"
          class="menu-item"
          aria-disabled={actions.canMove(view.id, 1) ? undefined : "true"}
          onclick={() => actions.move(view.id, 1)}
        >
          <ArrowDown />
          <span>{t("projects.toolbar.moveViewDown")}</span>
        </button>
      {/if}
      <button type="button" role="menuitem" class="menu-item" onclick={() => actions.toggleStar(view.id)}>
        <Star class={starred ? "fill-current text-primary" : undefined} />
        <span>{starred ? t("common.removeFromFavorites") : t("common.addToFavorites")}</span>
      </button>
      {#if editable}
        <div role="separator" class="menu-separator"></div>
        <button type="button" role="menuitem" class="menu-item menu-item-destructive" onclick={() => removeView(view)}>
          <Trash2 />
          <span>{t("projects.sidebar.removeView")}</span>
        </button>
      {/if}
    </div>
  </div>
{/if}

{#if actions.removeCandidate}
  <ProjectViewRemoveDialog view={actions.removeCandidate} onConfirm={actions.confirmRemove} onCancel={actions.cancelRemove} />
{/if}
