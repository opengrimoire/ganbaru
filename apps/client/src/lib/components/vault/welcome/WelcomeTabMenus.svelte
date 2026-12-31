<script lang="ts">
  import AppWindow from "@lucide/svelte/icons/app-window";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import Plus from "@lucide/svelte/icons/plus";
  import Ungroup from "@lucide/svelte/icons/ungroup";
  import X from "@lucide/svelte/icons/x";
  import ColorSwatchGrid from "$lib/components/ui/ColorSwatchGrid.svelte";
  import WelcomeCaret from "$lib/components/vault/welcome/WelcomeCaret.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getEventColor } from "$lib/calendar/utils";
  import { formatShortcut } from "$lib/keyboard-shortcuts";
  import { getTheme } from "$lib/stores/theme.svelte";
  import { CHAT_GROUPS_TARGET, CHAT_JOIN_GROUP_TARGET, CHAT_NEW_GROUP_TARGET } from "$lib/vault/welcome-chat-tabs";
  import { WORKSPACE_TAB_GROUP_COLORS } from "$lib/workspace-tabs/model";

  /**
   * What the desktop welcome scene on Chat opens from a title bar tab, drawn as the title bar draws it: the menu of a
   * right clicked tab, with the tab groups it can join beside it, and the editor of a new group's name and color.
   */
  let {
    canvasWidth,
    top,
    menu,
    editor,
    groupName,
    caretOn,
    hovered,
  }: {
    canvasWidth: number;
    /** Where the right click that opens a menu lands, and where the editor opens, in pixels from the drawing's top. */
    top: { menu: number; editor: number };
    /** The open menu's click, in pixels from the drawing's left, and whether a group exists and its list is open. */
    menu: { left: number; grouping: "new" | "join"; groups: boolean } | null;
    /** The tab the open editor is under, in pixels from the drawing's left. */
    editor: { left: number } | null;
    groupName: string;
    /** Whether the editor's name field shows its caret. */
    caretOn: boolean;
    hovered: (name: string) => boolean;
  } = $props();

  const { t } = getLocalization();
  const theme = getTheme();

  /** The least width of the tab's menu, the groups' width, the editor's, and the room they keep from the drawing's edge, in pixels. */
  const MENU_MIN_W = 196;
  const GROUPS_W = 176;
  const EDITOR_W = 240;
  const EDGE_GAP = 8;

  /** The tab's menu is as wide as its longest row. */
  let menuW = $state(MENU_MIN_W);
  const menuLeft = $derived(menu ? fitted(menu.left, menuW) : 0);
  /** The groups open after the menu, or before it where the drawing has no room after. */
  const groupsLeft = $derived(menuLeft + menuW + GROUPS_W + EDGE_GAP <= canvasWidth ? menuLeft + menuW : Math.max(EDGE_GAP, menuLeft - GROUPS_W));
  const groupColor = $derived(getEventColor(WORKSPACE_TAB_GROUP_COLORS[0], theme.current));

  /** `left` moved back as far as a surface `width` wide needs to stay in the drawing. */
  function fitted(left: number, width: number): number {
    return Math.max(EDGE_GAP, Math.min(left, canvasWidth - width - EDGE_GAP));
  }
</script>

{#snippet row(name: string, label: string, options: { cursor?: string; submenu?: boolean; dot?: boolean; open?: boolean; icon?: typeof Plus; shortcut?: string; disabled?: boolean } = {})}
  <span data-cursor={options.cursor} data-scene-hover={`tab-menu:${name}`} class="menu-item" aria-disabled={options.disabled || undefined} data-highlighted={options.open || hovered(`tab-menu:${name}`) ? "" : undefined}>
    {#if options.icon}
      {@const Icon = options.icon}
      <Icon size={14} strokeWidth={1.5} class="shrink-0 text-muted-foreground" />
    {/if}
    {#if options.dot}<span class="size-2.5 shrink-0 rounded-full" style:background-color={groupColor.bg}></span>{/if}
    <span class="min-w-0 flex-1 truncate">{label}</span>
    {#if options.shortcut}<span class="ms-6 shrink-0 text-panel-detail text-muted-foreground">{formatShortcut(options.shortcut)}</span>{/if}
    {#if options.submenu}<ChevronRight class="size-3.5 shrink-0 text-muted-foreground" strokeWidth={1.5} />{/if}
  </span>
{/snippet}

{#if menu}
  <div data-scene-cover class="surface-floating surface-floating-square absolute z-50" bind:offsetWidth={menuW} style:left={`${menuLeft}px`} style:top={`${top.menu}px`} style:width="max-content" style:min-width={`${MENU_MIN_W}px`}>
    <div class="surface-floating-body">
      {@render row("new-tab", t("titleBar.tab.newTabToRight"))}
      {#if menu.grouping === "new"}
        {@render row("new-group", t("titleBar.tab.addToNewGroup"), { cursor: CHAT_NEW_GROUP_TARGET })}
      {:else}
        {@render row("groups", t("titleBar.tab.addToGroup"), { cursor: CHAT_GROUPS_TARGET, submenu: true, open: menu.groups })}
      {/if}
      {@render row("window", t("titleBar.moveToNewWindow"))}
      {@render row("split", t("titleBar.split.addToNewSplit"))}
      <div class="menu-separator"></div>
      {@render row("reload", t("titleBar.tab.reload"), { shortcut: "Mod + R" })}
      {@render row("duplicate", t("titleBar.tab.duplicate"))}
      {@render row("pin", t("titleBar.tab.pin"))}
      <div class="menu-separator"></div>
      {@render row("close", t("titleBar.tab.closeTab"), { shortcut: "Mod + W" })}
      {@render row("close-others", t("titleBar.tab.closeOtherTabs"))}
      <!-- The tab that joins a group is the last one, and no tab was closed yet. -->
      {@render row("close-right", t("titleBar.tab.closeTabsToRight"), { disabled: menu.grouping === "join" })}
      {@render row("reopen", t("titleBar.tab.reopenClosedTab"), { shortcut: "Mod + Shift + T", disabled: true })}
    </div>
  </div>
  {#if menu.groups}
    <!-- Level with the row it opens from, the menu's second. -->
    <div
      data-scene-cover
      class="surface-floating surface-floating-square absolute z-50"
      style:left={`${groupsLeft}px`}
      style:top={`calc(${top.menu}px + var(--panel-row-height))`}
      style:width={`${GROUPS_W}px`}
    >
      <div class="surface-floating-body">
        {@render row("group-new", t("titleBar.tab.newGroup"))}
        <div class="menu-separator"></div>
        {@render row("group-join", groupName, { cursor: CHAT_JOIN_GROUP_TARGET, dot: true })}
      </div>
    </div>
  {/if}
{/if}

{#if editor}
  <div data-scene-cover class="surface-floating absolute z-50" style:left={`${fitted(editor.left, EDITOR_W)}px`} style:top={`${top.editor}px`} style:width={`${EDITOR_W}px`}>
    <div class="surface-floating-body flex flex-col">
      <span class="field flex w-full items-center">
        {#if groupName}<span class="min-w-0 truncate">{groupName}</span>{/if}{#if caretOn}<WelcomeCaret />{/if}
        {#if !groupName}<span class="min-w-0 truncate text-muted-foreground">{t("titleBar.group.name")}</span>{/if}
      </span>
      <div class="px-1 py-2" inert>
        <ColorSwatchGrid
          selected={WORKSPACE_TAB_GROUP_COLORS[0]}
          theme={theme.current}
          label={t("titleBar.group.color")}
          swatchLabel={(_color, index) => `${t("titleBar.group.color")} ${index + 1}`}
          onSelect={() => {}}
        />
      </div>
      <div class="menu-separator"></div>
      {@render row("group-new-tab", t("titleBar.group.newTab"), { icon: Plus })}
      {@render row("group-window", t("titleBar.group.moveToNewWindow"), { icon: AppWindow })}
      {@render row("close-group", t("titleBar.group.closeGroup"), { icon: X })}
      <div class="menu-separator"></div>
      {@render row("ungroup", t("titleBar.group.ungroup"), { icon: Ungroup })}
    </div>
  </div>
{/if}
