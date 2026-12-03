<script lang="ts">
  import { tick } from "svelte";
  import AppWindow from "@lucide/svelte/icons/app-window";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import ArrowRight from "@lucide/svelte/icons/arrow-right";
  import Pencil from "@lucide/svelte/icons/pencil";
  import Plus from "@lucide/svelte/icons/plus";
  import Settings from "@lucide/svelte/icons/settings";
  import Star from "@lucide/svelte/icons/star";
  import Trash2 from "@lucide/svelte/icons/trash";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { shortcutModifierLabel } from "$lib/keyboard-shortcuts";
  import { PROJECT_HOSTED_VIEW_TYPES, type ProjectView, type ProjectViewType } from "$lib/projects/types";
  import { projectViewAddOptions, projectViewsFor } from "$lib/projects/views";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { getWorkspaceTabs } from "$lib/stores/workspace-tabs.svelte";
  import { cn } from "$lib/utils";
  import { anchoredPopover } from "$lib/utils/anchored-popover";
  import { portal } from "$lib/utils/portal";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";
  import { openInNewTabIntent, preventMiddleClickAutoscroll, type OpenInNewTabIntent } from "$lib/workspace-tabs/gestures";
  import { PROJECT_VIEW_TYPE_ICONS, projectViewLabel, projectViewTypeLabel } from "./sidebar/project-view-presentation";
  import ProjectViewRemoveDialog from "./ProjectViewRemoveDialog.svelte";
  import { createProjectViewActions } from "./view-actions.svelte";

  /**
   * The views of a project as text buttons in the workspace header, followed by the button that adds a view and the
   * project settings button. A view's context menu opens it in a new tab, renames, moves, stars, or removes it.
   */
  let {
    projectId,
    activeViewId,
    settingsOpen,
    onSelectView,
    onToggleSettings,
    settingsTrigger = $bindable(null),
  }: {
    projectId: string;
    /** The open view, which the strip marks as current. */
    activeViewId: string | null;
    /** Whether the project settings panel is open, which marks its button. */
    settingsOpen: boolean;
    onSelectView: (view: ProjectView) => void;
    onToggleSettings: () => void;
    /** The project settings button, which the settings panel opens beside. */
    settingsTrigger?: HTMLButtonElement | null;
  } = $props();

  /** At most one strip menu is open: the add menu, or the context menu of one view. */
  type StripMenu = { kind: "closed" } | { kind: "add" } | { kind: "view"; viewId: string; anchor: HTMLElement };

  const projects = useProjects();
  const tabs = getWorkspaceTabs();
  const { t } = getLocalization();
  const modifierLabel = shortcutModifierLabel();

  let menu = $state.raw<StripMenu>({ kind: "closed" });
  /** The view whose name is being edited in place, if any. */
  let renamingViewId = $state<string | null>(null);
  let nameDraft = $state("");
  let addButton = $state<HTMLButtonElement | null>(null);
  let menuElement = $state<HTMLDivElement | null>(null);
  let renameInput = $state<HTMLInputElement | null>(null);

  const actions = createProjectViewActions(() => projectId, "header");
  const views = $derived(actions.views);
  /** Every view of the project, including hosted views this window hides, so a hosted view already present stays unavailable. */
  const allProjectViews = $derived(projectViewsFor(projects.views, projectId, PROJECT_HOSTED_VIEW_TYPES));
  const addOptions = $derived(projectViewAddOptions(allProjectViews, projects.hostableViewTypes));
  const structureEditable = $derived(actions.structureEditable);
  const managersOnlyReason = $derived(structureEditable ? undefined : t("projects.access.managersOnly"));
  const menuView = $derived.by(() => {
    const current = menu;
    return current.kind === "view" ? views.find((view) => view.id === current.viewId) ?? null : null;
  });
  const canOpenTabs = $derived(tabs.canOpenTabs);

  $effect(() => {
    if (menu.kind === "view" && !menuView) menu = { kind: "closed" };
  });

  function viewName(view: ProjectView): string {
    return actions.viewName(view);
  }

  /** Names a view with the Ctrl and digit shortcut that opens it. */
  function viewTooltip(view: ProjectView, index: number): string | undefined {
    if (index >= 9) return undefined;
    return t("projects.sidebar.placeWithShortcut", viewName(view), `${modifierLabel}+${index + 1}`);
  }

  function closeMenu(): void {
    menu = { kind: "closed" };
  }

  function focusFirstMenuItem(): void {
    void tick().then(() => menuElement?.querySelector<HTMLButtonElement>("button:not([aria-disabled])")?.focus());
  }

  function toggleAddMenu(): void {
    if (menu.kind === "add") {
      closeMenu();
      return;
    }
    menu = { kind: "add" };
    focusFirstMenuItem();
  }

  function openViewMenu(event: MouseEvent, view: ProjectView): void {
    event.preventDefault();
    if (!(event.currentTarget instanceof HTMLElement)) return;
    menu = { kind: "view", viewId: view.id, anchor: event.currentTarget };
    focusFirstMenuItem();
  }

  function runMenuAction(action: () => void): void {
    closeMenu();
    action();
  }

  function openViewInNewTab(view: ProjectView, intent: OpenInNewTabIntent): void {
    tabs.openLocation("item", {
      kind: "projects",
      projectId: view.projectId,
      item: { type: "project-view", id: view.id },
    }, intent);
  }

  /** Routes a click to a new tab when the gesture asks for one, else opens the view. */
  function handleViewClick(event: MouseEvent, view: ProjectView): void {
    const intent = canOpenTabs ? openInNewTabIntent(event) : null;
    if (intent) {
      event.preventDefault();
      openViewInNewTab(view, intent);
      return;
    }
    if (event.type === "click") onSelectView(view);
  }

  /** Adds a view of the chosen type with its type label as name, then opens it. */
  async function addView(viewType: ProjectViewType): Promise<void> {
    closeMenu();
    try {
      const viewId = await projects.addView(projectId, viewType);
      const view = projects.viewsForProject(projectId).find((entry) => entry.id === viewId);
      if (view) onSelectView(view);
    } catch (error: unknown) {
      console.error("Failed to add a project view from the header", error);
    }
  }

  function beginRename(view: ProjectView): void {
    if (!structureEditable) return;
    closeMenu();
    nameDraft = projectViewLabel(t, view);
    renamingViewId = view.id;
    void tick().then(() => {
      renameInput?.focus();
      renameInput?.select();
    });
  }

  function saveRename(view: ProjectView): void {
    if (renamingViewId !== view.id) return;
    renamingViewId = null;
    actions.rename(view, nameDraft);
  }

  function handleRenameKeydown(event: KeyboardEvent, view: ProjectView): void {
    if (event.key === "Enter") {
      event.preventDefault();
      saveRename(view);
    } else if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      renamingViewId = null;
    }
  }

  function handleMenuKeydown(event: KeyboardEvent): void {
    if (event.key !== "Escape") return;
    event.stopPropagation();
    const anchor = menu.kind === "view" ? menu.anchor : addButton;
    closeMenu();
    anchor?.focus();
  }
</script>

<div class="flex min-w-0 items-center gap-0.5" data-project-view-strip>
  <nav
    class="hide-scrollbar flex min-w-0 items-center gap-0.5 overflow-x-auto"
    aria-label={t("projects.toolbar.views")}
  >
    {#each views as view, index (view.id)}
      {#if renamingViewId === view.id}
        <input
          bind:this={renameInput}
          bind:value={nameDraft}
          class="h-6 w-28 shrink-0 rounded-md bg-accent px-2 text-xs font-medium text-foreground caret-primary outline-none placeholder:text-muted-foreground"
          data-app-shortcuts="ignore"
          aria-label={t("projects.sidebar.viewName")}
          placeholder={projectViewTypeLabel(t, view.viewType)}
          onkeydown={(event) => handleRenameKeydown(event, view)}
          onblur={() => saveRename(view)}
        />
      {:else}
        <button
          type="button"
          class={cn(
            "flex h-6 max-w-40 shrink-0 items-center rounded-md px-2 text-xs font-medium transition-colors hover:bg-accent",
            view.id === activeViewId ? "text-foreground" : "text-muted-foreground",
            menu.kind === "view" && menu.viewId === view.id && "bg-accent",
          )}
          aria-current={view.id === activeViewId ? "page" : undefined}
          aria-haspopup="menu"
          data-app-tooltip={viewTooltip(view, index)}
          data-project-view-id={view.id}
          data-project-place={view.viewType}
          onmousedown={preventMiddleClickAutoscroll}
          onclick={(event) => handleViewClick(event, view)}
          onauxclick={(event) => handleViewClick(event, view)}
          oncontextmenu={(event) => openViewMenu(event, view)}
        >
          <span class="truncate">{viewName(view)}</span>
        </button>
      {/if}
    {/each}
  </nav>
  <button
    bind:this={addButton}
    type="button"
    class={cn(
      "flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-foreground transition-colors hover:bg-accent",
      menu.kind === "add" && "bg-accent",
    )}
    aria-label={t("projects.sidebar.addView")}
    data-app-tooltip={t("projects.sidebar.addView")}
    aria-haspopup="menu"
    aria-expanded={menu.kind === "add"}
    data-project-add-view-button
    onclick={toggleAddMenu}
  >
    <Plus size={14} strokeWidth={1.75} />
  </button>
  <button
    bind:this={settingsTrigger}
    type="button"
    class={cn(
      "flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-foreground transition-colors hover:bg-accent",
      settingsOpen && "bg-accent",
    )}
    aria-label={t("projects.header.projectSettings")}
    data-app-tooltip={t("projects.header.projectSettings")}
    aria-expanded={settingsOpen}
    data-project-toolbar-trigger="settings"
    onclick={onToggleSettings}
  >
    <Settings size={14} strokeWidth={1.75} />
  </button>
</div>

{#if menu.kind === "add"}
  <div
    bind:this={menuElement}
    use:portal
    use:anchoredPopover={{ anchor: addButton ?? undefined, onOutside: closeMenu }}
    class="surface-floating fixed z-90 flex w-floating-sm flex-col overflow-hidden"
    role="menu"
    tabindex="-1"
    aria-label={t("projects.sidebar.addView")}
    data-app-floating-surface
    onkeydown={handleMenuKeydown}
  >
    <div class="surface-floating-body flex min-h-0 flex-1 flex-col overflow-y-auto overflow-x-hidden" use:scrollEdgeFadeAction>
      {#each addOptions as option (option.viewType)}
        {@const Icon = PROJECT_VIEW_TYPE_ICONS[option.viewType]}
        <button
          type="button"
          role="menuitem"
          class="menu-item"
          aria-disabled={option.available && structureEditable ? undefined : "true"}
          data-app-tooltip={managersOnlyReason ?? (option.available ? undefined : t("projects.sidebar.viewAlreadyAdded"))}
          data-project-add-view={option.viewType}
          onclick={() => {
            if (option.available && structureEditable) void addView(option.viewType);
          }}
        >
          <Icon />
          <span>{projectViewTypeLabel(t, option.viewType)}</span>
        </button>
      {/each}
    </div>
  </div>
{:else if menu.kind === "view" && menuView}
  {@const view = menuView}
  {@const starred = projects.isViewStarred(view.id)}
  <div
    bind:this={menuElement}
    use:portal
    use:anchoredPopover={{ anchor: menu.anchor, onOutside: closeMenu }}
    class="surface-floating fixed z-90 flex w-floating-sm flex-col overflow-hidden"
    role="menu"
    tabindex="-1"
    aria-label={t("projects.sidebar.viewActions", viewName(view))}
    data-app-floating-surface
    data-project-view-menu={view.id}
    onkeydown={handleMenuKeydown}
  >
    <div class="surface-floating-body flex flex-col">
      {#if canOpenTabs}
        <button type="button" role="menuitem" class="menu-item" onclick={() => runMenuAction(() => openViewInNewTab(view, { background: false }))}>
          <AppWindow />
          <span>{t("titleBar.tab.openInNewTab")}</span>
        </button>
      {/if}
      {#if structureEditable}
        <button type="button" role="menuitem" class="menu-item" onclick={() => beginRename(view)}>
          <Pencil />
          <span>{t("projects.sidebar.renameView")}</span>
        </button>
        <button
          type="button"
          role="menuitem"
          class="menu-item"
          aria-disabled={actions.canMove(view.id, -1) ? undefined : "true"}
          onclick={() => {
            if (actions.canMove(view.id, -1)) runMenuAction(() => actions.move(view.id, -1));
          }}
        >
          <ArrowLeft />
          <span>{t("projects.toolbar.moveViewLeft")}</span>
        </button>
        <button
          type="button"
          role="menuitem"
          class="menu-item"
          aria-disabled={actions.canMove(view.id, 1) ? undefined : "true"}
          onclick={() => {
            if (actions.canMove(view.id, 1)) runMenuAction(() => actions.move(view.id, 1));
          }}
        >
          <ArrowRight />
          <span>{t("projects.toolbar.moveViewRight")}</span>
        </button>
      {/if}
      <button type="button" role="menuitem" class="menu-item" onclick={() => runMenuAction(() => actions.toggleStar(view.id))}>
        <Star class={starred ? "fill-current text-primary" : undefined} />
        <span>{starred ? t("common.removeFromFavorites") : t("common.addToFavorites")}</span>
      </button>
      {#if structureEditable}
        <div class="menu-separator" aria-hidden="true"></div>
        <button
          type="button"
          role="menuitem"
          class="menu-item menu-item-destructive"
          onclick={() => runMenuAction(() => actions.requestRemove(view))}
        >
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
