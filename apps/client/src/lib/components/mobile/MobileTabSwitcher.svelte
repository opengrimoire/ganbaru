<script lang="ts">
  import Check from "@lucide/svelte/icons/check";
  import EllipsisVertical from "@lucide/svelte/icons/ellipsis-vertical";
  import Group from "@lucide/svelte/icons/group";
  import Plus from "@lucide/svelte/icons/plus";
  import X from "@lucide/svelte/icons/x";
  import type { EventColor } from "$lib/calendar/types";
  import { getEventColor } from "$lib/calendar/utils";
  import WorkspaceTabIcon from "$lib/components/workspace-tabs/WorkspaceTabIcon.svelte";
  import BottomSheet from "$lib/components/ui/BottomSheet.svelte";
  import SearchField from "$lib/components/ui/SearchField.svelte";
  import { formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { TabGridDrag } from "$lib/mobile/tab-grid-drag.svelte";
  import { tabGridCards, tabGridPlacement, type TabGridCard, type TabGridDrop } from "$lib/mobile/tab-grid";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import type { WorkspaceTabs } from "$lib/stores/workspace-tabs.svelte";
  import { cn } from "$lib/utils";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";
  import { touchHoldScrollGuard } from "$lib/utils/touch-hold";
  import { WORKSPACE_TAB_GROUP_COLORS, type WorkspaceTab, type WorkspaceTabGroup } from "$lib/workspace-tabs/model";
  import { workspaceTabFullLabel, workspaceTabGroupColorLabel } from "$lib/workspace-tabs/presentation";

  /**
   * Every open tab on the phone as a grid of cards, as a phone browser's tab switcher shows them. Tapping a card opens
   * its tab, holding one lifts it to reorder, and groups show as one card that opens the group's own grid. A filter
   * narrows the tabs by name, a segment lists the groups, and select mode groups or closes several tabs at once.
   */
  let {
    tabs,
    onOpenHelp,
    onClose,
  }: {
    tabs: WorkspaceTabs;
    /** Temporary entry to replay the onboarding tour during development. */
    onOpenHelp: () => void;
    onClose: () => void;
  } = $props();

  type GroupDialog =
    | { kind: "create"; ids: string[]; title: string; color: EventColor }
    | { kind: "edit"; groupId: string };

  const localization = getLocalization();
  const { t } = localization;
  const theme = getTheme();
  const mobileBackStack = getMobileBackStack();
  const iconButtonClass = "grid size-10 shrink-0 place-items-center rounded-full text-muted-foreground transition-colors active:bg-accent/70 disabled:opacity-40";

  let segment = $state<"tabs" | "groups">("tabs");
  let query = $state("");
  let selecting = $state(false);
  let selected = $state<string[]>([]);
  let menuOpen = $state(false);
  let openGroupId = $state<string | null>(null);
  let groupActionsId = $state<string | null>(null);
  let dialog = $state<GroupDialog | null>(null);

  const groupsById = $derived(new Map(tabs.groups.map((group) => [group.id, group])));
  const cards = $derived(tabGridCards(tabs.tabs, tabs.groups));
  const filtering = $derived(query.trim().length > 0);
  const filtered = $derived.by(() => {
    const needle = query.trim().toLocaleLowerCase(localization.locale);
    return tabs.tabs.filter((tab) => workspaceTabFullLabel(tab, t).toLocaleLowerCase(localization.locale).includes(needle));
  });
  const openGroup = $derived(openGroupId ? groupsById.get(openGroupId) ?? null : null);
  const openGroupCards = $derived(openGroup ? tabGridCards(tabs.tabs.filter((tab) => tab.groupId === openGroup.id), []) : []);
  const actionsGroup = $derived(groupActionsId ? groupsById.get(groupActionsId) ?? null : null);
  const dialogGroup = $derived(dialog?.kind === "edit" ? groupsById.get(dialog.groupId) ?? null : null);

  const gridDrag = new TabGridDrag({
    canStart: () => segment === "tabs" && !filtering && !selecting,
    onDrop: (id, drop) => applyDrop(cards, id, drop),
  });
  const groupDrag = new TabGridDrag({
    canStart: () => !selecting,
    onDrop: (id, drop) => applyDrop(openGroupCards, id, drop),
  });

  $effect(() => mobileBackStack.activate({ handle: onClose }));
  $effect(() => {
    if (!selecting) return;
    return mobileBackStack.activate({ handle: stopSelecting });
  });
  $effect(() => {
    if (!menuOpen) return;
    return mobileBackStack.activate({ handle: () => { menuOpen = false; } });
  });
  $effect(() => {
    if (!dialog) return;
    return mobileBackStack.activate({ handle: closeDialog });
  });
  $effect(() => () => {
    gridDrag.cancel();
    groupDrag.cancel();
  });

  // A group that empties, by closing or ungrouping its tabs, closes its sheets.
  $effect(() => {
    if (openGroupId && !openGroup) openGroupId = null;
    if (groupActionsId && !actionsGroup) groupActionsId = null;
    if (dialog?.kind === "edit" && !dialogGroup) dialog = null;
  });

  // Closed tabs leave the selection.
  $effect(() => {
    const open = new Set(tabs.tabs.map((tab) => tab.id));
    if (selected.some((id) => !open.has(id))) selected = selected.filter((id) => open.has(id));
  });

  function applyDrop(source: readonly TabGridCard<WorkspaceTab>[], id: string, drop: TabGridDrop): void {
    const plan = tabGridPlacement(source, id, drop);
    if (plan) tabs.place(plan.ids, plan.place);
  }

  function groupTitle(group: WorkspaceTabGroup): string {
    return group.title || t("mobile.tabs.tabCount", tabs.groupTabIds(group.id).length);
  }

  function groupColor(color: EventColor): { bg: string; text: string } {
    const entry = getEventColor(color, theme.current);
    return { bg: entry.bg, text: entry.text };
  }

  function openTab(id: string): void {
    tabs.activate(id);
    onClose();
  }

  function newTab(): void {
    tabs.newTab("end");
    onClose();
  }

  function toggleSelected(ids: readonly string[]): void {
    const all = ids.every((id) => selected.includes(id));
    selected = all ? selected.filter((id) => !ids.includes(id)) : [...selected, ...ids.filter((id) => !selected.includes(id))];
  }

  function cardIds(card: TabGridCard<WorkspaceTab>): string[] {
    return card.type === "tab" ? [card.tab.id] : card.tabs.map((tab) => tab.id);
  }

  function startSelecting(): void {
    menuOpen = false;
    selected = [];
    selecting = true;
  }

  /** Starts picking the tabs of a new group, with the active tab already picked. */
  function startNewGroup(): void {
    menuOpen = false;
    segment = "tabs";
    selected = [tabs.activeTabId];
    selecting = true;
  }

  function stopSelecting(): void {
    selecting = false;
    selected = [];
  }

  function closeAll(): void {
    menuOpen = false;
    tabs.closeMany(tabs.tabs.map((tab) => tab.id));
  }

  function openHelp(): void {
    menuOpen = false;
    onOpenHelp();
  }

  function closeSelected(): void {
    const ids = [...selected];
    stopSelecting();
    tabs.closeMany(ids);
  }

  function groupSelected(): void {
    if (selected.length === 0) return;
    const color = WORKSPACE_TAB_GROUP_COLORS.find((candidate) => !tabs.groups.some((group) => group.color === candidate))
      ?? WORKSPACE_TAB_GROUP_COLORS[0];
    dialog = { kind: "create", ids: [...selected], title: "", color };
  }

  function closeDialog(): void {
    dialog = null;
  }

  function finishDialog(): void {
    const current = dialog;
    dialog = null;
    if (current?.kind !== "create") return;
    const groupId = tabs.createGroup(current.ids, current.title.trim(), current.color);
    stopSelecting();
    if (groupId) segment = "tabs";
  }

  function dialogTitle(): string {
    if (dialog?.kind === "create") return dialog.title;
    return dialogGroup?.title ?? "";
  }

  function dialogColor(): EventColor | null {
    if (dialog?.kind === "create") return dialog.color;
    return dialogGroup?.color ?? null;
  }

  function renameInDialog(title: string): void {
    if (dialog?.kind === "create") dialog = { ...dialog, title };
    else if (dialogGroup) tabs.editGroup(dialogGroup.id, { title });
  }

  function recolorInDialog(color: EventColor): void {
    if (dialog?.kind === "create") dialog = { ...dialog, color };
    else if (dialogGroup) tabs.editGroup(dialogGroup.id, { color });
  }

  function dialogPlaceholder(): string {
    const count = dialog?.kind === "create" ? dialog.ids.length : dialogGroup ? tabs.groupTabIds(dialogGroup.id).length : 0;
    return t("mobile.tabs.tabCount", count);
  }

  function editGroup(groupId: string): void {
    groupActionsId = null;
    dialog = { kind: "edit", groupId };
  }

  function ungroup(groupId: string): void {
    groupActionsId = null;
    tabs.ungroup(groupId);
  }

  function closeGroup(groupId: string): void {
    groupActionsId = null;
    tabs.closeGroup(groupId);
  }

  function dragStyle(drag: TabGridDrag, id: string): string | undefined {
    return drag.draggedId === id ? `translate:${drag.offsetX}px ${drag.offsetY}px` : undefined;
  }

  function dropSide(drag: TabGridDrag, id: string): "before" | "after" | null {
    return drag.drop?.targetId === id ? drag.drop.placement : null;
  }
</script>

{#snippet selectMark(ids: readonly string[])}
  {@const on = ids.length > 0 && ids.every((id) => selected.includes(id))}
  <span
    class={cn(
      "grid size-6 shrink-0 place-items-center rounded-full border-2",
      on ? "border-foreground bg-foreground text-background" : "border-muted-foreground/60",
    )}
    aria-hidden="true"
  >
    {#if on}<Check size={14} strokeWidth={3} />{/if}
  </span>
{/snippet}

{#snippet dropBar(side: "before" | "after" | null)}
  {#if side}
    <span
      class={cn("pointer-events-none absolute inset-y-2 w-1 rounded-full bg-foreground/70", side === "before" ? "-left-2" : "-right-2")}
      aria-hidden="true"
    ></span>
  {/if}
{/snippet}

{#snippet tabCard(tab: WorkspaceTab, drag: TabGridDrag | null)}
  {@const active = tab.id === tabs.activeTabId}
  {@const label = workspaceTabFullLabel(tab, t)}
  <li
    class={cn("relative", drag?.draggedId === tab.id && "z-10 scale-105 opacity-90")}
    style={drag ? dragStyle(drag, tab.id) : undefined}
    {@attach drag?.card(tab.id)}
    data-mobile-tab-card={tab.id}
  >
    {@render dropBar(drag ? dropSide(drag, tab.id) : null)}
    <div
      class={cn(
        "flex aspect-4/5 flex-col overflow-hidden rounded-2xl border border-border/70 bg-accent/35",
        active && !selecting && "border-foreground/70 bg-accent",
      )}
    >
      <div class="flex h-10 shrink-0 items-center gap-2 pl-3">
        <WorkspaceTabIcon {tab} size={15} strokeWidth={1.8} class="shrink-0" />
        <span class="min-w-0 flex-1 truncate text-xs font-medium">{label}</span>
        {#if selecting}
          <span class="pr-2">{@render selectMark([tab.id])}</span>
        {:else}
          <button
            type="button"
            class="relative z-10 grid size-10 shrink-0 place-items-center text-muted-foreground"
            aria-label={t("titleBar.tab.closeTab")}
            onclick={() => tabs.close(tab.id)}
            data-mobile-tab-close
          >
            <X size={16} strokeWidth={2} aria-hidden="true" />
          </button>
        {/if}
      </div>
      <div class="grid min-h-0 flex-1 place-items-center rounded-t-xl text-muted-foreground/45" style="background-color: var(--cal-bg);">
        <WorkspaceTabIcon {tab} size={44} strokeWidth={1.2} emojiScale={1.1} />
      </div>
    </div>
    <button
      type="button"
      class="absolute inset-x-0 top-10 bottom-0 rounded-b-2xl"
      aria-label={selecting ? t("mobile.tabs.selectTab", label) : label}
      aria-current={active ? "page" : undefined}
      aria-pressed={selecting ? selected.includes(tab.id) : undefined}
      onpointerdown={(event) => drag?.pointerDown(event, tab.id)}
      onclick={() => (selecting ? toggleSelected([tab.id]) : openTab(tab.id))}
    ></button>
  </li>
{/snippet}

{#snippet groupCard(card: Extract<TabGridCard<WorkspaceTab>, { type: "group" }>)}
  {@const color = groupColor(card.group.color)}
  {@const title = groupTitle(card.group)}
  {@const shown = card.tabs.slice(0, card.tabs.length > 4 ? 3 : 4)}
  <li
    class={cn("relative", gridDrag.draggedId === card.id && "z-10 scale-105 opacity-90")}
    style={dragStyle(gridDrag, card.id)}
    {@attach gridDrag.card(card.id)}
    data-mobile-group-card={card.group.id}
  >
    {@render dropBar(dropSide(gridDrag, card.id))}
    <div class="flex aspect-4/5 flex-col overflow-hidden rounded-2xl border border-border/70 bg-accent/35 p-1.5">
      <div class="grid min-h-0 flex-1 grid-cols-2 grid-rows-2 gap-1.5">
        {#each shown as tab (tab.id)}
          <div class="grid place-items-center rounded-lg text-muted-foreground/60" style="background-color: var(--cal-bg);">
            <WorkspaceTabIcon {tab} size={22} strokeWidth={1.4} />
          </div>
        {/each}
        {#if card.tabs.length > 4}
          <div class="grid place-items-center rounded-lg text-xs font-medium text-muted-foreground" style="background-color: var(--cal-bg);">
            +{formatNumber(localization.locale, card.tabs.length - 3)}
          </div>
        {/if}
      </div>
      <div class="flex h-9 shrink-0 items-center gap-2 pl-1.5">
        <span class="size-3 shrink-0 rounded-full" style:background-color={color.bg} aria-hidden="true"></span>
        <span class="min-w-0 flex-1 truncate text-xs font-medium">{title}</span>
        {#if selecting}
          <span class="pr-1">{@render selectMark(cardIds(card))}</span>
        {/if}
      </div>
    </div>
    <button
      type="button"
      class="absolute inset-0 rounded-2xl"
      aria-label={selecting ? t("mobile.tabs.selectTab", title) : t("mobile.tabs.openGroup", title)}
      aria-pressed={selecting ? cardIds(card).every((id) => selected.includes(id)) : undefined}
      onpointerdown={(event) => gridDrag.pointerDown(event, card.id)}
      onclick={() => (selecting ? toggleSelected(cardIds(card)) : (openGroupId = card.group.id))}
    ></button>
    {#if !selecting}
      <button
        type="button"
        class="absolute right-0 bottom-0 z-10 grid size-10 place-items-center text-muted-foreground"
        aria-label={t("mobile.tabs.groupActions", title)}
        onclick={() => { groupActionsId = card.group.id; }}
      >
        <EllipsisVertical size={16} strokeWidth={2} aria-hidden="true" />
      </button>
    {/if}
  </li>
{/snippet}

<div
  class="fixed inset-0 z-60 flex flex-col text-foreground"
  style="background-color: var(--cal-bg); padding: var(--safe-area-top) var(--safe-area-right) var(--safe-area-bottom) var(--safe-area-left);"
  role="dialog"
  aria-modal="true"
  aria-label={t("mobile.tabs.switcher")}
  data-mobile-tab-switcher
>
  <header class="relative flex h-(--mobile-topbar-h) shrink-0 items-center gap-1 px-1">
    {#if selecting}
      <button type="button" class={iconButtonClass} aria-label={t("common.close")} onclick={stopSelecting}>
        <X size={20} strokeWidth={1.8} aria-hidden="true" />
      </button>
      <span class="min-w-0 flex-1 truncate px-1 text-sm font-medium" aria-live="polite">
        {t("mobile.tabs.selectedCount", selected.length)}
      </span>
    {:else}
      <!-- System back leaves the switcher, so its first control adds a tab, or a group in the groups segment. -->
      {#if segment === "tabs"}
        <button type="button" class={iconButtonClass} disabled={!tabs.canAddTab} aria-label={t("titleBar.tab.newTab")} onclick={newTab} data-mobile-switcher-add>
          <Plus size={20} strokeWidth={1.8} aria-hidden="true" />
        </button>
      {:else}
        <button type="button" class={iconButtonClass} aria-label={t("mobile.tabs.newTabGroup")} onclick={startNewGroup} data-mobile-switcher-add>
          <Plus size={20} strokeWidth={1.8} aria-hidden="true" />
        </button>
      {/if}
      <div class="flex min-w-0 flex-1 justify-center">
        <div class="flex h-9 items-center rounded-full bg-accent/55 p-0.5" role="tablist">
          <button
            type="button"
            role="tab"
            aria-selected={segment === "tabs"}
            aria-label={t("mobile.tabs.tabsSegment", tabs.tabs.length)}
            class={cn("flex h-8 w-14 items-center justify-center rounded-full", segment === "tabs" ? "bg-background text-foreground" : "text-muted-foreground")}
            onclick={() => { segment = "tabs"; }}
          >
            <span class="grid size-5 place-items-center rounded-sm border-2 border-current text-[0.625rem] leading-none font-semibold tabular-nums">
              {formatNumber(localization.locale, tabs.tabs.length)}
            </span>
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={segment === "groups"}
            aria-label={t("mobile.tabs.groupsSegment")}
            class={cn("flex h-8 w-14 items-center justify-center rounded-full", segment === "groups" ? "bg-background text-foreground" : "text-muted-foreground")}
            onclick={() => { segment = "groups"; }}
          >
            <Group size={18} strokeWidth={1.8} aria-hidden="true" />
          </button>
        </div>
      </div>
      <button
        type="button"
        class={cn(iconButtonClass, menuOpen && "bg-accent/70 text-foreground")}
        aria-label={t("mobile.tabs.moreActions")}
        aria-haspopup="menu"
        aria-expanded={menuOpen}
        onclick={() => { menuOpen = !menuOpen; }}
      >
        <EllipsisVertical size={20} strokeWidth={1.8} aria-hidden="true" />
      </button>
      {#if menuOpen}
        <button type="button" class="fixed inset-0 z-40 bg-transparent" aria-label={t("common.close")} onclick={() => { menuOpen = false; }}></button>
        <div role="menu" class="surface-floating absolute top-full right-1 z-50 w-floating-sm max-w-[calc(100vw-1rem)]">
          <div class="surface-floating-body">
            <button type="button" role="menuitem" class="menu-item" onclick={startNewGroup}>
              <span class="min-w-0 flex-1 truncate">{t("mobile.tabs.newTabGroup")}</span>
            </button>
            <button type="button" role="menuitem" class="menu-item" onclick={startSelecting}>
              <span class="min-w-0 flex-1 truncate">{t("mobile.tabs.selectTabs")}</span>
            </button>
            <button type="button" role="menuitem" class="menu-item" onclick={closeAll}>
              <span class="min-w-0 flex-1 truncate">{t("mobile.tabs.closeAllTabs")}</span>
            </button>
            <div role="separator" class="menu-separator"></div>
            <!-- Temporary entry to replay the onboarding tour during development. -->
            <button type="button" role="menuitem" class="menu-item" onclick={openHelp}>
              <span class="min-w-0 flex-1 truncate">{t("titleBar.help")}</span>
            </button>
          </div>
        </div>
      {/if}
    {/if}
  </header>

  {#if segment === "tabs"}
    <div class="shrink-0 px-3 pb-2">
      <SearchField bind:value={query} label={t("mobile.tabs.searchTabs")} clearLabel={t("mobile.tabs.clearSearch")} inline focusOnMount={false} />
    </div>
    <div class="min-h-0 flex-1 overflow-x-hidden overflow-y-auto px-3 pb-3" use:scrollEdgeFadeAction {@attach touchHoldScrollGuard}>
      {#if filtering}
        {#if filtered.length === 0}
          <p class="py-10 text-center text-sm text-muted-foreground">{t("mobile.tabs.noMatches")}</p>
        {:else}
          <ul class="grid grid-cols-2 gap-3">
            {#each filtered as tab (tab.id)}
              {@render tabCard(tab, null)}
            {/each}
          </ul>
        {/if}
      {:else}
        <ul class="grid grid-cols-2 gap-3" aria-label={t("mobile.tabs.reorderHint")}>
          {#each cards as card (card.id)}
            {#if card.type === "tab"}
              {@render tabCard(card.tab, gridDrag)}
            {:else}
              {@render groupCard(card)}
            {/if}
          {/each}
        </ul>
      {/if}
    </div>
  {:else}
    <div class="min-h-0 flex-1 overflow-y-auto px-2 pb-3" use:scrollEdgeFadeAction>
      {#if tabs.groups.length === 0}
        <div class="flex flex-col items-center gap-1 px-6 py-16 text-center">
          <p class="text-base font-medium">{t("mobile.tabs.groupsEmptyTitle")}</p>
          <p class="text-sm text-muted-foreground">{t("mobile.tabs.groupsEmptyBody")}</p>
        </div>
      {:else}
        <ul class="flex flex-col gap-0.5">
          {#each tabs.groups as group (group.id)}
            {@const title = groupTitle(group)}
            <li class="flex min-h-14 items-center rounded-xl active:bg-accent/70">
              <button
                type="button"
                class="flex min-h-14 min-w-0 flex-1 items-center gap-3 px-3 text-left"
                aria-label={t("mobile.tabs.openGroup", title)}
                onclick={() => { openGroupId = group.id; }}
              >
                <span class="size-3.5 shrink-0 rounded-full" style:background-color={groupColor(group.color).bg} aria-hidden="true"></span>
                <span class="min-w-0 flex-1">
                  <span class="block truncate text-sm font-medium">{title}</span>
                  <span class="block truncate text-xs text-muted-foreground">
                    {t("mobile.tabs.tabCount", tabs.groupTabIds(group.id).length)}
                  </span>
                </span>
              </button>
              <button
                type="button"
                class={iconButtonClass}
                aria-label={t("mobile.tabs.groupActions", title)}
                onclick={() => { groupActionsId = group.id; }}
              >
                <EllipsisVertical size={18} strokeWidth={1.8} aria-hidden="true" />
              </button>
            </li>
          {/each}
        </ul>
      {/if}
    </div>
  {/if}

  {#if selecting}
    <div class="flex h-14 shrink-0 items-center justify-around border-t border-border/70 px-3">
      <button type="button" class="menu-item w-auto justify-center px-6" disabled={selected.length === 0} onclick={groupSelected}>
        {t("mobile.tabs.groupSelected")}
      </button>
      <button type="button" class="menu-item w-auto justify-center px-6" disabled={selected.length === 0} onclick={closeSelected}>
        {t("mobile.tabs.closeSelected")}
      </button>
    </div>
  {/if}
</div>

{#if openGroup}
  {@const title = groupTitle(openGroup)}
  <BottomSheet label={title} onClose={() => { openGroupId = null; groupDrag.cancel(); }}>
    <div class="flex min-h-0 flex-col">
      <div class="flex h-12 shrink-0 items-center gap-2 pr-1 pl-4">
        <span class="size-3.5 shrink-0 rounded-full" style:background-color={groupColor(openGroup.color).bg} aria-hidden="true"></span>
        <h2 class="min-w-0 flex-1 truncate text-base font-medium">{title}</h2>
        <button
          type="button"
          class={iconButtonClass}
          aria-label={t("mobile.tabs.groupActions", title)}
          onclick={() => { groupActionsId = openGroup.id; }}
        >
          <EllipsisVertical size={18} strokeWidth={1.8} aria-hidden="true" />
        </button>
      </div>
      <div class="min-h-0 overflow-y-auto px-3 pb-3" use:scrollEdgeFadeAction {@attach touchHoldScrollGuard}>
        <ul class="grid grid-cols-2 gap-3">
          {#each openGroupCards as card (card.id)}
            {#if card.type === "tab"}
              {@render tabCard(card.tab, groupDrag)}
            {/if}
          {/each}
        </ul>
      </div>
    </div>
  </BottomSheet>
{/if}

{#if actionsGroup}
  {@const groupId = actionsGroup.id}
  <BottomSheet label={t("mobile.tabs.groupActions", groupTitle(actionsGroup))} onClose={() => { groupActionsId = null; }}>
    <div class="surface-floating-body pb-2" role="menu">
      <button type="button" role="menuitem" class="menu-item" onclick={() => editGroup(groupId)}>
        <span class="min-w-0 flex-1 truncate">{t("mobile.tabs.rename")}</span>
      </button>
      <button type="button" role="menuitem" class="menu-item" onclick={() => editGroup(groupId)}>
        <span class="min-w-0 flex-1 truncate">{t("mobile.tabs.editGroupColor")}</span>
      </button>
      <button type="button" role="menuitem" class="menu-item" onclick={() => ungroup(groupId)}>
        <span class="min-w-0 flex-1 truncate">{t("titleBar.group.ungroup")}</span>
      </button>
      <button type="button" role="menuitem" class="menu-item" onclick={() => closeGroup(groupId)}>
        <span class="min-w-0 flex-1 truncate">{t("titleBar.group.closeGroup")}</span>
      </button>
    </div>
  </BottomSheet>
{/if}

{#if dialog}
  {@const currentColor = dialogColor()}
  <div class="fixed inset-0 z-70 flex items-center justify-center p-4">
    <button type="button" class="surface-backdrop absolute inset-0" aria-label={t("common.close")} onclick={closeDialog}></button>
    <div
      class="surface-dialog relative z-10 w-full max-w-sm"
      role="dialog"
      aria-modal="true"
      aria-label={dialog.kind === "create" ? t("mobile.tabs.newTabGroup") : t("mobile.tabs.editGroupName")}
    >
      <form class="flex flex-col gap-4 px-5 py-5" onsubmit={(event) => { event.preventDefault(); finishDialog(); }}>
        <h2 class="text-base font-semibold">
          {dialog.kind === "create" ? t("mobile.tabs.newTabGroup") : t("mobile.tabs.editGroupName")}
        </h2>
        <input
          class="field w-full"
          type="text"
          value={dialogTitle()}
          placeholder={dialogPlaceholder()}
          aria-label={t("titleBar.group.name")}
          oninput={(event) => renameInDialog(event.currentTarget.value)}
        />
        <div class="flex flex-wrap gap-2" role="radiogroup" aria-label={t("titleBar.group.color")}>
          {#each WORKSPACE_TAB_GROUP_COLORS as color (color)}
            {@const entry = groupColor(color)}
            {@const on = color === currentColor}
            <button
              type="button"
              role="radio"
              aria-checked={on}
              aria-label={workspaceTabGroupColorLabel(color, t)}
              class="grid size-8 place-items-center rounded-full"
              style:background-color={entry.bg}
              style:color={entry.text}
              onclick={() => recolorInDialog(color)}
            >
              {#if on}<Check size={16} strokeWidth={2.5} aria-hidden="true" />{/if}
            </button>
          {/each}
        </div>
        <div class="flex justify-end">
          <button type="submit" class="menu-item w-auto px-4 font-medium">{t("common.done")}</button>
        </div>
      </form>
    </div>
  </div>
{/if}
