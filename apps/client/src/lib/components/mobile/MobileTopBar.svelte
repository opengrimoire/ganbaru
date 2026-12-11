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
  import TriangleAlert from "@lucide/svelte/icons/triangle-alert";
  import { mobileCenteredPanelGeometry } from "$lib/mobile/layout";
  import PomodoroProgressRing from "$lib/components/pomodoro/PomodoroProgressRing.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { formatNumber } from "$lib/i18n/formatters";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { getWorkspaceTabs } from "$lib/stores/workspace-tabs.svelte";
  import { cn } from "$lib/utils";
  import { FLOATING_WIDTH } from "$lib/components/ui/floating-width";
  import { scrollEdgeFadeAction } from "$lib/utils/scroll-edge-fade";
  import { workspaceTabFullLabel, workspaceTabIcon } from "$lib/workspace-tabs/presentation";
  import type { SyncTriggerSummary } from "$lib/components/sync/devices/SyncDevicesControl.svelte";

  type PomodoroMenuComponent = typeof import("$lib/components/pomodoro/PomodoroMenuContent.svelte").default;
  type SyncDevicesControlComponent = typeof import("$lib/components/sync/devices/SyncDevicesControl.svelte").default;

  /**
   * The phone's one bar, shaped like a phone browser's: the active tab's address, which turns into the search field
   * when tapped, then a new tab button, the tab count that opens the tab switcher, and a menu with the tab actions and
   * the app's tools.
   */
  let {
    pomodoroTime,
    pomodoroActive,
    pomodoroRemainingSeconds,
    pomodoroTotalSeconds,
    pomodoroPaused,
    pomodoroPausedPulseAmount,
    pomodoroOpen,
    PomodoroMenuSurface,
    SyncDevicesControlSurface,
    SearchFieldSurface,
    TabIconSurface,
    searchFieldFailure,
    onRetrySearchField,
    quickNotesDisabled,
    musicDisabled,
    musicVisible,
    onTogglePomodoro,
    onClosePomodoro,
    onOpenQuickNotes,
    onOpenMusic,
    onOpenSettings,
    onOpenHelp,
    onOpenTabs,
  }: {
    pomodoroTime: string;
    pomodoroActive: boolean;
    pomodoroRemainingSeconds: number;
    pomodoroTotalSeconds: number;
    pomodoroPaused: boolean;
    pomodoroPausedPulseAmount: number;
    pomodoroOpen: boolean;
    PomodoroMenuSurface: PomodoroMenuComponent;
    SyncDevicesControlSurface: SyncDevicesControlComponent;
    /** The address field, or null until it loads. */
    SearchFieldSurface: MobileSearchFieldComponent | null;
    /** The tab icon with project icons, or null until it loads, when the place kind's icon stands in. */
    TabIconSurface: MobileTabIconComponent | null;
    /** Why the address field could not load, or null. */
    searchFieldFailure: string | null;
    onRetrySearchField: () => void;
    quickNotesDisabled: boolean;
    musicDisabled: boolean;
    musicVisible: boolean;
    onTogglePomodoro: () => void;
    onClosePomodoro: () => void;
    onOpenQuickNotes: () => void;
    onOpenMusic: () => void;
    onOpenSettings: () => void;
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

  let headerElement = $state<HTMLElement | null>(null);
  let menuButtonElement = $state<HTMLButtonElement | null>(null);
  let menuOpen = $state(false);
  let syncControl = $state<{ openFrom(anchor: HTMLElement): void } | null>(null);
  let syncSummary = $state<SyncTriggerSummary | undefined>();
  let pomodoroMenuStyle = $state("right:0;width:min(16rem,calc(100vw - 1rem))");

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
    onClosePomodoro();
    tabs.editAddress();
    editing = true;
  }

  function toggleMenu(): void {
    if (menuOpen) {
      closeMenu();
      return;
    }
    onClosePomodoro();
    menuOpen = true;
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

  function openSync(): void {
    closeMenu();
    onClosePomodoro();
    if (menuButtonElement) syncControl?.openFrom(menuButtonElement);
  }

  function rootPixelValue(property: string): number {
    const value = Number.parseFloat(getComputedStyle(document.documentElement).getPropertyValue(property));
    return Number.isFinite(value) ? Math.max(0, value) : 0;
  }

  function updatePomodoroMenuPosition(): void {
    if (!headerElement || !menuButtonElement) return;
    const triggerRect = menuButtonElement.getBoundingClientRect();
    const headerRect = headerElement.getBoundingClientRect();
    const visualViewport = window.visualViewport;
    const safeAreaLeft = rootPixelValue("--safe-area-left");
    const safeAreaRight = rootPixelValue("--safe-area-right");
    const geometry = mobileCenteredPanelGeometry({
      anchorLeft: triggerRect.left,
      anchorWidth: triggerRect.width,
      desiredWidth: FLOATING_WIDTH.sm,
      viewportLeft: (visualViewport?.offsetLeft ?? 0) + safeAreaLeft,
      viewportWidth: Math.max(0, (visualViewport?.width ?? window.innerWidth) - safeAreaLeft - safeAreaRight),
    });
    pomodoroMenuStyle = `left:${Math.round(geometry.left - headerRect.left)}px;width:${Math.round(geometry.width)}px`;
  }

  function togglePomodoro(): void {
    closeMenu();
    if (!pomodoroOpen) updatePomodoroMenuPosition();
    onTogglePomodoro();
  }

  $effect(() => {
    if (!pomodoroOpen) return;
    updatePomodoroMenuPosition();
    const visualViewport = window.visualViewport;
    window.addEventListener("resize", updatePomodoroMenuPosition);
    visualViewport?.addEventListener("resize", updatePomodoroMenuPosition);
    visualViewport?.addEventListener("scroll", updatePomodoroMenuPosition);
    return () => {
      window.removeEventListener("resize", updatePomodoroMenuPosition);
      visualViewport?.removeEventListener("resize", updatePomodoroMenuPosition);
      visualViewport?.removeEventListener("scroll", updatePomodoroMenuPosition);
    };
  });
</script>

<header
  bind:this={headerElement}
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
    bind:this={menuButtonElement}
    type="button"
    class={cn(chromeButtonClass, (menuOpen || pomodoroOpen) && "text-foreground")}
    aria-label={t("mobile.tabs.moreActions")}
    aria-haspopup="menu"
    aria-expanded={menuOpen}
    onclick={toggleMenu}
    data-mobile-menu-button
  >
    <span class={cn(chromeIconClass, "relative", (menuOpen || pomodoroOpen) && "bg-accent/70")}>
      <EllipsisVertical size={20} strokeWidth={1.8} aria-hidden="true" />
      {#if pomodoroActive}
        <!-- A running Pomodoro stays visible while its controls live in the menu. -->
        <span class="absolute -right-0.5 -bottom-0.5 rounded-full" style="background-color: var(--cal-bg);" aria-hidden="true">
          <PomodoroProgressRing
            active
            remainingSeconds={pomodoroRemainingSeconds}
            totalSeconds={pomodoroTotalSeconds}
            paused={pomodoroPaused}
            pausedPulseAmount={pomodoroPausedPulseAmount}
            size={11}
            trackClass="stroke-muted-foreground/35"
            progressClass="text-foreground/76 stroke-foreground/76"
          />
        </span>
      {/if}
    </span>
  </button>

  <SyncDevicesControlSurface
    bind:this={syncControl}
    bind:summary={syncSummary}
    platform="android"
    presentation="mobile"
    showTrigger={false}
    onOpened={onClosePomodoro}
  />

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
        <button
          type="button"
          role="menuitem"
          class="menu-item"
          aria-label={pomodoroActive ? t("titleBar.pomodoro.remaining", pomodoroTime) : t("titleBar.control.pomodoro")}
          onclick={togglePomodoro}
          data-mobile-pomodoro-trigger
        >
          <span class="min-w-0 flex-1 truncate">{t("titleBar.control.pomodoro")}</span>
          {#if pomodoroActive}
            <span class="shrink-0 text-xs text-muted-foreground tabular-nums">{pomodoroTime}</span>
          {/if}
          <PomodoroProgressRing
            active={pomodoroActive}
            remainingSeconds={pomodoroRemainingSeconds}
            totalSeconds={pomodoroTotalSeconds}
            paused={pomodoroPaused}
            pausedPulseAmount={pomodoroPausedPulseAmount}
            size={16}
            trackClass="stroke-muted-foreground/35"
            progressClass="text-foreground/76 stroke-foreground/76"
          />
        </button>
        <button
          type="button"
          role="menuitem"
          class="menu-item"
          disabled={quickNotesDisabled}
          onclick={fromMenu(onOpenQuickNotes)}
        >
          <span class="min-w-0 flex-1 truncate">{t("titleBar.control.quickNotes")}</span>
        </button>
        {#if musicVisible}
          <button
            type="button"
            role="menuitem"
            class="menu-item"
            disabled={musicDisabled}
            onclick={fromMenu(onOpenMusic)}
            data-mobile-music-trigger
          >
            <span class="min-w-0 flex-1 truncate">{t("titleBar.control.music")}</span>
          </button>
        {/if}
        <button type="button" role="menuitem" class="menu-item" onclick={openSync}>
          <span class="min-w-0 flex-1 truncate">{t("syncDevices.heading")}</span>
          {#if syncSummary && (syncSummary.offline || syncSummary.warning)}
            <span class="flex min-w-0 shrink items-center gap-1 text-xs text-muted-foreground">
              {#if syncSummary.warning}<TriangleAlert size={12} strokeWidth={2} class="shrink-0" aria-hidden="true" />{/if}
              {#if syncSummary.offline}<span class="truncate">{syncSummary.label}</span>{/if}
            </span>
          {/if}
        </button>
        <div role="separator" class="menu-separator"></div>
        <!-- Temporary entry to replay the onboarding tour during development. -->
        <button type="button" role="menuitem" class="menu-item" onclick={fromMenu(onOpenHelp)}>
          <span class="min-w-0 flex-1 truncate">{t("titleBar.help")}</span>
        </button>
        <button type="button" role="menuitem" class="menu-item" onclick={fromMenu(onOpenSettings)}>
          <span class="min-w-0 flex-1 truncate">{t("titleBar.control.settings")}</span>
        </button>
      </div>
    </div>
  {/if}

  {#if pomodoroOpen}
    <button
      type="button"
      class="fixed inset-0 z-40 h-full w-full bg-transparent"
      aria-label={t("common.close")}
      onclick={onClosePomodoro}
    ></button>
    <div
      role="menu"
      class="surface-floating absolute top-[calc(100%+0.25rem)] z-50 flex max-h-[calc(var(--visual-viewport-height)-var(--safe-area-top)-var(--mobile-topbar-h)-0.75rem)] flex-col overflow-hidden"
      style={pomodoroMenuStyle}
    >
      <div use:scrollEdgeFadeAction class="surface-floating-body min-h-0 overflow-y-auto">
        <PomodoroMenuSurface
          includeMusic={musicVisible}
          scheduledStart
          onDismiss={onClosePomodoro}
          onOpenMusic={onOpenMusic}
        />
      </div>
    </div>
  {/if}
</header>
