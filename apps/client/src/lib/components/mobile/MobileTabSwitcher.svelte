<script lang="ts">
  import Check from "@lucide/svelte/icons/check";
  import CircleCheck from "@lucide/svelte/icons/circle-check";
  import EllipsisVertical from "@lucide/svelte/icons/ellipsis-vertical";
  import Group from "@lucide/svelte/icons/group";
  import LayoutGrid from "@lucide/svelte/icons/layout-grid";
  import Pencil from "@lucide/svelte/icons/pencil";
  import Pipette from "@lucide/svelte/icons/pipette";
  import Plus from "@lucide/svelte/icons/plus";
  import SquareX from "@lucide/svelte/icons/square-x";
  import Ungroup from "@lucide/svelte/icons/ungroup";
  import X from "@lucide/svelte/icons/x";
  import { filterNames } from "$lib/api/navigation-search";
  import type { EventColor } from "$lib/calendar/types";
  import { getEventColor } from "$lib/calendar/utils";
  import WorkspaceTabIcon from "$lib/components/workspace-tabs/WorkspaceTabIcon.svelte";
  import BottomSheet from "$lib/components/ui/BottomSheet.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import SearchField from "$lib/components/ui/SearchField.svelte";
  import { formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { technicalErrorDetail } from "$lib/i18n/user-errors";
  import { tabFilterItems, type TabFilter } from "$lib/mobile/tab-filter";
  import { TabGridDrag } from "$lib/mobile/tab-grid-drag.svelte";
  import { tabGridCanGroup, tabGridCards, tabGridDropPlan, type TabGridCard, type TabGridDrop } from "$lib/mobile/tab-grid";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import type { WorkspaceTabs } from "$lib/stores/workspace-tabs.svelte";
  import { cn } from "$lib/utils";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";
  import { touchHoldScrollGuard } from "$lib/utils/touch-hold";
  import type { WorkspaceTab, WorkspaceTabGroup } from "$lib/workspace-tabs/model";
  import { workspaceTabAddressLabel, workspaceTabProject } from "$lib/workspace-tabs/presentation";
  import MobileTabGroupDialog from "./MobileTabGroupDialog.svelte";
  import MobileTabPage from "./MobileTabPage.svelte";

  /**
   * Every open tab on the phone as a grid of cards, as a phone browser's tab switcher shows them. Tapping a card opens
   * its tab. Holding one lifts it: dropped beside a card it moves there, and dropped onto a card it groups with it.
   * Groups show as one card that opens the group's own grid. A filter finds tabs as the main search finds places, a
   * segment lists the groups, and select mode groups or closes several tabs at once. It fills the shell's end
   * side drawer, which owns its place on screen and Back.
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

  /** What the group dialog was opened for: naming a group just made, or changing the name or color of one. */
  type GroupDialog = { groupId: string; purpose: "new" | "name" | "color" };

  /** Cells of a group's thumbnail grid. */
  const GROUP_CELLS = 4;

  const localization = getLocalization();
  const { t } = localization;
  const theme = getTheme();
  const mobileBackStack = getMobileBackStack();
  const iconButtonClass = "grid size-10 shrink-0 place-items-center rounded-full text-muted-foreground transition-colors active:bg-accent/70 disabled:opacity-40";
  const addButtonClass = "grid size-9 shrink-0 place-items-center rounded-xl bg-primary text-primary-foreground transition-opacity active:opacity-80 disabled:opacity-40";

  let segment = $state<"tabs" | "groups">("tabs");
  let query = $state("");
  let filter = $state.raw<TabFilter>({ type: "off" });
  /** Counts the retries of a failed filter, so each one asks again. */
  let filterRetries = $state(0);
  /** Whether cards are being picked: the open group's while one is open, else the whole grid's. */
  let selecting = $state(false);
  let selected = $state<string[]>([]);
  let menuOpen = $state(false);
  let openGroupId = $state<string | null>(null);
  let groupActionsId = $state<string | null>(null);
  let dialog = $state<GroupDialog | null>(null);
  /** The open group's name while its field has focus, so clearing the field does not bring the default name back. */
  let nameDraft = $state<string | null>(null);

  const groupsById = $derived(new Map(tabs.groups.map((group) => [group.id, group])));
  const cards = $derived(tabGridCards(tabs.tabs, tabs.groups));
  const filtering = $derived(query.trim().length > 0);
  const filtered = $derived.by(() => {
    if (filter.type !== "matched") return [];
    const tabsById = new Map(tabs.tabs.map((tab) => [tab.id, tab]));
    return filter.ids.flatMap((id) => tabsById.get(id) ?? []);
  });
  const filteredGroups = $derived.by(() => {
    if (filter.type !== "matched") return tabs.groups;
    const groupIds = new Set(filtered.map((tab) => tab.groupId));
    return tabs.groups.filter((group) => groupIds.has(group.id));
  });
  const openGroup = $derived(openGroupId ? groupsById.get(openGroupId) ?? null : null);
  const openGroupCards = $derived(openGroup ? tabGridCards(groupTabs(openGroup.id), []) : []);
  const actionsGroup = $derived(groupActionsId ? groupsById.get(groupActionsId) ?? null : null);
  const dialogGroup = $derived(dialog ? groupsById.get(dialog.groupId) ?? null : null);

  const gridDrag = new TabGridDrag({
    canStart: () => segment === "tabs" && !filtering && !selecting,
    canGroup: (id, targetId) => tabGridCanGroup(cards, id, targetId),
    onDrop: (id, drop) => applyDrop(cards, id, drop),
  });
  const groupDrag = new TabGridDrag({
    canStart: () => !selecting,
    canGroup: (id, targetId) => tabGridCanGroup(openGroupCards, id, targetId),
    onDrop: (id, drop) => applyDrop(openGroupCards, id, drop),
  });

  $effect(() => {
    void filterRetries;
    if (!filtering) {
      filter = { type: "off" };
      return;
    }
    let current = true;
    const shownGroups = tabs.groups.map((group) => ({ id: group.id, title: groupTitle(group) }));
    filterNames(tabFilterItems(tabs.tabs, shownGroups, t), query).then(
      (ids) => { if (current) filter = { type: "matched", ids }; },
      (error: unknown) => { if (current) filter = { type: "failed", error }; },
    );
    return () => { current = false; };
  });
  $effect(() => {
    if (!selecting) return;
    return mobileBackStack.activate({ handle: stopSelecting });
  });
  $effect(() => {
    if (!menuOpen) return;
    return mobileBackStack.activate({ handle: () => { menuOpen = false; } });
  });
  $effect(() => () => {
    gridDrag.cancel();
    groupDrag.cancel();
  });

  // A group that empties, by closing or ungrouping its tabs, closes its sheets.
  $effect(() => {
    if (openGroupId && !openGroup) closeOpenGroup();
    if (groupActionsId && !actionsGroup) groupActionsId = null;
    if (dialog && !dialogGroup) dialog = null;
  });

  // Closed tabs leave the selection.
  $effect(() => {
    const open = new Set(tabs.tabs.map((tab) => tab.id));
    if (selected.some((id) => !open.has(id))) selected = selected.filter((id) => open.has(id));
  });

  function applyDrop(source: readonly TabGridCard<WorkspaceTab>[], id: string, drop: TabGridDrop): void {
    const plan = tabGridDropPlan(source, id, drop);
    if (!plan) return;
    if (plan.type === "place") {
      tabs.place(plan.ids, plan.place);
    } else if (plan.type === "join") {
      tabs.setGroup(plan.tabId, plan.groupId);
    } else {
      // The new group forms where the target sits, with the dropped tab after it.
      tabs.place([plan.tabId], { anchorIds: [plan.targetTabId], placement: "after", pinned: false, groupId: null });
      nameNewGroup(tabs.createGroup([plan.targetTabId, plan.tabId]));
    }
  }

  /** Asks for the name and color of a group just made, which stays a group however the dialog closes. */
  function nameNewGroup(groupId: string | null): void {
    if (groupId) dialog = { groupId, purpose: "new" };
  }

  function groupTabs(groupId: string): WorkspaceTab[] {
    return tabs.tabs.filter((tab) => tab.groupId === groupId);
  }

  /** The name a group shows until it is given one, which keeps counting its tabs. */
  function defaultGroupTitle(groupId: string): string {
    return t("mobile.tabs.tabCount", tabs.groupTabIds(groupId).length);
  }

  function groupTitle(group: WorkspaceTabGroup): string {
    return group.title || defaultGroupTitle(group.id);
  }

  function renameGroup(groupId: string, name: string): void {
    const title = name.trim();
    tabs.editGroup(groupId, { title: title === defaultGroupTitle(groupId) ? "" : title });
  }

  function groupColor(color: EventColor): string {
    return getEventColor(color, theme.current).bg;
  }

  function openTab(id: string): void {
    tabs.activate(id);
    onClose();
  }

  function newTab(): void {
    tabs.newTab("end");
    onClose();
  }

  function newTabInGroup(groupId: string): void {
    const lastId = tabs.groupTabIds(groupId).at(-1);
    if (!lastId) return;
    tabs.newTab({ afterId: lastId });
    onClose();
  }

  function closeOpenGroup(): void {
    openGroupId = null;
    nameDraft = null;
    groupDrag.cancel();
    stopSelecting();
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
    query = "";
    segment = "tabs";
    selected = [];
    selecting = true;
  }

  /** Starts picking the tabs of a new group, with the active tab already picked. */
  function startNewGroup(): void {
    startSelecting();
    selected = [tabs.activeTabId];
  }

  function selectInGroup(groupId: string): void {
    groupActionsId = null;
    openGroupId = groupId;
    selected = [];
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
    const ids = [...selected];
    stopSelecting();
    nameNewGroup(tabs.createGroup(ids));
  }

  function removeSelectedFromGroup(): void {
    const ids = [...selected];
    stopSelecting();
    for (const id of ids) tabs.setGroup(id, null);
  }

  function editGroup(groupId: string, purpose: "name" | "color"): void {
    groupActionsId = null;
    dialog = { groupId, purpose };
  }

  function dialogHeading(purpose: GroupDialog["purpose"]): string {
    if (purpose === "new") return t("mobile.tabs.newTabGroup");
    return purpose === "name" ? t("mobile.tabs.editGroupName") : t("mobile.tabs.editGroupColor");
  }

  function ungroup(groupId: string): void {
    groupActionsId = null;
    tabs.ungroup(groupId);
  }

  function closeGroup(groupId: string): void {
    groupActionsId = null;
    tabs.closeGroup(groupId);
  }

  function dragStyle(drag: TabGridDrag | null, id: string): string | undefined {
    return drag?.draggedId === id ? `translate:${drag.offsetX}px ${drag.offsetY}px` : undefined;
  }

  /** The look of a card while a drag runs: the lifted one shrinks over a card it would group with, so both show. */
  function dragClass(drag: TabGridDrag | null, id: string): string {
    if (drag?.draggedId !== id) return "";
    return cn(
      "z-10 opacity-90 transition-[scale] duration-150 motion-reduce:transition-none",
      drag.drop?.placement === "onto" ? "scale-75" : "scale-105",
    );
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

{#snippet dropMark(drag: TabGridDrag | null, id: string)}
  {#if drag?.drop?.targetId === id}
    {@const { placement } = drag.drop}
    <span
      class={cn(
        "pointer-events-none absolute z-10",
        placement === "onto" && "-inset-1 rounded-[1.25rem] border-3 border-foreground/80",
        placement !== "onto" && "inset-y-2 w-1 rounded-full bg-foreground/70",
        placement === "before" && "-left-2",
        placement === "after" && "-right-2",
      )}
      aria-hidden="true"
    ></span>
  {/if}
{/snippet}

{#snippet groupDot(color: EventColor)}
  <span class="size-3.5 shrink-0 rounded-full" style:background-color={groupColor(color)} aria-hidden="true"></span>
{/snippet}

{#snippet filterFailure(error: unknown)}
  <Notice
    message={t("titleBar.search.searchFailed")}
    copy={technicalErrorDetail(error) ?? undefined}
    onRetry={() => { filterRetries += 1; }}
  />
{/snippet}

{#snippet tabCard(tab: WorkspaceTab, drag: TabGridDrag | null)}
  {@const active = tab.id === tabs.activeTabId && !selecting}
  {@const label = workspaceTabAddressLabel(tab, t)}
  {@const project = workspaceTabProject(tab)}
  {@const fullLabel = project ? t("titleBar.tab.withProject", label, project) : label}
  <li
    class={cn("relative", dragClass(drag, tab.id))}
    style={dragStyle(drag, tab.id)}
    {@attach drag?.card(tab.id)}
    data-mobile-tab-card={tab.id}
  >
    {@render dropMark(drag, tab.id)}
    <div class={cn("flex aspect-3/4 flex-col overflow-hidden rounded-2xl p-1 pt-0", active ? "bg-primary text-primary-foreground" : "bg-accent")}>
      <div class="flex h-9 shrink-0 items-center gap-2 pl-2">
        <WorkspaceTabIcon {tab} size={15} strokeWidth={1.8} class="shrink-0" />
        <span class="min-w-0 flex-1 truncate text-xs font-medium">{label}</span>
        {#if selecting}
          <span class="pr-1">{@render selectMark([tab.id])}</span>
        {:else}
          <button
            type="button"
            class="relative z-10 -mr-1 grid size-9 shrink-0 place-items-center"
            aria-label={t("titleBar.tab.closeTab")}
            onclick={() => tabs.close(tab.id)}
            data-mobile-tab-close
          >
            <X size={16} strokeWidth={2} aria-hidden="true" />
          </button>
        {/if}
      </div>
      <MobileTabPage {tab} iconSize={44} class="flex-1 rounded-xl" />
    </div>
    <button
      type="button"
      class={cn("absolute inset-x-0 bottom-0 rounded-2xl", selecting ? "top-0" : "top-9")}
      aria-label={selecting ? t("mobile.tabs.selectTab", fullLabel) : fullLabel}
      aria-current={tab.id === tabs.activeTabId ? "page" : undefined}
      aria-pressed={selecting ? selected.includes(tab.id) : undefined}
      onpointerdown={(event) => drag?.pointerDown(event, tab.id)}
      onclick={() => (selecting ? toggleSelected([tab.id]) : openTab(tab.id))}
    ></button>
    {#if !selecting}
      <!-- The header opens and lifts the tab too; the button below it already names the action. -->
      <button
        type="button"
        class="absolute top-0 right-9 left-0 h-9"
        tabindex="-1"
        aria-hidden="true"
        onpointerdown={(event) => drag?.pointerDown(event, tab.id)}
        onclick={() => openTab(tab.id)}
      ></button>
    {/if}
  </li>
{/snippet}

{#snippet groupCells(members: readonly WorkspaceTab[], small: boolean)}
  {@const shown = members.slice(0, members.length > GROUP_CELLS ? GROUP_CELLS - 1 : GROUP_CELLS)}
  {@const cellClass = small ? "rounded-md" : "rounded-lg"}
  {#each shown as tab (tab.id)}
    <MobileTabPage {tab} iconSize={small ? 14 : 24} chip={!small} class={cellClass} />
  {/each}
  {#if members.length > GROUP_CELLS}
    <div class={cn("grid place-items-center text-xs font-medium text-muted-foreground", cellClass)} style="background-color: var(--cal-bg);">
      +{formatNumber(localization.locale, members.length - shown.length)}
    </div>
  {:else}
    {#each { length: GROUP_CELLS - members.length } as _, index (index)}
      <div class={cn("opacity-40", cellClass)} style="background-color: var(--cal-bg);"></div>
    {/each}
  {/if}
{/snippet}

{#snippet groupCard(card: Extract<TabGridCard<WorkspaceTab>, { type: "group" }>)}
  {@const title = groupTitle(card.group)}
  <li
    class={cn("relative", dragClass(gridDrag, card.id))}
    style={dragStyle(gridDrag, card.id)}
    {@attach gridDrag.card(card.id)}
    data-mobile-group-card={card.group.id}
  >
    {@render dropMark(gridDrag, card.id)}
    <div class="flex aspect-3/4 flex-col overflow-hidden rounded-2xl bg-accent p-1 pt-0">
      <div class="flex h-9 shrink-0 items-center gap-2 pr-9 pl-2">
        {@render groupDot(card.group.color)}
        <span class="min-w-0 flex-1 truncate text-xs font-medium">{title}</span>
      </div>
      <div class="grid min-h-0 flex-1 grid-cols-2 grid-rows-2 gap-1">{@render groupCells(card.tabs, false)}</div>
    </div>
    <button
      type="button"
      class="absolute inset-0 rounded-2xl"
      aria-label={selecting ? t("mobile.tabs.selectTab", title) : t("mobile.tabs.openGroup", title)}
      aria-pressed={selecting ? cardIds(card).every((id) => selected.includes(id)) : undefined}
      onpointerdown={(event) => gridDrag.pointerDown(event, card.id)}
      onclick={() => (selecting ? toggleSelected(cardIds(card)) : (openGroupId = card.group.id))}
    ></button>
    {#if selecting}
      <span class="pointer-events-none absolute top-1.5 right-2">{@render selectMark(cardIds(card))}</span>
    {:else}
      <button
        type="button"
        class="absolute top-0 right-0 z-10 grid size-9 place-items-center"
        aria-label={t("mobile.tabs.groupActions", title)}
        aria-haspopup="menu"
        onclick={() => { groupActionsId = card.group.id; }}
      >
        <EllipsisVertical size={16} strokeWidth={2} aria-hidden="true" />
      </button>
    {/if}
  </li>
{/snippet}

{#snippet selectionHeader()}
  <button type="button" class={iconButtonClass} aria-label={t("common.close")} onclick={stopSelecting}>
    <X size={20} strokeWidth={1.8} aria-hidden="true" />
  </button>
  <span class="min-w-0 flex-1 truncate px-1 text-sm font-medium" aria-live="polite">
    {t("mobile.tabs.selectedCount", selected.length)}
  </span>
{/snippet}

{#snippet selectionActions(inGroup: boolean)}
  <div class="flex h-14 shrink-0 items-center justify-around border-t border-border/70 px-3">
    <button type="button" class="menu-item w-auto justify-center px-6" disabled={selected.length === 0} onclick={inGroup ? removeSelectedFromGroup : groupSelected}>
      {inGroup ? t("titleBar.tab.removeFromGroup") : t("mobile.tabs.groupSelected")}
    </button>
    <button type="button" class="menu-item w-auto justify-center px-6" disabled={selected.length === 0} onclick={closeSelected}>
      {t("mobile.tabs.closeSelected")}
    </button>
  </div>
{/snippet}

<div class="flex min-h-0 flex-1 flex-col" data-mobile-tab-switcher>
  <header class="relative flex h-(--mobile-topbar-h) shrink-0 items-center gap-1 pr-1 pl-3">
    {#if selecting && !openGroup}
      {@render selectionHeader()}
    {:else}
      <!-- System back leaves the switcher, so its first control adds a tab, or a group in the groups segment. -->
      {#if segment === "tabs"}
        <button type="button" class={addButtonClass} disabled={!tabs.canAddTab} aria-label={t("titleBar.tab.newTab")} onclick={newTab} data-mobile-switcher-add>
          <Plus size={20} strokeWidth={2} aria-hidden="true" />
        </button>
      {:else}
        <button type="button" class={addButtonClass} aria-label={t("mobile.tabs.newTabGroup")} onclick={startNewGroup} data-mobile-switcher-add>
          <Plus size={20} strokeWidth={2} aria-hidden="true" />
        </button>
      {/if}
      <div class="flex min-w-0 flex-1 justify-center">
        <div class="flex h-10 items-center rounded-xl bg-accent/55 p-1" role="tablist">
          <button
            type="button"
            role="tab"
            aria-selected={segment === "tabs"}
            aria-label={t("mobile.tabs.tabsSegment", tabs.tabs.length)}
            class={cn("flex h-8 w-11 items-center justify-center rounded-lg", segment === "tabs" ? "bg-accent text-foreground" : "text-muted-foreground")}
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
            class={cn("flex h-8 w-11 items-center justify-center rounded-lg", segment === "groups" ? "bg-accent text-foreground" : "text-muted-foreground")}
            onclick={() => { segment = "groups"; }}
          >
            <LayoutGrid size={19} strokeWidth={1.8} aria-hidden="true" />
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
            <button type="button" role="menuitem" class="menu-item" disabled={!tabs.canAddTab} onclick={newTab}>
              <Plus size={16} strokeWidth={1.8} aria-hidden="true" />
              <span class="min-w-0 flex-1 truncate">{t("titleBar.tab.newTab")}</span>
            </button>
            <button type="button" role="menuitem" class="menu-item" onclick={startNewGroup}>
              <Group size={16} strokeWidth={1.8} aria-hidden="true" />
              <span class="min-w-0 flex-1 truncate">{t("mobile.tabs.newTabGroup")}</span>
            </button>
            <button type="button" role="menuitem" class="menu-item" onclick={closeAll}>
              <X size={16} strokeWidth={1.8} aria-hidden="true" />
              <span class="min-w-0 flex-1 truncate">{t("mobile.tabs.closeAllTabs")}</span>
            </button>
            <button type="button" role="menuitem" class="menu-item" onclick={startSelecting}>
              <CircleCheck size={16} strokeWidth={1.8} aria-hidden="true" />
              <span class="min-w-0 flex-1 truncate">{t("mobile.tabs.selectTabs")}</span>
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

  {#if !selecting || openGroup}
    <div class="shrink-0 px-3 py-1.5 [&_.field]:h-10 [&_.field]:rounded-full [&_.field]:border-transparent [&_.field]:bg-accent/70 [&_.field]:px-3.5">
      <SearchField bind:value={query} label={t("mobile.tabs.searchTabs")} clearLabel={t("mobile.tabs.clearSearch")} inline focusOnMount={false} />
    </div>
  {/if}

  {#if segment === "tabs"}
    <div
      class="min-h-0 flex-1 overflow-x-hidden overflow-y-auto px-3 pt-1.5 pb-3"
      use:scrollEdgeFadeAction
      {@attach touchHoldScrollGuard}
      {@attach gridDrag.scroller}
    >
      {#if filter.type === "failed"}
        {@render filterFailure(filter.error)}
      {:else if filter.type === "matched"}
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
    <div class="min-h-0 flex-1 overflow-y-auto px-3 pt-1.5 pb-3" use:scrollEdgeFadeAction>
      {#if tabs.groups.length === 0}
        <div class="flex min-h-full flex-col items-center justify-center gap-1 px-6 pb-16 text-center">
          <LayoutGrid size={72} strokeWidth={1} class="mb-5 text-muted-foreground" aria-hidden="true" />
          <p class="text-base font-medium">{t("mobile.tabs.groupsEmptyTitle")}</p>
          <p class="text-sm text-muted-foreground">{t("mobile.tabs.groupsEmptyBody")}</p>
        </div>
      {:else if filter.type === "failed"}
        {@render filterFailure(filter.error)}
      {:else if filteredGroups.length === 0}
        <p class="py-10 text-center text-sm text-muted-foreground">{t("mobile.tabs.noGroupMatches")}</p>
      {:else}
        <ul class="flex flex-col gap-2">
          {#each filteredGroups as group (group.id)}
            {@const title = groupTitle(group)}
            <li class="flex items-center rounded-2xl bg-accent/35 pr-1 active:bg-accent/70">
              <button
                type="button"
                class="flex min-w-0 flex-1 items-center gap-3 p-2 text-left"
                aria-label={t("mobile.tabs.openGroup", title)}
                onclick={() => { openGroupId = group.id; }}
              >
                <span class="grid size-16 shrink-0 grid-cols-2 grid-rows-2 gap-0.5 rounded-xl bg-accent p-1">
                  {@render groupCells(groupTabs(group.id), true)}
                </span>
                <span class="min-w-0 flex-1">
                  <span class="flex items-center gap-2">
                    {@render groupDot(group.color)}
                    <span class="min-w-0 truncate text-sm font-medium">{title}</span>
                  </span>
                  {#if group.title}
                    <span class="mt-0.5 block truncate text-xs text-muted-foreground">{defaultGroupTitle(group.id)}</span>
                  {/if}
                </span>
              </button>
              <button
                type="button"
                class={iconButtonClass}
                aria-label={t("mobile.tabs.groupActions", title)}
                aria-haspopup="menu"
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

  {#if selecting && !openGroup}{@render selectionActions(false)}{/if}
</div>

{#if openGroup}
  {@const group = openGroup}
  {@const title = groupTitle(group)}
  <BottomSheet label={title} onClose={closeOpenGroup}>
    <!-- The sheet takes the whole height it may, so the group reads as a place of its own however few tabs it has. -->
    <div class="flex h-(--visual-viewport-height) min-h-0 flex-col" data-mobile-open-group={group.id}>
      <div class="flex h-12 shrink-0 items-center gap-2 pr-1 pl-3">
        {#if selecting}
          {@render selectionHeader()}
        {:else}
          <button type="button" class={addButtonClass} disabled={!tabs.canAddTab} aria-label={t("titleBar.tab.newTab")} onclick={() => newTabInGroup(group.id)}>
            <Plus size={20} strokeWidth={2} aria-hidden="true" />
          </button>
          <span class="ml-1 flex">{@render groupDot(group.color)}</span>
          <input
            class="field-bare h-10 truncate text-base font-medium"
            type="text"
            enterkeyhint="done"
            value={nameDraft ?? title}
            aria-label={t("titleBar.group.name")}
            onfocus={(event) => { nameDraft = title; event.currentTarget.select(); }}
            oninput={(event) => { nameDraft = event.currentTarget.value; renameGroup(group.id, nameDraft); }}
            onkeydown={(event) => { if (event.key === "Enter") event.currentTarget.blur(); }}
            onblur={() => { nameDraft = null; }}
          />
          <button
            type="button"
            class={iconButtonClass}
            aria-label={t("mobile.tabs.groupActions", title)}
            aria-haspopup="menu"
            onclick={() => { groupActionsId = group.id; }}
          >
            <EllipsisVertical size={20} strokeWidth={1.8} aria-hidden="true" />
          </button>
        {/if}
      </div>
      <div
        class="min-h-0 flex-1 overflow-x-hidden overflow-y-auto px-3 pt-1.5 pb-3"
        use:scrollEdgeFadeAction
        {@attach touchHoldScrollGuard}
        {@attach groupDrag.scroller}
      >
        <ul class="grid grid-cols-2 gap-3">
          {#each openGroupCards as card (card.id)}
            {#if card.type === "tab"}
              {@render tabCard(card.tab, groupDrag)}
            {/if}
          {/each}
        </ul>
      </div>
      {#if selecting}{@render selectionActions(true)}{/if}
    </div>
  </BottomSheet>
{/if}

{#if actionsGroup}
  {@const groupId = actionsGroup.id}
  <BottomSheet label={t("mobile.tabs.groupActions", groupTitle(actionsGroup))} onClose={() => { groupActionsId = null; }}>
    <div class="surface-floating-body pb-2" role="menu">
      <button type="button" role="menuitem" class="menu-item" onclick={() => selectInGroup(groupId)}>
        <CircleCheck size={16} strokeWidth={1.8} aria-hidden="true" />
        <span class="min-w-0 flex-1 truncate">{t("mobile.tabs.selectTabs")}</span>
      </button>
      <button type="button" role="menuitem" class="menu-item" onclick={() => editGroup(groupId, "name")}>
        <Pencil size={16} strokeWidth={1.8} aria-hidden="true" />
        <span class="min-w-0 flex-1 truncate">{t("mobile.tabs.editGroupName")}</span>
      </button>
      <button type="button" role="menuitem" class="menu-item" onclick={() => editGroup(groupId, "color")}>
        <Pipette size={16} strokeWidth={1.8} aria-hidden="true" />
        <span class="min-w-0 flex-1 truncate">{t("mobile.tabs.editGroupColor")}</span>
      </button>
      <button type="button" role="menuitem" class="menu-item" onclick={() => ungroup(groupId)}>
        <Ungroup size={16} strokeWidth={1.8} aria-hidden="true" />
        <span class="min-w-0 flex-1 truncate">{t("titleBar.group.ungroup")}</span>
      </button>
      <button type="button" role="menuitem" class="menu-item" onclick={() => closeGroup(groupId)}>
        <SquareX size={16} strokeWidth={1.8} aria-hidden="true" />
        <span class="min-w-0 flex-1 truncate">{t("titleBar.group.closeGroup")}</span>
      </button>
    </div>
  </BottomSheet>
{/if}

{#if dialog && dialogGroup}
  {@const { purpose } = dialog}
  {@const group = dialogGroup}
  <MobileTabGroupDialog
    heading={dialogHeading(purpose)}
    name={groupTitle(group)}
    color={group.color}
    focusName={purpose !== "color"}
    onRename={(name) => renameGroup(group.id, name)}
    onRecolor={(color) => tabs.editGroup(group.id, { color })}
    onClose={() => { dialog = null; }}
  />
{/if}
