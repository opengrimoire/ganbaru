<script lang="ts" module>
  import type { EventColor } from "$lib/calendar/types";
  import type { WorkspaceSplitOrientation } from "$lib/workspace-tabs/model";

  /**
   * What the tab context menu offers for split view: showing that tab beside the active one, opening a new tab beside
   * the active tab, or arranging the split the tab belongs to as it shows now.
   */
  export type TabSplitMenu =
    | { kind: "open" }
    | { kind: "open-new"; blockReason: string | null }
    | { kind: "arrange"; orientation: WorkspaceSplitOrientation; turnBlockReason: string | null };

  /** The tab a context menu opened on, as far as the menu needs to know it. */
  export interface TabMenuTarget {
    pinned: boolean;
    /** Whether the tab belongs to a group. */
    grouped: boolean;
    /** Whether the tab shows a place it can reload, which a new tab does not. */
    canReload: boolean;
    /** Whether the window can hold another tab. */
    canAddTab: boolean;
    canCloseOthers: boolean;
    canCloseToRight: boolean;
    /** Groups the tab can join, in strip order. */
    otherGroups: ReadonlyArray<{ id: string; label: string; color: EventColor }>;
  }
</script>

<script lang="ts">
  import Check from "@lucide/svelte/icons/check";
  import { getEventColor } from "$lib/calendar/utils";
  import MenuSubmenu from "$lib/components/ui/MenuSubmenu.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { formatShortcut } from "$lib/keyboard-shortcuts";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import type { WorkspaceTabDetachBlock } from "$lib/stores/workspace-tabs.svelte";
  import { keepInViewport } from "$lib/utils/keep-in-viewport";
  import type { TitleBarControlId } from "$lib/stores/preference-options";

  let {
    showTabContextMenu = $bindable(),
    tabContextId = $bindable(),
    tabContextMenuStyle,
    tabTarget,
    moveToNewWindowBlock,
    canReopenTab,
    splitMenu,
    showTitleBarMenu = $bindable(),
    titleBarMenuStyle,
    controls,
    onNewTabToRight,
    onAddToNewGroup,
    onAddToGroup,
    onRemoveFromGroup,
    onMoveToNewWindow,
    onReload,
    onDuplicate,
    onTogglePin,
    onCloseTab,
    onCloseOtherTabs,
    onCloseTabsToRight,
    onReopenTab,
    onOpenInSplit,
    onOpenNewInSplit,
    onUnsplit,
    onCloseSplitSide,
    onTurnSplit,
    onSwapSplit,
    onToggleControl,
  }: {
    showTabContextMenu: boolean;
    tabContextId: string | null;
    tabContextMenuStyle: string;
    /** The tab the menu opened on, or null while no tab menu is open. */
    tabTarget: TabMenuTarget | null;
    /** Why the tab cannot move to a new window, or null when it can. A lone tab is plain to see, so only the other reason gets a tooltip. */
    moveToNewWindowBlock: WorkspaceTabDetachBlock | null;
    canReopenTab: boolean;
    /** Split view actions for the tab, or null when this window offers none. */
    splitMenu: TabSplitMenu | null;
    showTitleBarMenu: boolean;
    titleBarMenuStyle: string;
    controls: Array<{ id: TitleBarControlId; label: string; shortcut?: string }>;
    onNewTabToRight: () => void;
    onAddToNewGroup: () => void;
    onAddToGroup: (groupId: string) => void;
    onRemoveFromGroup: () => void;
    onMoveToNewWindow: () => void;
    onReload: () => void;
    onDuplicate: () => void;
    onTogglePin: () => void;
    onCloseTab: () => void;
    onCloseOtherTabs: () => void;
    onCloseTabsToRight: () => void;
    onReopenTab: () => void;
    onOpenInSplit: () => void;
    onOpenNewInSplit: () => void;
    onUnsplit: () => void;
    /** Close the first (left or top) or second side of the tab's split. */
    onCloseSplitSide: (side: 0 | 1) => void;
    /** Show the tab's split the other way, stacked or side by side. */
    onTurnSplit: () => void;
    onSwapSplit: () => void;
    onToggleControl: (id: TitleBarControlId) => void;
  } = $props();

  const preferences = getPreferences();
  const theme = getTheme();
  const { t } = getLocalization();
</script>

{#snippet labeled(label: string, shortcut: string | null = null)}
  <span class="min-w-0 flex-1 truncate">{label}</span>
  {#if shortcut}<span class="ms-6 shrink-0 text-panel-detail text-muted-foreground">{formatShortcut(shortcut)}</span>{/if}
{/snippet}

{#if showTabContextMenu && tabContextId && tabTarget}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="fixed inset-0 z-40"
    onclick={() => { showTabContextMenu = false; tabContextId = null; }}
    oncontextmenu={(e) => { e.preventDefault(); showTabContextMenu = false; tabContextId = null; }}
  ></div>
  <div
    use:keepInViewport
    class="surface-floating surface-floating-square fixed z-50 overflow-y-auto"
    style={tabContextMenuStyle}
    role="menu"
  >
    <div class="surface-floating-body">
      <button role="menuitem" disabled={!tabTarget.canAddTab} onclick={onNewTabToRight} class="menu-item">
        {@render labeled(t("titleBar.tab.newTabToRight"))}
      </button>
      {#if tabTarget.otherGroups.length === 0}
        <button role="menuitem" onclick={onAddToNewGroup} class="menu-item">
          {@render labeled(t("titleBar.tab.addToNewGroup"))}
        </button>
      {:else}
        <MenuSubmenu square label={t("titleBar.tab.addToGroup")}>
          <button role="menuitem" onclick={onAddToNewGroup} class="menu-item">
            {@render labeled(t("titleBar.tab.newGroup"))}
          </button>
          <div role="separator" class="menu-separator"></div>
          {#each tabTarget.otherGroups as group (group.id)}
            <button role="menuitem" onclick={() => onAddToGroup(group.id)} class="menu-item">
              <span
                class="size-2.5 shrink-0 rounded-full"
                style:background-color={getEventColor(group.color, theme.current).bg}
                aria-hidden="true"
              ></span>
              {@render labeled(group.label)}
            </button>
          {/each}
        </MenuSubmenu>
      {/if}
      {#if tabTarget.grouped}
        <button role="menuitem" onclick={onRemoveFromGroup} class="menu-item">
          {@render labeled(t("titleBar.tab.removeFromGroup"))}
        </button>
      {/if}
      <button
        role="menuitem"
        disabled={moveToNewWindowBlock !== null}
        title={moveToNewWindowBlock === "unsupported" ? t("titleBar.moveToNewWindowUnavailable") : undefined}
        onclick={onMoveToNewWindow}
        class="menu-item"
      >
        {@render labeled(t("titleBar.moveToNewWindow"))}
      </button>
      {#if splitMenu?.kind === "open"}
        <button role="menuitem" onclick={onOpenInSplit} class="menu-item">
          {@render labeled(t("titleBar.split.addToNewSplit"))}
        </button>
      {:else if splitMenu?.kind === "open-new"}
        <button
          role="menuitem"
          onclick={onOpenNewInSplit}
          disabled={splitMenu.blockReason !== null}
          title={splitMenu.blockReason ?? undefined}
          class="menu-item"
        >
          {@render labeled(t("titleBar.split.addToNewSplit"))}
        </button>
      {:else if splitMenu?.kind === "arrange"}
        {@const sideBySide = splitMenu.orientation === "side-by-side"}
        <MenuSubmenu square label={t("titleBar.split.arrange")}>
          <button role="menuitem" onclick={onUnsplit} class="menu-item">
            {@render labeled(t("titleBar.split.unsplit"))}
          </button>
          <button role="menuitem" onclick={() => onCloseSplitSide(0)} class="menu-item">
            {@render labeled(t(sideBySide ? "titleBar.split.closeLeft" : "titleBar.split.closeTop"))}
          </button>
          <button role="menuitem" onclick={() => onCloseSplitSide(1)} class="menu-item">
            {@render labeled(t(sideBySide ? "titleBar.split.closeRight" : "titleBar.split.closeBottom"))}
          </button>
          <div role="separator" class="menu-separator"></div>
          <button
            role="menuitem"
            disabled={splitMenu.turnBlockReason !== null}
            title={splitMenu.turnBlockReason ?? undefined}
            onclick={onTurnSplit}
            class="menu-item"
          >
            {@render labeled(t(sideBySide ? "titleBar.split.showStacked" : "titleBar.split.showSideBySide"))}
          </button>
          <button role="menuitem" onclick={onSwapSplit} class="menu-item">
            {@render labeled(t("titleBar.split.swap"))}
          </button>
        </MenuSubmenu>
      {/if}
      <div role="separator" class="menu-separator"></div>
      <button role="menuitem" disabled={!tabTarget.canReload} onclick={onReload} class="menu-item">
        {@render labeled(t("titleBar.tab.reload"), "Mod + R")}
      </button>
      <button role="menuitem" disabled={!tabTarget.canAddTab} onclick={onDuplicate} class="menu-item">
        {@render labeled(t("titleBar.tab.duplicate"))}
      </button>
      <button role="menuitem" onclick={onTogglePin} class="menu-item">
        {@render labeled(t(tabTarget.pinned ? "titleBar.tab.unpin" : "titleBar.tab.pin"))}
      </button>
      <div role="separator" class="menu-separator"></div>
      <button role="menuitem" onclick={onCloseTab} class="menu-item">
        {@render labeled(t("titleBar.tab.closeTab"), "Mod + W")}
      </button>
      <button role="menuitem" disabled={!tabTarget.canCloseOthers} onclick={onCloseOtherTabs} class="menu-item">
        {@render labeled(t("titleBar.tab.closeOtherTabs"))}
      </button>
      <button role="menuitem" disabled={!tabTarget.canCloseToRight} onclick={onCloseTabsToRight} class="menu-item">
        {@render labeled(t("titleBar.tab.closeTabsToRight"))}
      </button>
      <button role="menuitem" disabled={!canReopenTab} onclick={onReopenTab} class="menu-item">
        {@render labeled(t("titleBar.tab.reopenClosedTab"), "Mod + Shift + T")}
      </button>
    </div>
  </div>
{/if}

{#if showTitleBarMenu}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="fixed inset-0 z-40"
    onclick={() => { showTitleBarMenu = false; }}
    oncontextmenu={(e) => { e.preventDefault(); showTitleBarMenu = false; }}
  ></div>
  <div
    use:keepInViewport
    class="surface-floating surface-floating-square fixed z-50 overflow-y-auto"
    style={titleBarMenuStyle}
    role="menu"
  >
    <div class="surface-floating-body">
      {#each controls as control}
        {@const checked = preferences.titleBarVisibility[control.id]}
        <button
          role="menuitemcheckbox"
          aria-checked={checked}
          onclick={() => onToggleControl(control.id)}
          class="menu-item"
        >
          <span class="min-w-0 flex-1 truncate">
            {control.shortcut
              ? t("titleBar.tab.withShortcut", control.label, formatShortcut(control.shortcut))
              : control.label}
          </span>
          {#if checked}<Check class="size-3.5 shrink-0" aria-hidden="true" />{/if}
        </button>
      {/each}
      <div role="separator" class="menu-separator"></div>
      <button
        role="menuitemcheckbox"
        aria-checked={preferences.titleBarVisibility.compactTabs}
        onclick={() => onToggleControl("compactTabs")}
        class="menu-item"
      >
        <span class="min-w-0 flex-1 truncate">{t("titleBar.control.compactTabs")}</span>
        {#if preferences.titleBarVisibility.compactTabs}<Check class="size-3.5 shrink-0" aria-hidden="true" />{/if}
      </button>
    </div>
  </div>
{/if}
