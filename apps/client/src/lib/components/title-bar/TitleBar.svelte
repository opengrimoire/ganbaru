<script lang="ts">
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { listen, type UnlistenFn } from "@tauri-apps/api/event";
  import { onMount, tick, untrack } from "svelte";
  import { clearAssetUrlCache } from "$lib/api/asset-url-cache";
  import { getPomodoro } from "$lib/stores/pomodoro.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import { getZoom } from "$lib/stores/zoom.svelte";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { getViewport } from "$lib/stores/viewport.svelte";
  import type { TitleBarControlId, TitleBarIconId } from "$lib/stores/preference-options";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { getWorkspaceTabs, type WorkspaceTabDetachBlock } from "$lib/stores/workspace-tabs.svelte";
  import type { View } from "$lib/navigation";
  import type { WorkspaceTab } from "$lib/workspace-tabs/model";
  import { workspaceTabGroupLabel } from "$lib/workspace-tabs/presentation";
  import { SPLIT_DIVIDER_SIZE, oppositeSplitOrientation, workspaceSplitArrangement, type WorkspaceSplitArea } from "$lib/workspace-tabs/split-layout";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import { FLOATING_WIDTH } from "$lib/components/ui/floating-width";
  import { getThemeEditor } from "$lib/stores/theme-editor.svelte";
  import { getOnboardingReplay } from "$lib/stores/onboarding-replay.svelte";
  import { getSettingsLauncher } from "$lib/stores/settings-launcher.svelte";
  import { getBenchmarkStatus } from "$lib/stores/benchmark-status.svelte";
  import type { StartupMemorySnapshot } from "$lib/diagnostics/memory-report";
  import type { SectionId } from "$lib/settings/types";
  import { formatShortcut } from "$lib/keyboard-shortcuts";
  import { resetLocalData } from "$lib/vault/state";
  import TitleBarOverlayHost from "./TitleBarOverlayHost.svelte";
  import TitleBarTabs from "./TitleBarTabs.svelte";
  import TitleBarIcons from "./TitleBarIcons.svelte";
  import { createTitleBarWindowController } from "./window-controller.svelte";
  import { createTitleBarTabWindowController } from "./tab-window-controller";
  import TitleBarMenus, { type TabMenuTarget, type TabSplitMenu } from "./TitleBarMenus.svelte";
  import {
    createTitleBarShortcutController,
    getAppCloseCoordinator,
  } from "./shortcut-controller.svelte";
  import TitleBarWindowControls from "./TitleBarWindowControls.svelte";
  import { flushQuickNoteEditors } from "$lib/quick-notes/persistence";
  import { flushBeforeWindowClose } from "$lib/windows/close-flush";
  import { MAIN_WINDOW_LABEL } from "$lib/windows/tab-windows";
  import { TITLE_BAR_SHORTCUTS } from "$lib/windows/title-bar-shortcuts";
  import { reportNotesHeldEditFailure } from "$lib/stores/notes/held-edit-notice.svelte";
  import { MUSIC_HOST_OPEN_EVENT } from "$lib/music/host-window";
  import { preloadQuickNotesInitialSnapshot } from "$lib/quick-notes/initial-snapshot";
  import { getQuickNotesLauncher } from "$lib/stores/quick-notes-launcher.svelte";
  import { quickNotesOpenApplies, startQuickNotesOpen, type QuickNotesOpenRequest, type TitleBarSurfaces } from "./quick-notes-open";

  let {
    shellStartupMs = null,
    startupMemorySnapshot = { status: "pending" },
    ensureBenchmarkOverlay = async () => {},
    splitArea = { width: 0, height: 0 },
  }: {
    shellStartupMs: number | null;
    startupMemorySnapshot: StartupMemorySnapshot;
    ensureBenchmarkOverlay?: () => Promise<void>;
    /** The area this window's split view shows in, which decides how a split can be arranged. */
    splitArea?: WorkspaceSplitArea;
  } = $props();

  /** The views that open as a modal from the title bar unless a tab shows them. */
  type ModalTabKind = Extract<View, "quickNotes" | "music">;

  const appWindow = getCurrentWindow();
  /** Whether this window hosts app-wide work such as Music playback; it hides instead of closing while others stay open. */
  const isHostWindow = appWindow.label === MAIN_WINDOW_LABEL;
  const tabs = getWorkspaceTabs();
  const pomodoro = getPomodoro();
  const theme = getTheme();
  const zoom = getZoom();
  const preferences = getPreferences();
  const viewport = getViewport();
  const { t } = getLocalization();
  const benchmarkStatus = getBenchmarkStatus();
  const appClose = getAppCloseCoordinator();

  let showCloseConfirm = $state(false);
  let showPomodoroMenu = $state(false);
  let showQuickNotes = $state(false);
  let showMusicPanel = $state(false);
  let showResetSequenceConfirm = $state(false);
  let showResetConfirm = $state(false);
  let showPerfMenu = $state(false);
  let showTitleBarMenu = $state(false);
  let showTabContextMenu = $state(false);
  let showUtilityOverflowMenu = $state(false);
  let showNotifications = $state(false);
  let titleBarMenuStyle = $state("");
  let tabContextMenuStyle = $state("");
  let tabContextId = $state<string | null>(null);
  let titleBarTabs: { handleWheel: (event: WheelEvent) => void; editGroup: (groupId: string) => void } | undefined;
  let titleBarIcons: { handleVolumeWheel: (event: WheelEvent) => void } | undefined;
  /** Empty title bar space after the tabs, whose end is as far right as a dragged tab may slide. */
  let tabTrackEnd: HTMLDivElement | undefined = $state();
  const settingsLauncher = getSettingsLauncher();
  const onboardingReplay = getOnboardingReplay();
  const quickNotesLauncher = getQuickNotesLauncher();
  const themeEditor = getThemeEditor();
  let perfPinned = $state(false);
  /** The Quick notes open waiting for its first snapshot. */
  let pendingQuickNotesOpen: QuickNotesOpenRequest | null = null;
  const lockedByBenchmark = $derived(benchmarkStatus.status !== "idle");


  function togglePerfMenu() {
    showPerfMenu = !showPerfMenu;
    showNotifications = false;
    showPomodoroMenu = false;
    showUtilityOverflowMenu = false;
    showQuickNotes = false;
    showMusicPanel = false;
  }

  function toggleTheme() {
    if (lockedByThemeEditor) return;
    showNotifications = false;
    showPomodoroMenu = false;
    showUtilityOverflowMenu = false;
    showQuickNotes = false;
    showMusicPanel = false;
    theme.toggle();
  }

  function toggleThemeFromShortcut() {
    if (lockedByThemeEditor) return;
    theme.toggle();
  }

  /** The surfaces that replace the Quick notes panel, as they stand now. */
  function openSurfaces(): TitleBarSurfaces {
    return {
      music: showMusicPanel,
      pomodoro: showPomodoroMenu,
      performance: showPerfMenu,
      titleBarMenu: showTitleBarMenu,
      tabContextMenu: showTabContextMenu,
      utilityOverflow: showUtilityOverflowMenu,
      themeQuickSwitcher: showThemeQuickSwitcher,
      notifications: showNotifications,
      settings: settingsLauncher.isOpen,
    };
  }

  /**
   * Opens Quick notes once its first snapshot is loaded, or closes it. A toggle while the snapshot loads cancels the
   * open, and so does opening another surface meanwhile.
   */
  async function toggleQuickNotes(): Promise<void> {
    if (showQuickNotes || pendingQuickNotesOpen) {
      pendingQuickNotesOpen = null;
      showQuickNotes = false;
      return;
    }
    await openQuickNotes();
  }

  /** This window's tab that shows a kind, the shown one first, or undefined. */
  function tabOfKind(kind: ModalTabKind): WorkspaceTab | undefined {
    const shown = [tabs.activeTab, tabs.partnerTab].find((tab) => tab?.location?.kind === kind);
    return shown ?? tabs.tabs.find((tab) => tab.location?.kind === kind);
  }

  /** Goes to this window's tab of a kind instead of opening its modal over it. Returns whether there is one. */
  function showTabOfKind(kind: ModalTabKind): boolean {
    const tab = tabOfKind(kind);
    if (!tab) return false;
    pendingQuickNotesOpen = null;
    showQuickNotes = false;
    showMusicPanel = false;
    showNotifications = false;
    showPomodoroMenu = false;
    showPerfMenu = false;
    showTitleBarMenu = false;
    showUtilityOverflowMenu = false;
    showThemeQuickSwitcher = false;
    settingsLauncher.close();
    tabs.activate(tab.id);
    return true;
  }

  // A tab that starts showing Quick notes or Music takes over from its modal, so neither shows twice.
  $effect(() => {
    const shownKinds = [tabs.activeTab.location?.kind, tabs.partnerTab?.location?.kind];
    if (showQuickNotes && shownKinds.includes("quickNotes")) showQuickNotes = false;
    if (showMusicPanel && shownKinds.includes("music")) showMusicPanel = false;
  });

  /**
   * Goes to the Quick notes tab, or opens the modal once its first snapshot is loaded, unless a toggle or another
   * surface cancels it meanwhile.
   */
  async function openQuickNotes(): Promise<void> {
    if (showTabOfKind("quickNotes")) return;
    const request = startQuickNotesOpen(openSurfaces());
    pendingQuickNotesOpen = request;
    try {
      await preloadQuickNotesInitialSnapshot();
    } catch (error: unknown) {
      console.warn("Quick notes preload failed", error);
    }
    const applies = quickNotesOpenApplies(pendingQuickNotesOpen, request, openSurfaces());
    if (pendingQuickNotesOpen === request) pendingQuickNotesOpen = null;
    if (!applies) return;
    showQuickNotes = true;
    showNotifications = false;
    showMusicPanel = false;
    showPomodoroMenu = false;
    showPerfMenu = false;
    showTitleBarMenu = false;
    showUtilityOverflowMenu = false;
    showThemeQuickSwitcher = false;
    settingsLauncher.close();
  }

  // A note opened from outside the title bar, such as by a reminder notification, needs the panel showing first. An
  // open that another surface cancels drops the request, so a later manual open does not jump to that note.
  $effect(() => {
    const request = quickNotesLauncher.request;
    if (!request) return;
    untrack(() => {
      if (showQuickNotes || pendingQuickNotesOpen) return;
      // A Quick notes tab takes the request once it shows.
      if (showTabOfKind("quickNotes")) return;
      void openQuickNotes().then(() => {
        if (!showQuickNotes) quickNotesLauncher.consume(request);
      });
    });
  });

  /** Goes to the Music tab, or opens the modal. */
  function openMusicPanel(): void {
    if (showTabOfKind("music")) return;
    showMusicPanel = true;
    showNotifications = false;
    showQuickNotes = false;
    showPomodoroMenu = false;
    showPerfMenu = false;
    showTitleBarMenu = false;
    showUtilityOverflowMenu = false;
    showThemeQuickSwitcher = false;
    settingsLauncher.close();
  }

  function toggleMusicPanel(): void {
    if (showMusicPanel) {
      showMusicPanel = false;
      return;
    }
    openMusicPanel();
  }

  function openNotifications(): void {
    showNotifications = true;
    showQuickNotes = false;
    showMusicPanel = false;
    showPomodoroMenu = false;
    showPerfMenu = false;
    showTitleBarMenu = false;
    showTabContextMenu = false;
    tabContextId = null;
    showUtilityOverflowMenu = false;
    showThemeQuickSwitcher = false;
    settingsLauncher.close();
  }

  /** Opens or closes the notifications list from its shortcut, where its button would work. */
  function toggleNotifications(): void {
    if (!isHostWindow || lockedByThemeEditor) return;
    if (showNotifications) showNotifications = false;
    else openNotifications();
  }

  async function raiseWithMusicPanel(): Promise<void> {
    openMusicPanel();
    try {
      await appWindow.show();
      await appWindow.unminimize();
      await appWindow.setFocus();
    } catch (error) {
      console.error("Failed to focus the window for Music:", error);
    }
  }

  onMount(() => {
    if (!isHostWindow) return;
    const unlisteners: UnlistenFn[] = [];
    let disposed = false;
    // The tray and other windows' Music panels both ask the window that shows Music video to come forward.
    for (const event of ["tray-music-open", MUSIC_HOST_OPEN_EVENT]) {
      void listen(event, () => {
        if (!disposed) void raiseWithMusicPanel();
      })
        .then((unlisten) => {
          if (disposed) unlisten();
          else unlisteners.push(unlisten);
        })
        .catch((error: unknown) => {
          console.error("Failed to listen for Music panel opens:", error);
        });
    }
    return () => {
      disposed = true;
      for (const unlisten of unlisteners) unlisten();
    };
  });

  let showThemeQuickSwitcher = $state(false);

  function openThemeQuickSwitcher() {
    if (lockedByThemeEditor) return;
    if (!perfPinned) showPerfMenu = false;
    showNotifications = false;
    settingsLauncher.close();
    showPomodoroMenu = false;
    showTitleBarMenu = false;
    showUtilityOverflowMenu = false;
    showQuickNotes = false;
    showMusicPanel = false;
    showThemeQuickSwitcher = true;
  }

  function openSettings(section?: SectionId) {
    showNotifications = false;
    showPomodoroMenu = false;
    showUtilityOverflowMenu = false;
    showQuickNotes = false;
    showMusicPanel = false;
    settingsLauncher.open(section);
  }

  async function confirmReset() {
    showResetConfirm = false;
    pomodoro.stopSession();
    clearAssetUrlCache();
    await resetLocalData();
  }

  function activateOverflowControl(id: TitleBarControlId) {
    if (overflowControlDisabled(id)) return;
    showNotifications = false;
    showPomodoroMenu = false;
    showUtilityOverflowMenu = false;
    if (id === "theme") {
      theme.toggle();
    } else if (id === "performance") {
      togglePerfMenu();
    } else if (id === "settings") {
      openSettings();
    }
  }


  function cancelClose() {
    showCloseConfirm = false;
    appClose.setConfirmationOpen(false);
  }


  // While the floating theme editor is open, the buttons that would navigate
  // away from or disrupt the edit session (theme toggle flips base; settings
  // modal reopens behind the panel) are disabled. Window controls,
  // pomodoro, and the diagnostics monitor stay live because they do not
  // interfere with the edit session.
  const lockedByThemeEditor = $derived(!!themeEditor.editingId);

  const windowController = createTitleBarWindowController({
    window: appWindow,
    otherOpenWindows: () => tabs.otherOpenWindows(),
    releaseWindow: () => tabs.releaseWindow(),
    dismissWindow: () => (isHostWindow ? appWindow.hide() : appWindow.destroy()),
    benchmarkLocked: () => lockedByBenchmark,
    resetConfirmationOpen: () => showResetSequenceConfirm || showResetConfirm,
    requestCloseConfirmation: () => {
      showCloseConfirm = true;
      appClose.setConfirmationOpen(true);
    },
    closeConfirmation: cancelClose,
    ensureBenchmarkOverlay: () => ensureBenchmarkOverlay(),
    beforeClose: async () => { await Promise.all([flushQuickNoteEditors(), flushBeforeWindowClose()]); },
    themeEditOpen: () => !!themeEditor.editingId,
    cancelThemeEdit: () => themeEditor.cancel(),
    reportError: (message, error) => {
      if (!reportNotesHeldEditFailure(error)) {
        console.error(message, error);
        return;
      }
      // A held Notes edit keeps the window open; the notice leads to the page, so the quit dialog steps aside.
      cancelClose();
    },
  });

  const handleClose = windowController.requestClose;
  const confirmClose = windowController.confirmClose;

  $effect(() => appClose.registerRequestHandler(handleClose));

  createTitleBarShortcutController({
    benchmarkLocked: () => lockedByBenchmark,
    themeEditorLocked: () => lockedByThemeEditor,
    ensureBenchmarkOverlay: () => ensureBenchmarkOverlay(),
    showResetSequenceConfirmation: () => { showResetSequenceConfirm = true; },
    closeOtherConfirmations: () => {
      showCloseConfirm = false;
      appClose.setConfirmationOpen(false);
      showResetConfirm = false;
    },
    requestClose: handleClose,
    toggleTheme: toggleThemeFromShortcut,
    openThemeSwitcher: openThemeQuickSwitcher,
    zoomIn: () => zoom.zoomIn(),
    zoomOut: () => zoom.zoomOut(),
    resetZoom: () => zoom.reset(),
    toggleMusic: toggleMusicPanel,
    toggleQuickNotes: () => { void toggleQuickNotes(); },
    toggleNotifications,
    toggleDiagnostics: togglePerfMenu,
    openShortcutHelp: () => { if (!lockedByThemeEditor) openSettings("shortcuts"); },
  });

  const tabWindowController = createTitleBarTabWindowController({
    contextTabId: () => tabContextId,
    closeContextMenu: () => {
      showTabContextMenu = false;
      tabContextId = null;
    },
    tabs,
    reportError: (message, error) => {
      if (!reportNotesHeldEditFailure(error)) console.error(message, error);
    },
  });

  const titleBarControlOptions: { id: Extract<TitleBarControlId, TitleBarIconId>; label: () => string; shortcut?: string }[] = [
    { id: "pomodoro", label: () => t("titleBar.control.pomodoro") },
    { id: "music", label: () => t("titleBar.control.music"), shortcut: TITLE_BAR_SHORTCUTS.music },
    { id: "theme", label: () => t("titleBar.control.theme"), shortcut: TITLE_BAR_SHORTCUTS.themeToggle },
    { id: "performance", label: () => t("titleBar.control.performance"), shortcut: TITLE_BAR_SHORTCUTS.diagnostics },
    { id: "notifications", label: () => t("titleBar.control.notifications"), shortcut: TITLE_BAR_SHORTCUTS.notifications },
    { id: "settings", label: () => t("titleBar.control.settings"), shortcut: TITLE_BAR_SHORTCUTS.settings },
  ];
  /** The icons that can be hidden, in the order the title bar shows them. */
  const titleBarControls = $derived(
    preferences.titleBarOrder.flatMap((id) => titleBarControlOptions.filter((control) => control.id === id)),
  );

  const TITLE_BAR_MENU_MAX_WIDTH = FLOATING_WIDTH.lg;
  const TAB_CONTEXT_MENU_MAX_WIDTH = 260;
  const MENU_EDGE_GAP = 8;
  const themeEditorLockedControlIds = new Set<TitleBarControlId>([
    "theme",
    "notifications",
    "settings",
  ]);
  const TITLE_BAR_ICON_COLOR_CLASS = "text-foreground/68 dark:text-white/76";
  const TITLE_BAR_ICON_STROKE_CLASS = "stroke-foreground/68 dark:stroke-white/76";
  const TITLE_BAR_ICON_STROKE_WIDTH = 1.5;
  const TITLE_BAR_ICON_SIZE = 14;

  const compactOverflowIds = $derived.by(() => {
    const ids = new Set<TitleBarControlId>();
    if (viewport.below("regular")) {
      ids.add("theme");
      ids.add("performance");
    }
    return ids;
  });
  const overflowActionControls = $derived(
    titleBarControls.filter((control) => preferences.titleBarVisibility[control.id] && compactOverflowIds.has(control.id)),
  );
  function titleBarControlVisible(id: TitleBarControlId): boolean {
    return preferences.titleBarVisibility[id] && !compactOverflowIds.has(id);
  }

  function overflowControlDisabled(id: TitleBarControlId): boolean {
    return lockedByThemeEditor && themeEditorLockedControlIds.has(id);
  }



  function handleModalKeydown(e: KeyboardEvent) {
    if (showPomodoroMenu && e.key === "Escape") {
      showPomodoroMenu = false;
      return;
    }

    if (showUtilityOverflowMenu && e.key === "Escape") {
      showUtilityOverflowMenu = false;
      return;
    }

    if (showNotifications && e.key === "Escape") {
      showNotifications = false;
      return;
    }

    if (showTabContextMenu && e.key === "Escape") {
      showTabContextMenu = false;
      tabContextId = null;
      return;
    }

    if (showTitleBarMenu && e.key === "Escape") {
      showTitleBarMenu = false;
      return;
    }

    if (showPerfMenu && e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      showPerfMenu = false;
      return;
    }
  }


  function openTitleBarMenu(e: MouseEvent) {
    e.preventDefault();
    e.stopPropagation();
    showNotifications = false;
    showPomodoroMenu = false;
    showQuickNotes = false;
    showMusicPanel = false;
    showTabContextMenu = false;
    tabContextId = null;

    const left = Math.min(
      Math.max(MENU_EDGE_GAP, e.clientX),
      Math.max(MENU_EDGE_GAP, window.innerWidth - FLOATING_WIDTH.sm - MENU_EDGE_GAP),
    );
    const top = Math.max(MENU_EDGE_GAP, e.clientY);
    titleBarMenuStyle = [
      `left: ${left}px`,
      `top: ${top}px`,
      "width: max-content",
      `min-width: ${FLOATING_WIDTH.sm}px`,
      `max-width: min(${TITLE_BAR_MENU_MAX_WIDTH}px, calc(100vw - ${MENU_EDGE_GAP * 2}px))`,
      `max-height: calc(100vh - ${top + MENU_EDGE_GAP}px)`,
    ].join("; ");
    showTitleBarMenu = true;
  }

  function openTabContextMenu(e: MouseEvent, tabId: string) {
    e.preventDefault();
    e.stopPropagation();
    showNotifications = false;
    showPomodoroMenu = false;
    showQuickNotes = false;
    showMusicPanel = false;
    showTitleBarMenu = false;
    showUtilityOverflowMenu = false;
    showTabContextMenu = true;
    tabContextId = tabId;

    const left = Math.min(
      Math.max(MENU_EDGE_GAP, e.clientX),
      Math.max(MENU_EDGE_GAP, window.innerWidth - TAB_CONTEXT_MENU_MAX_WIDTH - MENU_EDGE_GAP),
    );
    const top = Math.max(MENU_EDGE_GAP, e.clientY);
    tabContextMenuStyle = [
      `left: ${left}px`,
      `top: ${top}px`,
      "width: max-content",
      "min-width: 196px",
      `max-width: min(${TAB_CONTEXT_MENU_MAX_WIDTH}px, calc(100vw - ${MENU_EDGE_GAP * 2}px))`,
      `max-height: calc(100vh - ${MENU_EDGE_GAP * 2}px)`,
    ].join("; ");
  }


  function runTabContextAction(action: (tabId: string) => void): void {
    const tabId = tabContextId;
    showTabContextMenu = false;
    tabContextId = null;
    if (tabId) action(tabId);
  }

  const contextDetachBlock = $derived<WorkspaceTabDetachBlock | null>(tabContextId ? tabs.detachBlock(tabContextId) : null);

  /**
   * A tab in a split arranges that split. The active tab opens a new tab beside it, and any other tab can show
   * beside the active one.
   */
  const contextSplitMenu = $derived.by((): TabSplitMenu | null => {
    const id = tabContextId;
    if (!id) return null;
    const split = tabs.splitOf(id);
    if (split) {
      const arrangement = workspaceSplitArrangement(split.orientation, splitArea, SPLIT_DIVIDER_SIZE);
      return {
        kind: "arrange",
        orientation: arrangement.orientation,
        turnBlockReason: arrangement.canTurn ? null : t("titleBar.split.noRoomBlocked"),
      };
    }
    if (id === tabs.activeTabId) {
      return { kind: "open-new", blockReason: tabs.canAddTab ? null : t("titleBar.split.tabLimitBlocked") };
    }
    return tabs.canOpenInSplit(id) ? { kind: "open" } : null;
  });

  /** The tabs Close other tabs closes: every other tab but the pinned ones, as in a browser. */
  function otherTabIds(id: string): string[] {
    return tabs.tabs.filter((tab) => tab.id !== id && !tab.pinned).map((tab) => tab.id);
  }

  /** The tabs Close tabs to the right closes, which leaves pinned tabs open. */
  function unpinnedTabIdsAfter(id: string): string[] {
    const after = new Set(tabs.tabIdsAfter(id));
    return tabs.tabs.filter((tab) => after.has(tab.id) && !tab.pinned).map((tab) => tab.id);
  }

  /** What the tab context menu needs to know about the tab it opened on. */
  const contextTabTarget = $derived.by((): TabMenuTarget | null => {
    const id = tabContextId;
    const tab = id ? tabs.tabs.find((candidate) => candidate.id === id) : undefined;
    if (!tab) return null;
    return {
      pinned: tab.pinned,
      grouped: tab.groupId !== null,
      canReload: tab.location !== null,
      canAddTab: tabs.canAddTab,
      canCloseOthers: otherTabIds(tab.id).length > 0,
      canCloseToRight: unpinnedTabIdsAfter(tab.id).length > 0,
      otherGroups: tabs.groups
        .filter((group) => group.id !== tab.groupId)
        .map((group) => ({ id: group.id, label: workspaceTabGroupLabel(group, t), color: group.color })),
    };
  });

  /** Put the tab in a new group and name it right away, as a browser does. */
  async function addTabToNewGroup(id: string): Promise<void> {
    const groupId = tabs.createGroup(id);
    if (!groupId) return;
    await tick();
    titleBarTabs?.editGroup(groupId);
  }

  function toggleTitleBarControl(id: TitleBarControlId) {
    preferences.toggleTitleBarControl(id);
    showTitleBarMenu = false;
  }

</script>

<svelte:window onkeydown={handleModalKeydown} />


<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  data-tauri-drag-region
  class="app-title-bar flex w-full shrink-0 select-none items-center bg-sidebar"
  style="height: var(--titlebar-h);"
  onwheel={(event) => titleBarTabs?.handleWheel(event)}
  oncontextmenu={openTitleBarMenu}
>
  <TitleBarTabs
    bind:this={titleBarTabs}
    pomodoroMenuOpen={showPomodoroMenu}
    onVolumeWheel={(event) => titleBarIcons?.handleVolumeWheel(event)}
    onOpenContextMenu={openTabContextMenu}
    trackEnd={tabTrackEnd}
  />

  <!-- Draggable spacer, kept wide enough to grab the window when tabs fill the bar -->
  <div bind:this={tabTrackEnd} data-tauri-drag-region class="min-w-8 flex-1 self-stretch"></div>

  <!-- Utility buttons -->
  <TitleBarIcons
    bind:this={titleBarIcons}
    order={preferences.titleBarOrder}
    controlVisible={titleBarControlVisible}
    notificationsAvailable={isHostWindow}
    quickNotesOpen={showQuickNotes}
    musicPanelOpen={showMusicPanel}
    themeIsDark={theme.isDark}
    {lockedByThemeEditor}
    bind:showPomodoroMenu
    bind:showNotifications
    bind:showOverflow={showUtilityOverflowMenu}
    overflowControls={overflowActionControls.map((control) => ({
      id: control.id,
      label: control.label(),
      disabled: overflowControlDisabled(control.id),
    }))}
    onReorder={preferences.setTitleBarOrder}
    onMenuOpened={() => {
      showNotifications = false;
      showPerfMenu = false;
      showTitleBarMenu = false;
      showUtilityOverflowMenu = false;
      showQuickNotes = false;
      showMusicPanel = false;
    }}
    onToggleQuickNotes={() => { void toggleQuickNotes(); }}
    onToggleMusic={toggleMusicPanel}
    onToggleTheme={toggleTheme}
    onTogglePerformance={togglePerfMenu}
    onOpenSettings={() => openSettings()}
    onOpenHelp={() => onboardingReplay.open()}
    onNotificationsOpened={openNotifications}
    onActivateOverflow={activateOverflowControl}
    onOverflowOpened={() => {
      showNotifications = false;
      showPomodoroMenu = false;
      showPerfMenu = false;
      showQuickNotes = false;
      showMusicPanel = false;
    }}
  />

  <TitleBarWindowControls
    isMaximized={windowController.isMaximized}
    {lockedByBenchmark}
    onMinimize={() => { void appWindow.minimize(); }}
    onToggleMaximize={() => { void appWindow.toggleMaximize(); }}
    onClose={() => { void handleClose(); }}
  />
</div>

<TitleBarOverlayHost
  bind:showPerformance={showPerfMenu}
  bind:performancePinned={perfPinned}
  bind:showThemeQuickSwitcher
  bind:showQuickNotes
  bind:showMusic={showMusicPanel}
  {shellStartupMs}
  {startupMemorySnapshot}
  {ensureBenchmarkOverlay}
/>

<TitleBarMenus
  bind:showTabContextMenu
  bind:tabContextId
  {tabContextMenuStyle}
  moveToNewWindowBlock={contextDetachBlock}
  tabTarget={contextTabTarget}
  canReopenTab={tabs.closed.length > 0}
  splitMenu={contextSplitMenu}
  bind:showTitleBarMenu
  {titleBarMenuStyle}
  controls={titleBarControls.filter((control) => isHostWindow || control.id !== "notifications").map((control) => ({
    id: control.id,
    label: control.label(),
    shortcut: control.shortcut,
  }))}
  onNewTabToRight={() => runTabContextAction((id) => tabs.newTab({ afterId: id }))}
  onAddToNewGroup={() => runTabContextAction((id) => void addTabToNewGroup(id))}
  onAddToGroup={(groupId) => runTabContextAction((id) => tabs.setGroup(id, groupId))}
  onRemoveFromGroup={() => runTabContextAction((id) => tabs.setGroup(id, null))}
  onMoveToNewWindow={tabWindowController.moveToNewWindow}
  onReload={() => runTabContextAction((id) => tabs.reload(id))}
  onDuplicate={() => runTabContextAction((id) => tabs.duplicate(id))}
  onTogglePin={() => runTabContextAction((id) => tabs.setPinned(id, !tabs.tabs.find((tab) => tab.id === id)?.pinned))}
  onCloseTab={() => runTabContextAction((id) => tabs.close(id))}
  onCloseOtherTabs={() => runTabContextAction((id) => tabs.closeMany(otherTabIds(id)))}
  onCloseTabsToRight={() => runTabContextAction((id) => tabs.closeMany(unpinnedTabIdsAfter(id)))}
  onReopenTab={() => runTabContextAction(() => tabs.reopen())}
  onOpenInSplit={() => runTabContextAction((id) => tabs.openInSplit(id))}
  onOpenNewInSplit={() => runTabContextAction(() => tabs.openNewInSplit())}
  onUnsplit={() => runTabContextAction((id) => tabs.unsplit(id))}
  onCloseSplitSide={(side) => runTabContextAction((id) => tabs.closeSplitSide(id, side))}
  onTurnSplit={() => {
    const menu = contextSplitMenu;
    if (menu?.kind !== "arrange") return;
    runTabContextAction((id) => tabs.setSplitOrientation(id, oppositeSplitOrientation(menu.orientation)));
  }}
  onSwapSplit={() => runTabContextAction((id) => tabs.swapSplit(id))}
  onToggleControl={toggleTitleBarControl}
/>

{#if showResetSequenceConfirm}
  <ConfirmDialog
    title={t("titleBar.resetSequenceTitle")}
    message={t("titleBar.resetSequenceMessage")}
    confirmLabel={t("titleBar.resetSequenceConfirm")}
    cancelLabel={t("common.cancel")}
    onConfirm={() => {
      showResetSequenceConfirm = false;
      showResetConfirm = true;
    }}
    onCancel={() => { showResetSequenceConfirm = false; }}
  />
{/if}

{#if showResetConfirm}
  <ConfirmDialog
    title={t("titleBar.resetDatabaseTitle")}
    message={t("titleBar.resetDatabaseMessage")}
    confirmLabel={t("titleBar.resetDatabaseConfirm")}
    cancelLabel={t("common.cancel")}
    onConfirm={confirmReset}
    onCancel={() => { showResetConfirm = false; }}
  />
{/if}

{#if showCloseConfirm}
  <ConfirmDialog
    title={t("titleBar.closeAppTitle")}
    message={t("titleBar.closeAppMessage")}
    confirmLabel={t("titleBar.closeAnyway")}
    cancelLabel={t("titleBar.stay")}
    onConfirm={confirmClose}
    onCancel={cancelClose}
  />
{/if}
