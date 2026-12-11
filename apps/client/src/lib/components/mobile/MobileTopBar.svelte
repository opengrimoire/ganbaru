<script lang="ts" module>
  import type { Component } from "svelte";

  /** The address field, loaded once the database is ready because it reads the Projects, Notes, and Chat stores. */
  export type MobileSearchFieldComponent = Component<{ focusRequest: number; listOpenTabs: boolean }>;
  /** The open tab's icon with its project's icon, loaded with the address field because it reads the Projects store. */
  export type MobileTabIconComponent = typeof import("$lib/components/workspace-tabs/WorkspaceTabIcon.svelte").default;
  /** Where the tab switcher opens: its grid, with tabs to pick, or naming a new group made from the active tab. */
  export type MobileTabSwitcherIntent = "grid" | "select" | "new-group";
</script>

<script lang="ts">
  import { untrack } from "svelte";
  import EllipsisVertical from "@lucide/svelte/icons/ellipsis-vertical";
  import Plus from "@lucide/svelte/icons/plus";
  import Search from "@lucide/svelte/icons/search";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { getWorkspaceTabs } from "$lib/stores/workspace-tabs.svelte";
  import { cn } from "$lib/utils";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";
  import { workspaceTabFullLabel, workspaceTabIcon } from "$lib/workspace-tabs/presentation";

  /**
   * The Projects section's bar, shaped like a phone browser's: the active tab's address, which turns into the search
   * field when tapped, then a new tab button, the tab count that opens the tab switcher, and a menu with the tab
   * actions.
   */
  let {
    SearchFieldSurface,
    TabIconSurface,
    searchFieldFailure,
    onRetrySearchField,
    onOpenHelp,
    onOpenTabs,
  }: {
    /** The address field, or null until it loads. */
    SearchFieldSurface: MobileSearchFieldComponent | null;
    /** The tab icon with project icons, or null until it loads, when the place kind's icon stands in. */
    TabIconSurface: MobileTabIconComponent | null;
    /** Why the address field could not load, or null. */
    searchFieldFailure: string | null;
    onRetrySearchField: () => void;
    /** Temporary entry to replay the onboarding tour during development. */
    onOpenHelp: () => void;
    onOpenTabs: (intent: MobileTabSwitcherIntent) => void;
  } = $props();

  const localization = getLocalization();
  const { t } = localization;
  const tabs = getWorkspaceTabs();
  const mobileBackStack = getMobileBackStack();
  const chromeButtonClass = "group flex h-full w-(--mobile-chrome-column) shrink-0 items-center justify-center text-muted-foreground transition-colors disabled:opacity-40";
  const chromeIconClass = "grid size-(--mobile-chrome-highlight) place-items-center rounded-full transition-colors group-active:bg-accent/70";

  let menuOpen = $state(false);

  /**
   * Whether the address shows the search field. It opens when the person taps the address or a new tab asks for it,
   * and not when a new tab is merely restored, so starting the app never raises the keyboard.
   */
  let editing = $state(false);
  let seenFocusRequest = untrack(() => tabs.address?.focusRequest ?? 0);
  const address = $derived(tabs.address);
  const activeTab = $derived(tabs.activeTab);
  const addressLabel = $derived(activeTab.location ? workspaceTabFullLabel(activeTab, t) : t("titleBar.tab.newTab"));
  const tabCount = $derived(tabs.tabs.length);
  /** The most tabs the count square shows before it reads as that number and more. */
  const MAX_COUNT_SHOWN = 99;

  $effect(() => {
    const current = address;
    if (current === null) {
      editing = false;
      return;
    }
    if (current.focusRequest === seenFocusRequest) return;
    seenFocusRequest = current.focusRequest;
    editing = true;
  });

  // System back leaves the field first, as it hides a phone browser's address editing.
  $effect(() => {
    if (!editing) return;
    return mobileBackStack.activate({ handle: stopEditing });
  });

  $effect(() => {
    if (!menuOpen) return;
    return mobileBackStack.activate({ handle: closeMenu });
  });

  function stopEditing(): void {
    editing = false;
    tabs.closeAddress();
  }

  function editAddress(): void {
    closeMenu();
    tabs.editAddress();
    editing = true;
  }

  function toggleMenu(): void {
    menuOpen = !menuOpen;
  }

  function closeMenu(): void {
    menuOpen = false;
  }

  /** Run a menu action after closing the menu, so a layer it opens sits above the menu's back layer. */
  function fromMenu(action: () => void): () => void {
    return () => {
      closeMenu();
      action();
    };
  }

  function newTab(): void {
    closeMenu();
    tabs.newTab();
  }

  function closeAllTabs(): void {
    closeMenu();
    tabs.closeMany(tabs.tabs.map((tab) => tab.id));
  }
</script>

<header
  class="mobile-top-bar relative flex h-(--mobile-topbar-h) shrink-0 items-center gap-0.5 pr-(--mobile-chrome-inset) pl-2 text-foreground"
  style="background-color: var(--cal-bg);"
>
  <div class="flex h-9 min-w-0 flex-1 items-center rounded-full bg-accent/55" data-mobile-address>
    {#if editing && SearchFieldSurface && address}
      <SearchFieldSurface focusRequest={address.focusRequest} listOpenTabs={false} />
    {:else if editing && searchFieldFailure}
      <Notice class="min-w-0 flex-1 px-3 text-xs" message={searchFieldFailure} onRetry={onRetrySearchField} />
    {:else}
      <button
        type="button"
        class="flex h-full min-w-0 flex-1 items-center gap-1.5 rounded-full px-3 text-left text-sm font-medium"
        aria-label={t("titleBar.search.label")}
        onclick={editAddress}
      >
        {#if activeTab.location}
          {#if TabIconSurface}
            <TabIconSurface tab={activeTab} size={14} strokeWidth={1.5} class="shrink-0" />
          {:else}
            {@const KindIcon = workspaceTabIcon(activeTab)}
            <KindIcon size={14} strokeWidth={1.5} class="shrink-0" aria-hidden="true" />
          {/if}
          <span class="min-w-0 truncate">{addressLabel}</span>
        {:else}
          <Search size={14} strokeWidth={1.5} class="shrink-0 opacity-60" aria-hidden="true" />
          <span class="min-w-0 truncate text-muted-foreground">{t("titleBar.search.placeholder")}</span>
        {/if}
      </button>
    {/if}
  </div>
  <button
    type="button"
    class={chromeButtonClass}
    disabled={!tabs.canAddTab}
    aria-label={t("titleBar.tab.newTab")}
    onclick={newTab}
    data-mobile-new-tab
  >
    <span class={chromeIconClass}><Plus size={20} strokeWidth={1.8} aria-hidden="true" /></span>
  </button>
  <button
    type="button"
    class={chromeButtonClass}
    aria-label={t("titleBar.tab.showTabs", tabCount)}
    aria-haspopup="dialog"
    onclick={() => { closeMenu(); onOpenTabs("grid"); }}
    data-mobile-tabs-button
  >
    <span class={chromeIconClass}>
      <span class="grid size-5 place-items-center rounded-sm border-2 border-current text-[0.625rem] leading-none font-semibold tabular-nums">
        {tabCount > MAX_COUNT_SHOWN ? `${formatNumber(localization.locale, MAX_COUNT_SHOWN)}+` : formatNumber(localization.locale, tabCount)}
      </span>
    </span>
  </button>
  <button
    type="button"
    class={cn(chromeButtonClass, menuOpen && "text-foreground")}
    aria-label={t("mobile.tabs.moreActions")}
    aria-haspopup="menu"
    aria-expanded={menuOpen}
    onclick={toggleMenu}
    data-mobile-menu-button
  >
    <span class={cn(chromeIconClass, menuOpen && "bg-accent/70")}>
      <EllipsisVertical size={20} strokeWidth={1.8} aria-hidden="true" />
    </span>
  </button>

  {#if menuOpen}
    <button
      type="button"
      class="fixed inset-0 z-40 h-full w-full bg-transparent"
      aria-label={t("common.close")}
      onclick={closeMenu}
    ></button>
    <div
      role="menu"
      class="surface-floating absolute top-[calc(100%+0.25rem)] right-1 z-50 flex max-h-[calc(var(--visual-viewport-height)-var(--safe-area-top)-var(--mobile-topbar-h)-0.75rem)] w-floating-sm max-w-[calc(100vw-1rem)] flex-col overflow-hidden"
      data-mobile-menu
    >
      <div use:scrollEdgeFadeAction class="surface-floating-body min-h-0 overflow-y-auto">
        <button type="button" role="menuitem" class="menu-item" disabled={!tabs.canAddTab} onclick={newTab}>
          <span class="min-w-0 flex-1 truncate">{t("titleBar.tab.newTab")}</span>
        </button>
        <button type="button" role="menuitem" class="menu-item" onclick={fromMenu(() => onOpenTabs("new-group"))}>
          <span class="min-w-0 flex-1 truncate">{t("mobile.tabs.newTabGroup")}</span>
        </button>
        <button type="button" role="menuitem" class="menu-item" onclick={fromMenu(() => onOpenTabs("select"))}>
          <span class="min-w-0 flex-1 truncate">{t("mobile.tabs.selectTabs")}</span>
        </button>
        <button type="button" role="menuitem" class="menu-item" onclick={closeAllTabs}>
          <span class="min-w-0 flex-1 truncate">{t("mobile.tabs.closeAllTabs")}</span>
        </button>
        <div role="separator" class="menu-separator"></div>
        <!-- Temporary entry to replay the onboarding tour during development. -->
        <button type="button" role="menuitem" class="menu-item" onclick={fromMenu(onOpenHelp)}>
          <span class="min-w-0 flex-1 truncate">{t("titleBar.help")}</span>
        </button>
      </div>
    </div>
  {/if}
</header>
