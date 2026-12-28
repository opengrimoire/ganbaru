<script lang="ts">
  import { onBackButtonPress } from "@tauri-apps/api/app";
  import { onMount, untrack } from "svelte";
  import { notesHeldEditNotice, reportNotesHeldEditFailure } from "$lib/stores/notes/held-edit-notice.svelte";
  import MobileTopBar, { type MobileSearchFieldComponent } from "$lib/components/mobile/MobileTopBar.svelte";
  import MobileBreakScreen from "$lib/components/mobile/MobileBreakScreen.svelte";
  import MobileBottomBar, { type MobileBarDestination } from "$lib/components/mobile/MobileBottomBar.svelte";
  import MobileNotifications from "$lib/components/mobile/MobileNotifications.svelte";
  import MobilePomodoroMenu from "$lib/components/mobile/MobilePomodoroMenu.svelte";
  import MobilePomodoroTrigger from "$lib/components/mobile/MobilePomodoroTrigger.svelte";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import ConfirmationHost from "$lib/components/ui/ConfirmationHost.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import MobileKeptPlace from "$lib/components/mobile/MobileKeptPlace.svelte";
  import MobileSideDrawer from "$lib/components/mobile/MobileSideDrawer.svelte";
  import { ensureDbUrl } from "$lib/api/db";
  import { startJobTimers } from "$lib/api/job-timers";
  import { setSyncForeground } from "$lib/api/sync";
  import { savePhoneNotificationLabels } from "$lib/api/notifications";
  import { buildPhoneLabels } from "$lib/notifications/phone-labels";
  import { takeViewSnapshot } from "$lib/api/view-snapshot";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import {
    MobileBackListenerController,
    resolveMobileBackAction,
    type MobileSection,
  } from "$lib/mobile/back";
  import {
    classifyLoadFailure,
    recoverLoadFailure,
    type LoadFailure,
  } from "$lib/module-load-recovery";
  import { isTextEntryElement, revealFocusedTextEntry } from "$lib/mobile/keyboard";
  import { provideSideDrawers } from "$lib/mobile/side-drawers.svelte";
  import { watchPageActivity } from "$lib/mobile/page-activity";
  import { getMobileTabPreviews, showsUncovered, viewSnapshotRegion } from "$lib/mobile/tab-previews.svelte";
  import { listenForMemoryTrims, MemoryTrim, runAtIdle } from "$lib/mobile/memory-trim.svelte";
  import { createDeferredWorkspaceLocationAdapter } from "$lib/mobile/workspace-location.svelte";
  import { MobilePersistenceLifecycleController } from "$lib/mobile/persistence-lifecycle";
  import { browserIdleScheduler, DeferredSurfaceQueue, watchInteractionHolds } from "$lib/mobile/deferred-surfaces";
  import { fingerprintOf, localDayFingerprint, ResumeReconcileGate } from "$lib/mobile/resume-gate";
  import { readMobileProjectPictures, saveMobileProjectPictures, type MobileProjectPicture } from "$lib/mobile/project-pictures";
  import { mobileProjectsStartSettled, mobileWorkspaceSurface, type MobileProjectContentState } from "$lib/mobile/project-content";
  import { MOBILE_KEPT_PLACE_LIMIT, isMobileKeptPlace, nextMobilePlaces, type MobileKeptPlaceName, type MobilePlaceEntry } from "$lib/mobile/kept-places";
  import { availableAppViews, type View } from "$lib/navigation";
  import { breakScreenShown, breakScreenView } from "$lib/pomodoro/break-screen";
  import type { FocusIntent } from "$lib/pomodoro/native-focus";
  import { keepProjectPicturesReady, useReadyProjectPictures } from "$lib/projects/ready-pictures.svelte";
  import { BUILD_PLATFORM, BUILD_PLATFORM_PROFILE, platformHasCapability } from "$lib/platform";
  import { flushQuickNoteEditors } from "$lib/quick-notes/persistence";
  import { getQuickNotesLauncher } from "$lib/stores/quick-notes-launcher.svelte";
  import { getCalendar } from "$lib/stores/calendar.svelte";
  import { getCalendars } from "$lib/stores/calendars.svelte";
  import { getNavigation } from "$lib/stores/navigation.svelte";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { getPomodoro } from "$lib/stores/pomodoro.svelte";
  import { getMobileCalendarPomodoro } from "$lib/stores/mobile-calendar-pomodoro.svelte";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import { getViewport, setKeyboardBottomChrome } from "$lib/stores/viewport.svelte";
  import { getWorkspaceTabs } from "$lib/stores/workspace-tabs.svelte";
  import { getSettingsLauncher } from "$lib/stores/settings-launcher.svelte";
  import { getOnboardingReplay } from "$lib/stores/onboarding-replay.svelte";
  import { getSharedScopes } from "$lib/stores/shared-scopes.svelte";
  import { mark as perfMark } from "$lib/stores/perf-log.svelte";
  import { getZoom } from "$lib/stores/zoom.svelte";
  import { requireActiveVaultIdentity } from "$lib/vault/active-vault";
  import { flushConfig } from "$lib/vault/config";
  import { sameTabLocation, tabProjectIds } from "$lib/workspace-tabs/model";
  import { workspaceTabIconProjectId } from "$lib/workspace-tabs/presentation";

  type CalendarComponent = typeof import("$lib/components/calendar/CalendarView.svelte").default;
  type ProjectsComponent = typeof import("$lib/components/projects/ProjectsView.svelte").default;
  type NotesComponent = typeof import("$lib/components/notes/NotesView.svelte").default;
  type ChatComponent = typeof import("$lib/components/chat/ChatWorkspace.svelte").default;
  type QuickNotesComponent = typeof import("$lib/components/quick-notes/QuickNotesPanel.svelte").default;
  type NotificationsPanelComponent = typeof import("$lib/components/notifications/NotificationsPanel.svelte").default;
  type NotificationsStore = ReturnType<typeof import("$lib/stores/notifications.svelte").getNotifications>;
  type SettingsComponent = typeof import("$lib/components/settings/SettingsModal.svelte").default;
  type MusicComponent = typeof import("$lib/components/music/MusicPanel.svelte").default;
  type MusicPlaybackHostComponent = typeof import("$lib/components/music/MusicPlaybackHost.svelte").default;
  type MusicSoundscapeCoordinatorComponent = typeof import("$lib/components/music/soundscape/MusicSoundscapeCoordinator.svelte").default;
  type PomodoroMenuComponent = typeof import("$lib/components/pomodoro/PomodoroMenuContent.svelte").default;
  type SyncDevicesControlComponent = typeof import("$lib/components/sync/devices/SyncDevicesControl.svelte").default;
  type SyncTriggerSummary = import("$lib/components/sync/devices/SyncDevicesControl.svelte").SyncTriggerSummary;
  type TabSwitcherComponent = typeof import("$lib/components/mobile/MobileTabSwitcher.svelte").default;
  type ProjectViewComponents = import("$lib/components/projects/view-components").ProjectViewComponents;
  type ProjectSetupComponent = typeof import("$lib/components/projects/ProjectSetup.svelte").default;
  type ProjectViewSwitcherComponent = typeof import("$lib/components/projects/ProjectMobileViewSwitcher.svelte").default;
  type WorkspaceLocationAdapter = import("$lib/stores/workspace-tabs.svelte").WorkspaceLocationAdapter;
  type ProjectsStore = ReturnType<typeof import("$lib/stores/projects.svelte").getProjects>;
  type NotesStore = ReturnType<typeof import("$lib/stores/notes.svelte").getNotes>;
  type DeferredSurface = Exclude<View, "calendar"> | "settings" | "quickNotes" | "music" | "notifications";
  /** A page the bar opens above itself, over the section, which stays mounted behind it. */
  type MobilePage = "quickNotes" | "music" | "notifications" | "settings";
  interface CalendarNotificationScheduler {
    reconcile(): Promise<void>;
    takeAction(): Promise<string | null>;
  }
  interface QuickNoteReminderScheduler {
    reconcile(): Promise<void>;
    takeAction(): Promise<string | null>;
  }
  interface PomodoroScheduleScheduler {
    reconcile(): Promise<void>;
  }

  /** Longest the tab switcher waits for the copy of the page it covers. */
  const TAB_PREVIEW_TIMEOUT_MS = 250;
  /** Longest a copy of a page at rest may take, which nothing waits for, so a slow phone still keeps it. */
  const TAB_PREVIEW_REST_TIMEOUT_MS = 2000;
  /** How long a page rests after it opens or the person touches it before it is copied, so a swipe to the tabs finds it current. */
  const TAB_PREVIEW_REST_MS = 300;
  /** How long a page stays on one place before it is copied again, so content that loads slowly is on it. */
  const TAB_PREVIEW_SETTLE_MS = 1200;

  perfMark("boot.mobile-shell-script");

  const nav = getNavigation();
  const viewport = getViewport();
  const theme = getTheme();
  const tabPreviews = getMobileTabPreviews();
  const settingsLauncher = getSettingsLauncher();
  const onboardingReplay = getOnboardingReplay();
  const sharedScopes = getSharedScopes();
  const calendar = getCalendar();
  const calendars = getCalendars();
  const pomodoro = getPomodoro();
  const mobileBackStack = getMobileBackStack();
  const zoom = getZoom();
  zoom.reapply();
  const localization = getLocalization();
  const preferences = getPreferences();
  const { t } = localization;
  const androidSystemBackAvailable = platformHasCapability(
    BUILD_PLATFORM_PROFILE,
    "system.android-back",
  );
  const musicAvailable = platformHasCapability(BUILD_PLATFORM_PROFILE, "view.music");
  const soundscapesAvailable = platformHasCapability(BUILD_PLATFORM_PROFILE, "music.soundscapes");

  /** The Calendar Pomodoro square the open Pomodoro menu sits beside, or null while the menu is closed. */
  let pomodoroAnchor = $state<HTMLElement | null>(null);
  /** The bar's section: the Calendar on its own, or Projects with the tab workspace. */
  let section = $state<MobileSection>("calendar");
  let page = $state<MobilePage | null>(null);
  let loadError = $state<LoadFailure | null>(null);
  let backendReady = $state(false);
  let initializingWorkspace = $state(false);
  let CalendarSurface = $state<CalendarComponent | null>(null);
  let ProjectsSurface = $state<ProjectsComponent | null>(null);
  let NotesSurface = $state<NotesComponent | null>(null);
  let ChatSurface = $state<ChatComponent | null>(null);
  let ProjectViewSwitcherSurface = $state<ProjectViewSwitcherComponent | null>(null);
  let projectsStore = $state.raw<ProjectsStore | null>(null);
  let QuickNotesSurface = $state<QuickNotesComponent | null>(null);
  let SettingsSurface = $state<SettingsComponent | null>(null);
  let MusicSurface = $state<MusicComponent | null>(null);
  let MusicPlaybackHostSurface = $state<MusicPlaybackHostComponent | null>(null);
  let MusicSoundscapeCoordinatorSurface = $state<MusicSoundscapeCoordinatorComponent | null>(null);
  let musicPanelMounted = $state(false);
  let PomodoroMenuSurface = $state<PomodoroMenuComponent | null>(null);
  let NotificationsPanelSurface = $state<NotificationsPanelComponent | null>(null);
  let notificationsStore = $state.raw<NotificationsStore | null>(null);
  let SyncDevicesControlSurface = $state<SyncDevicesControlComponent | null>(null);
  let syncControl = $state<{ openFrom(anchor: HTMLElement): void } | null>(null);
  let syncSummary = $state<SyncTriggerSummary | undefined>();
  let syncOpen = $state(false);
  let notesStore = $state.raw<NotesStore | null>(null);
  let notesSurfaceMounted = $state(false);
  let projectViewComponents = $state.raw<ProjectViewComponents | null>(null);
  let ProjectSetupSurface = $state<ProjectSetupComponent | null>(null);
  /** The projects screen opened and has not finished, so a save that stops halfway keeps what the person typed. */
  let projectSetupStarted = $state(false);
  let deferredLoadErrors = $state<Partial<Record<DeferredSurface, LoadFailure>>>({});
  const deferredSurfaces = new DeferredSurfaceQueue<DeferredSurface>({
    load: prepareDeferredSurfaceNow,
    isReady: deferredSurfaceReady,
    idle: browserIdleScheduler(),
    onPrepared: (surface) => {
      if (!mobileAppDisposed) perfMark(`boot.mobile-${surface}-ready`);
    },
    onFailed: (surface, error) => {
      if (mobileAppDisposed) return;
      deferredLoadErrors[surface] = classifyLoadFailure(error);
      console.error(`Failed to prepare the mobile ${surface} surface`, error);
    },
    onDrained: () => {
      if (!mobileAppDisposed) perfMark("boot.mobile-standard-surfaces-ready");
    },
  });
  let deferredPreparationStarted = false;
  /** Reconcile work a return to the foreground repeats only when its inputs changed or a while has passed. */
  const resumeGate = new ResumeReconcileGate<
    "calendarNotifications" | "quickNoteReminders" | "focusSchedule" | "distractionsCopy" | "distractionsUsage"
  >();
  let mobileAppDisposed = false;
  let stopMusicPreload = (): void => undefined;
  let stopNotifications = (): void => undefined;
  let removePomodoroBackLayer = (): void => undefined;

  let removePageBackLayer = (): void => undefined;
  let calendarNotificationScheduler = $state.raw<CalendarNotificationScheduler | null>(null);
  let calendarNotificationSchedulerLoad: Promise<void> | null = null;
  let calendarNotificationSchedulerDisposed = false;
  let pomodoroScheduleScheduler = $state.raw<PomodoroScheduleScheduler | null>(null);
  let quickNoteReminderScheduler = $state.raw<QuickNoteReminderScheduler | null>(null);
  /** Stops reconciling Android reminder alarms on Quick notes changes. */
  let stopQuickNoteReminderWatch: (() => void) | null = null;
  /**
   * The tab switcher, the end side drawer. Its button keeps it closed while the page it covers is copied; a swipe opens
   * it at once, since the page was copied each time it came to rest.
   */
  let tabSwitcher = $state<"closed" | "opening" | "open">("closed");
  const sideDrawers = provideSideDrawers();
  let drawerPageElement = $state<HTMLElement | null>(null);
  let shellElement = $state<HTMLElement | null>(null);
  let sectionElement = $state<HTMLElement | null>(null);
  let TabSwitcherSurface = $state<TabSwitcherComponent | null>(null);
  let SearchFieldSurface = $state<MobileSearchFieldComponent | null>(null);
  /** The top bar's search field is open, with its results page over the view. */
  let searchShown = $state(false);
  let searchFieldFailure = $state<string | null>(null);
  let markBackendReady = (): void => undefined;
  /** Settles once the database is ready, so restoring a tab never loads a store before it. */
  const backendReadyOnce = new Promise<void>((resolve) => {
    markBackendReady = resolve;
  });

  const workspaceTabs = getWorkspaceTabs();
  workspaceTabs.connect({
    adapter: createDeferredWorkspaceLocationAdapter(loadWorkspaceLocationAdapter),
    // Closing every tab leaves a new tab, as a phone browser does, and Back from the first tab leaves the app.
    requestWindowClose: () => undefined,
    emptyWindow: "new-tab",
    // The bar's Calendar section is the only place for the Calendar, so nobody looks for their events in two places.
    tabKinds: availableAppViews().filter((view) => view !== "calendar"),
    showOutsideTabs: () => showSection("calendar"),
    interceptNewTab: () => {
      if (!projectSetupShown || sharedScopes.roots.length > 0) return false;
      showSection("projects");
      return true;
    },
  });

  const vaultId = requireActiveVaultIdentity();
  const keptProjectPictures = readMobileProjectPictures(vaultId);

  /** A project's picture as the store has it, or as the last run left it until the store loads. */
  function projectPicture(projectId: string | null): MobileProjectPicture | null {
    if (projectId === null) return null;
    if (projectsStore?.loaded) return projectsStore.projectById(projectId) ?? null;
    return keptProjectPictures.find((picture) => picture.id === projectId) ?? null;
  }

  /** The project whose picture starts the top bar. */
  const topBarProject = $derived(projectPicture(workspaceTabIconProjectId(workspaceTabs.activeTab)));

  // The top bar's picture is known from the last run, so it loads before the store names the others.
  const firstProject = untrack(() => topBarProject);
  if (firstProject) void keepProjectPicturesReady([firstProject]);
  useReadyProjectPictures(() => projectsStore?.loaded ? [...projectsStore.groups, ...projectsStore.projects] : null);

  $effect(() => {
    if (!projectsStore?.loaded) return;
    saveMobileProjectPictures(vaultId, tabProjectIds(workspaceTabs.tabs).map(projectPicture).filter((picture) => picture !== null));
  });

  const suspendInfo = $derived(pomodoro.suspendedAway);
  const suspendDecisionOpen = $derived(suspendInfo !== null);
  /** Whether the break screen covers the shell; it changes only with the accepted phase, never with the running time. */
  const breakShown = $derived.by(() => {
    const snapshot = pomodoro.nativeSnapshot;
    return snapshot !== null && snapshot.segment !== null && breakScreenShown({ phase: snapshot.segment.phase, mode: snapshot.mode });
  });
  const breakRemainingSeconds = $derived(breakShown ? pomodoro.remainingSeconds : 0);
  const breakOvertimeSeconds = $derived(breakShown ? pomodoro.breakOvertimeSeconds : 0);
  const breakView = $derived.by(() => {
    const snapshot = pomodoro.nativeSnapshot;
    if (!breakShown || !snapshot?.run || !snapshot.segment) return null;
    return breakScreenView({
      phase: snapshot.segment.phase,
      mode: snapshot.mode,
      phaseDeadlineMs: snapshot.phaseDeadlineMs,
      runDeadlineMs: snapshot.run.plannedEndMs,
      remainingSeconds: breakRemainingSeconds,
      overtimeSeconds: breakOvertimeSeconds,
      breakExtensionMs: snapshot.breakExtensionMs,
      extensionLimitMinutes: preferences.focusBreakExtensionLimit,
      endPresses: preferences.focusBreakEndEscPresses,
    });
  });

  /** Sends an intent bound to the break on screen, so a late tap cannot act on the phase after it. */
  async function sendBreakIntent(intent: FocusIntent): Promise<void> {
    const snapshot = pomodoro.nativeSnapshot;
    const vault = pomodoro.vaultContext;
    if (!vault || !snapshot?.run || !snapshot.segment) throw new Error("There is no Focus break to control");
    await pomodoro.controlOverlay(intent, {
      vaultGeneration: vault.vaultGeneration, runId: snapshot.run.id, segmentId: snapshot.segment.id,
    });
  }

  /** The section stays mounted under a page, but out of reach until the page closes. */
  const sectionCovered = $derived(page !== null || suspendDecisionOpen || breakShown);
  const showsCalendar = $derived(section === "calendar");
  const currentTitle = $derived(t(`titleBar.tab.${showsCalendar ? "calendar" : nav.current}`));
  /** Workspace shown for the current tab; a project tab shows its open Notes or Chat view. */
  const workspaceSurface = $derived(mobileWorkspaceSurface(nav.current, projectContentState(nav.current)));
  const projectContentOpen = $derived(workspaceSurface !== nav.current);
  const currentDeferredSurface = $derived(
    workspaceSurface === "calendar" ? null : workspaceSurface,
  );
  /** A new tab not yet pointed anywhere, shown as an empty page under the address bar. */
  const blankTab = $derived(section === "projects" && (workspaceTabs.activeTab ? workspaceTabs.activeTab.location === null : false));
  /** Whether the active tab has nothing to show but projects, so the projects screen can take its place. */
  const tabAwaitsProject = $derived(section === "projects" && (blankTab || nav.current === "projects"));
  const projectSetupNeeded = $derived(
    !loadError && projectsStore !== null && projectsStore.loaded && !projectsStore.loadError && projectsStore.projects.length === 0,
  );
  const projectSetupShown = $derived(tabAwaitsProject && ProjectSetupSurface !== null && (projectSetupNeeded || projectSetupStarted));
  /** The top bar leaves when the projects screen is all there is: no other tab to switch to and nothing shared to find. */
  const topBarVisible = $derived(
    section === "projects" && (!projectSetupShown || workspaceTabs.tabs.length > 1 || sharedScopes.roots.length > 0),
  );
  const projectsStartSettled = $derived(mobileProjectsStartSettled(projectsStore && {
    loaded: projectsStore.loaded,
    loadFailed: projectsStore.loadError !== null,
    restoring: workspaceTabs.restoring,
  }));
  /** Stays true once the Projects view could show, so a later tab switch or retry keeps the view in place of a loader. */
  let projectsStarted = $state(false);
  $effect(() => {
    if (projectsStartSettled) projectsStarted = true;
  });
  /** Whether a place can mount: its view component is loaded and, for Projects, the first project to show is known. */
  function placeReady(place: MobileKeptPlaceName): boolean {
    if (place === "calendar") return CalendarSurface !== null;
    if (place === "projects") {
      return ProjectsSurface !== null && projectViewComponents !== null && (projectsStarted || projectsStartSettled);
    }
    if (place === "notes") return NotesSurface !== null;
    return ChatSurface !== null;
  }
  /** The bottom bar place the section asks for, whether or not it can show yet. */
  const sectionPlace = $derived(showsCalendar ? "calendar" : workspaceSurface);
  /** Whether the section shows its view, rather than a loader or an error. */
  const surfaceShown = $derived(!loadError && isMobileKeptPlace(sectionPlace) && placeReady(sectionPlace));
  /** The bottom bar place on screen, with the props it shows with, or null when none is, as while project setup shows. */
  const shownPlace = $derived.by((): MobilePlaceEntry | null => {
    if (loadError || projectSetupShown) return null;
    if (!isMobileKeptPlace(sectionPlace) || !placeReady(sectionPlace)) return null;
    return { place: sectionPlace, inProject: sectionPlace !== "calendar" && projectContentOpen };
  });
  let placesBefore: MobilePlaceEntry[] = [];
  /** The mounted places, the shown one first: a place left stays mounted and hidden, so coming back rebuilds nothing. */
  const mountedPlaces = $derived.by(() => {
    placesBefore = nextMobilePlaces(placesBefore, shownPlace, memoryTrim.released ? 0 : MOBILE_KEPT_PLACE_LIMIT);
    return placesBefore;
  });
  /**
   * A memory trim from Android lets go of the hidden places and the tab images. The images load back at idle after
   * resume; each released place mounts again when it is next shown.
   */
  const memoryTrim = new MemoryTrim({
    release: () => tabPreviews.release(),
    restore: () => void tabPreviews.restore(),
    atIdle: runAtIdle,
  });
  $effect(() => listenForMemoryTrims(memoryTrim));
  /** Whether a tab's page is what the phone shows, as far as the shell knows. */
  const tabPagePresented = $derived(section === "projects" && surfaceShown && !blankTab && !searchShown && !projectSetupShown && !sectionCovered);
  const firstTabActive = $derived(workspaceTabs.activeTabId === workspaceTabs.tabs[0]?.id);
  /** Whether the keyboard that the search field opened is still leaving after the search closed. */
  let searchKeyboardLeaving = $state(false);
  /** The search field's keyboard lies over the shell, which keeps its size and its bar until that keyboard is gone. */
  const keyboardOverShell = $derived(searchShown || searchKeyboardLeaving);
  /** Any other keyboard hides the bar once it reaches it, and the pages then reach down to the keyboard. */
  const bottomNavigationVisible = $derived(keyboardOverShell || !viewport.bottomChromeCovered);
  /** Whether an update offer above the bar covers nothing: only a section shows, and it is not Chat with its message box there. */
  const updateOfferFits = $derived(
    !sectionCovered && bottomNavigationVisible && !searchShown && !projectSetupShown && (showsCalendar || workspaceSurface !== "chat"),
  );
  const barDestination = $derived<MobileBarDestination>(page ?? section);
  /** A page's frame: the visible area between the status bar and the bottom bar. */
  const PAGE_FRAME_STYLE = "background-color: var(--cal-bg); left: var(--visual-viewport-offset-left); top: calc(var(--visual-viewport-offset-top) + var(--safe-area-top)); width: var(--visual-viewport-width); height: calc(var(--visual-viewport-height) - var(--safe-area-top) - var(--safe-area-bottom) - var(--mobile-bottom-chrome-h)); padding: 0 var(--safe-area-right) 0 var(--safe-area-left);";
  // Back from the Projects section returns to the Calendar, so only the Calendar section leaves the app.
  const shouldInterceptSystemBack = $derived(
    androidSystemBackAvailable && (mobileBackStack.hasActiveLayer || section === "projects"),
  );
  const backListenerController = new MobileBackListenerController(
    (handler) => onBackButtonPress(handler),
    handleSystemBack,
    (error) => {
      console.error("Failed to update Android back handling", error);
    },
  );
  const persistenceLifecycle = new MobilePersistenceLifecycleController({
    documentTarget: document,
    windowTarget: window,
    flushers: {
      config: flushConfig,
      notes: flushMountedNotes,
      quickNotes: flushQuickNoteEditors,
    },
    onError: (label, error) => {
      if (!reportNotesHeldEditFailure(error)) console.error(`Failed to flush mobile ${label} persistence`, error);
    },
  });

  /** Reads which project view is open, only for a project tab and once the store has loaded. */
  function projectContentState(view: View): MobileProjectContentState | null {
    if (view !== "projects" || !projectsStore) return null;
    return {
      openContentView: projectsStore.openContentView,
      projectSelected: Boolean(projectsStore.selectedProject),
    };
  }

  /** Loads the Projects, Notes, and Chat stores that tab locations describe, once the database is ready. */
  async function loadWorkspaceLocationAdapter(): Promise<WorkspaceLocationAdapter> {
    await backendReadyOnce;
    await prepareDeferredSurface("projects");
    const projects = projectsStore;
    if (!projects) throw new Error("The Projects store did not load, so tab locations cannot be restored");
    projects.keepProjectsOpenInTabs(() => tabProjectIds(workspaceTabs.tabs));
    const [adapterModule, notesModule, chatModule] = await Promise.all([
      import("$lib/workspace-tabs/app-location-adapter"),
      import("$lib/stores/notes.svelte"),
      import("$lib/stores/chat.svelte"),
    ]);
    return adapterModule.createAppWorkspaceLocationAdapter(
      { projects, notes: notesModule.getNotes(), chat: chatModule.getChat() },
      t,
    );
  }

  /** Whether the active tab's page is on screen with nothing over it. */
  function tabPageShown(): boolean {
    return tabPagePresented && sideDrawers.shown === null && document.visibilityState === "visible" && sectionElement !== null && showsUncovered(sectionElement);
  }

  /**
   * Keeps an image of the active tab's page for the tab switcher while the page is on screen. With `unlessFresh` a
   * page copied moments ago, as opening the switcher does, is not copied again. A copy slower than `timeoutMs` is dropped.
   */
  async function captureTabPreview({ unlessFresh = false, timeoutMs = TAB_PREVIEW_REST_TIMEOUT_MS } = {}): Promise<void> {
    const { activeTab } = workspaceTabs;
    if (BUILD_PLATFORM !== "android" || !activeTab?.location || !sectionElement || !shellElement || !tabPageShown()) return;
    const { id: tabId, location } = activeTab;
    const subject = { tabId, location, themeId: theme.id };
    if (unlessFresh && tabPreviews.hasFreshCopy(subject)) return;
    const region = viewSnapshotRegion(sectionElement, shellElement);
    await tabPreviews.capture(
      subject,
      () => takeViewSnapshot(region),
      () => workspaceTabs.activeTabId === tabId && sameTabLocation(workspaceTabs.activeTab.location, location) && tabPageShown(),
      timeoutMs,
    );
  }

  /**
   * Opens the tab switcher once its chunk loads and the page it covers is copied for its card. A failed load leaves the
   * bar as it was, so a tap retries.
   */
  async function openTabs(): Promise<void> {
    if (tabSwitcher !== "closed") return;
    closeFloatingPanels();
    tabSwitcher = "opening";
    try {
      const [surface] = await Promise.all([
        TabSwitcherSurface ?? import("$lib/components/mobile/MobileTabSwitcher.svelte").then((module) => module.default),
        captureTabPreview({ timeoutMs: TAB_PREVIEW_TIMEOUT_MS }),
      ]);
      if (mobileAppDisposed) return;
      TabSwitcherSurface = surface;
      // Leaving the section meanwhile closes the switcher before it shows.
      if (tabSwitcher === "opening") tabSwitcher = "open";
    } catch (error: unknown) {
      console.error("Failed to load the tab switcher", error);
      if (tabSwitcher === "opening") tabSwitcher = "closed";
    }
  }

  /** Holds the tab switcher open after a swipe revealed it, closing any floating panel it slid over. */
  function openTabsFromSwipe(): void {
    closeFloatingPanels();
    tabSwitcher = "open";
  }

  /** The tabs open with a swipe only where their button shows, over a section nothing covers. */
  const tabsDrawerEnabled = $derived(topBarVisible && !sectionCovered);

  // The switcher's chunk loads once the tabs can open, so a swipe finds it ready on its first frame.
  $effect(() => {
    if (!topBarVisible || TabSwitcherSurface) return;
    runAtIdle(() => {
      void import("$lib/components/mobile/MobileTabSwitcher.svelte").then(
        (module) => {
          if (!mobileAppDisposed) TabSwitcherSurface ??= module.default;
        },
        (error: unknown) => console.error("Failed to preload the tab switcher", error),
      );
    });
  });

  $effect(() => {
    const page = drawerPageElement;
    if (!page) return;
    return sideDrawers.attachPage(page);
  });

  // The page is copied each time it comes to rest, since a swipe opens the switcher with no time to copy it and a tab can
  // be left without opening the switcher.
  $effect(() => {
    const page = drawerPageElement;
    if (!page || !tabPagePresented || tabSwitcher !== "closed" || sideDrawers.shown !== null) return;
    void workspaceTabs.activeTab.location;
    void theme.id;
    const copy = (): void => void captureTabPreview();
    const opened = window.setTimeout(() => void captureTabPreview({ unlessFresh: true }), TAB_PREVIEW_REST_MS);
    const loaded = window.setTimeout(copy, TAB_PREVIEW_SETTLE_MS);
    const stopWatching = watchPageActivity(page, TAB_PREVIEW_REST_MS, copy);
    return () => {
      window.clearTimeout(opened);
      window.clearTimeout(loaded);
      stopWatching();
    };
  });

  $effect(() => {
    const open = workspaceTabs.tabs.map((tab) => tab.id);
    untrack(() => void tabPreviews.follow(open));
  });

  /** Loads the address field once the database is ready, since it reads the Projects, Notes, and Chat stores. */
  function loadSearchField(): void {
    searchFieldFailure = null;
    void backendReadyOnce
      .then(() => import("$lib/components/workspace-tabs/WorkspaceSearchTab.svelte"))
      .then((searchModule) => {
        if (mobileAppDisposed) return;
        SearchFieldSurface = searchModule.default;
      })
      .catch((error: unknown) => {
        console.error("Failed to load the search field", error);
        searchFieldFailure = t("common.viewLoadFailed", t("titleBar.search.label"));
      });
  }

  /**
   * Saves Notes edits when the app hides, once Notes has ever mounted, even while another tab is on screen. A held edit
   * refuses the flush, and the lifecycle error handler shows the held notice.
   */
  function flushMountedNotes(): Promise<void> {
    if (!notesSurfaceMounted || !notesStore) return Promise.resolve();
    return notesStore.flushPendingWrites();
  }

  /** Reconciles Android's Quick note reminder alarms, keeping a failure from blocking the other schedulers. */
  async function reconcileQuickNoteReminders(): Promise<void> {
    try {
      await quickNoteReminderScheduler?.reconcile();
    } catch (error: unknown) {
      console.error("Failed to schedule Android Quick note reminders", error);
    }
  }

  /** What the Calendar notifications and the Focus schedule are built from. */
  function calendarScheduleFingerprint(): string {
    return fingerprintOf(calendar.indexVersion, localization.locale, preferences.calendarTimeFormat, localDayFingerprint());
  }

  /** What schedules and copy built from the language and the local day depend on. */
  function localizedFingerprint(): string {
    return fingerprintOf(localization.locale, localDayFingerprint());
  }

  /**
   * Brings Android's Calendar notifications, Quick note reminders, and Focus schedule in line with the vault, skipping
   * each one whose inputs have not changed since it last succeeded.
   */
  async function reconcileNotificationSchedules(): Promise<void> {
    const calendarScheduler = calendarNotificationScheduler;
    const focusScheduler = pomodoroScheduleScheduler;
    const reminderScheduler = quickNoteReminderScheduler;
    await Promise.all([
      calendarScheduler
        ? resumeGate.run("calendarNotifications", calendarScheduleFingerprint(), () => calendarScheduler.reconcile())
        : undefined,
      reminderScheduler
        ? resumeGate.run("quickNoteReminders", localizedFingerprint(), () => reminderScheduler.reconcile())
          .catch((error: unknown) => console.error("Failed to schedule Android Quick note reminders", error))
        : undefined,
      focusScheduler
        ? resumeGate.run("focusSchedule", calendarScheduleFingerprint(), () => focusScheduler.reconcile())
        : undefined,
    ]);
  }

  /** Opens the note of a reminder notification the user tapped, showing Quick notes first. */
  async function openTappedQuickNoteReminder(): Promise<void> {
    const noteId = await quickNoteReminderScheduler?.takeAction();
    if (!noteId) return;
    getQuickNotesLauncher().openNote(noteId);
    openPage("quickNotes");
  }

  async function ensureCalendarNotificationScheduler(): Promise<void> {
    if (calendarNotificationScheduler || calendarNotificationSchedulerDisposed) return;
    if (calendarNotificationSchedulerLoad) return calendarNotificationSchedulerLoad;
    calendarNotificationSchedulerLoad = (async () => {
      const [module, pomodoroScheduleModule, quickNoteReminderModule] = await Promise.all([
        import("$lib/scheduling/mobile-calendar-notifications"),
        import("$lib/scheduling/mobile-pomodoro-schedule"),
        import("$lib/scheduling/mobile-quick-note-reminders"),
      ]);
      if (calendarNotificationSchedulerDisposed) return;
      calendarNotificationScheduler = new module.MobileCalendarNotificationScheduler(
        t,
        () => localization.locale,
        () => preferences.calendarTimeFormat,
      );
      pomodoroScheduleScheduler = new pomodoroScheduleModule.MobilePomodoroScheduleScheduler(t);
      quickNoteReminderScheduler = new quickNoteReminderModule.MobileQuickNoteReminderScheduler(t);
      void quickNoteReminderModule.watchQuickNoteChanges(() => void reconcileQuickNoteReminders())
        .then((stop) => {
          if (calendarNotificationSchedulerDisposed) stop();
          else stopQuickNoteReminderWatch = stop;
        })
        .catch((error: unknown) => console.error("Failed to watch Quick notes changes for reminders", error));
      await reconcileNotificationSchedules();
      const eventId = await calendarNotificationScheduler.takeAction();
      if (eventId) showSection("calendar");
      await openTappedQuickNoteReminder();
    })().catch((error: unknown) => {
      console.error("Failed to initialize Android Calendar notifications", error);
    }).finally(() => {
      calendarNotificationSchedulerLoad = null;
    });
    return calendarNotificationSchedulerLoad;
  }

  function afterAnimationFrames(count: number): Promise<void> {
    return new Promise((resolve) => {
      const advance = (remaining: number): void => {
        if (remaining === 0) {
          resolve();
          return;
        }
        requestAnimationFrame(() => advance(remaining - 1));
      };
      advance(count);
    });
  }

  /**
   * Recovers the Focus run without blocking startup or resume; the native projection reports
   * a failed recovery to the Focus surface.
   */
  async function recoverFocusRun(): Promise<void> {
    try {
      await pomodoro.recoverMobileRun();
    } catch (error) {
      console.warn("Failed to recover the mobile Focus run", error);
    }
  }

  async function prepareCriticalSurfaces(): Promise<void> {
    const [calendarModule, pomodoroMenuModule, syncDevicesControlModule] = await Promise.all([
      import("$lib/components/calendar/CalendarView.svelte"),
      import("$lib/components/pomodoro/PomodoroMenuContent.svelte"),
      import("$lib/components/sync/devices/SyncDevicesControl.svelte"),
    ]);
    if (mobileAppDisposed) return;
    CalendarSurface = calendarModule.default;
    PomodoroMenuSurface = pomodoroMenuModule.default;
    SyncDevicesControlSurface = syncDevicesControlModule.default;
    perfMark("boot.mobile-critical-surfaces-ready");
  }

  function deferredSurfaceReady(surface: DeferredSurface): boolean {
    if (surface === "projects") {
      return ProjectsSurface !== null && projectViewComponents !== null && ProjectViewSwitcherSurface !== null;
    }
    if (surface === "notes") return NotesSurface !== null;
    if (surface === "chat") return ChatSurface !== null;
    if (surface === "settings") return SettingsSurface !== null;
    if (surface === "quickNotes") return QuickNotesSurface !== null;
    if (surface === "notifications") return NotificationsPanelSurface !== null;
    return MusicSurface !== null && MusicPlaybackHostSurface !== null;
  }

  $effect(() => {
    if (page === "music" && MusicSurface) musicPanelMounted = true;
  });

  async function prepareDeferredSurfaceNow(surface: DeferredSurface): Promise<void> {
    if (surface === "projects") {
      const [
        storeModule,
        projectsModule,
        listModule,
        dashboardModule,
        kanbanModule,
        ganttModule,
        calendarModule,
        switcherModule,
        placesModule,
        setupModule,
      ] = await Promise.all([
        import("$lib/stores/projects.svelte"),
        import("$lib/components/projects/ProjectsView.svelte"),
        import("$lib/components/projects/list/ProjectListView.svelte"),
        import("$lib/components/projects/views/ProjectDashboardView.svelte"),
        import("$lib/components/projects/views/ProjectKanbanView.svelte"),
        import("$lib/components/projects/views/ProjectGanttView.svelte"),
        import("$lib/components/calendar/CalendarView.svelte"),
        import("$lib/components/projects/ProjectMobileViewSwitcher.svelte"),
        import("$lib/projects/places"),
        import("$lib/components/projects/ProjectSetup.svelte"),
      ]);
      if (mobileAppDisposed) return;
      ProjectsSurface = projectsModule.default;
      ProjectSetupSurface = setupModule.default;
      ProjectViewSwitcherSurface = switcherModule.default;
      projectViewComponents = {
        list: listModule.default,
        dashboard: dashboardModule.default,
        kanban: kanbanModule.default,
        calendar: calendarModule.default,
        gantt: ganttModule.default,
      };
      const store = storeModule.getProjects();
      store.contentViewTypes = placesModule.projectContentViewTypes(availableAppViews());
      projectsStore = store;
      void store.ensureLoaded().catch((error) => {
        console.warn("Mobile Projects preload failed", error);
      });
      return;
    }
    if (surface === "notes") {
      const [storeModule, module] = await Promise.all([
        import("$lib/stores/notes.svelte"),
        import("$lib/components/notes/NotesView.svelte"),
      ]);
      if (mobileAppDisposed) return;
      notesStore = storeModule.getNotes();
      NotesSurface = module.default;
      void notesStore.ensureLoaded().catch((error) => {
        console.warn("Mobile Notes preload failed", error);
      });
      return;
    }
    if (surface === "chat") {
      const [chatStoreModule, projectsStoreModule, module] = await Promise.all([
        import("$lib/stores/chat.svelte"),
        import("$lib/stores/projects.svelte"),
        import("$lib/components/chat/ChatWorkspace.svelte"),
      ]);
      if (mobileAppDisposed) return;
      ChatSurface = module.default;
      void chatStoreModule.getChat()
        .prewarmForProject(projectsStoreModule.getProjects().selectedProjectId)
        .catch((error) => {
          console.warn("Mobile Chat preload failed", error);
        });
      return;
    }
    if (surface === "settings") {
      const module = await import("$lib/components/settings/SettingsModal.svelte");
      if (!mobileAppDisposed) SettingsSurface = module.default;
      return;
    }
    if (surface === "quickNotes") {
      const [preloadModule, module] = await Promise.all([
        import("$lib/quick-notes/initial-snapshot"),
        import("$lib/components/quick-notes/QuickNotesPanel.svelte"),
      ]);
      if (mobileAppDisposed) return;
      QuickNotesSurface = module.default;
      void preloadModule.preloadQuickNotesInitialSnapshot().catch((error) => {
        console.warn("Mobile Quick notes preload failed", error);
      });
      return;
    }
    if (surface === "notifications") {
      const [storeModule, module] = await Promise.all([
        import("$lib/stores/notifications.svelte"),
        import("$lib/components/notifications/NotificationsPanel.svelte"),
      ]);
      if (mobileAppDisposed) return;
      notificationsStore = storeModule.getNotifications();
      NotificationsPanelSurface = module.default;
      stopNotifications = notificationsStore.start();
      return;
    }
    const [panelModule, playbackHostModule, preloadModule, soundscapeModule] = await Promise.all([
      import("$lib/components/music/MusicPanel.svelte"),
      import("$lib/components/music/MusicPlaybackHost.svelte"),
      import("$lib/music/first-use-preload"),
      soundscapesAvailable ? import("$lib/components/music/soundscape/MusicSoundscapeCoordinator.svelte") : null,
    ]);
    if (mobileAppDisposed) return;
    MusicSurface = panelModule.default;
    MusicPlaybackHostSurface = playbackHostModule.default;
    if (soundscapeModule) MusicSoundscapeCoordinatorSurface = soundscapeModule.default;
    stopMusicPreload();
    stopMusicPreload = preloadModule.startMusicFirstUsePreload();
  }

  /** Prepares a surface the person asked for at once; a request while it loads waits for the same load. */
  function prepareDeferredSurface(surface: DeferredSurface): Promise<void> {
    if (!deferredSurfaceReady(surface)) delete deferredLoadErrors[surface];
    return deferredSurfaces.prepare(surface);
  }

  /** Warms the other surfaces up in idle periods, the one the restored tab shows first. */
  async function prepareDeferredSurfacesAfterPaint(): Promise<void> {
    if (deferredPreparationStarted) return;
    deferredPreparationStarted = true;
    await afterAnimationFrames(2);
    if (mobileAppDisposed) return;
    perfMark("boot.mobile-calendar-presented");
    void synchronizeMobileDistractions();
    void ensureCalendarNotificationScheduler();
    const restored = untrack(() => currentDeferredSurface);
    deferredSurfaces.start([
      ...(restored ? [restored] : []),
      "projects",
      "settings",
      "notifications",
      "quickNotes",
      "notes",
      "chat",
      "music",
    ]);
  }

  /** Starts loading what a bottom bar item opens as soon as a finger lands on it. */
  function prepareBarDestination(destination: MobileBarDestination): void {
    if (!backendReady || destination === "calendar") return;
    const surface = destination === "projects" ? currentDeferredSurface ?? "projects" : destination;
    void prepareDeferredSurface(surface);
  }

  /** A failed window stays on the Calendar view with a retry; the rest of the shell still opens. */
  async function loadCalendarWindow(): Promise<void> {
    try {
      await calendar.load();
    } catch (error) {
      console.error("Failed to load calendar:", error);
    }
  }

  async function initializeWorkspace(): Promise<void> {
    if (initializingWorkspace) return;
    initializingWorkspace = true;
    backendReady = false;
    loadError = null;
    try {
      const databaseReady = ensureDbUrl();
      const criticalSurfaces = prepareCriticalSurfaces();
      await databaseReady;
      perfMark("boot.mobile-database-ready");
      await Promise.all([
        criticalSurfaces,
        recoverFocusRun(),
        calendars.load(),
        loadCalendarWindow(),
      ]);
      perfMark("boot.mobile-calendar-data-ready");
      backendReady = true;
      markBackendReady();
      perfMark("boot.mobile-shell-ready");
      void prepareDeferredSurfacesAfterPaint();
    } catch (error) {
      loadError = classifyLoadFailure(error);
      console.error("Failed to initialize the mobile workspace", error);
    } finally {
      initializingWorkspace = false;
    }
  }

  async function synchronizeMobileDistractions(): Promise<void> {
    try {
      const [storeModule, usageModule, mobileModule] = await Promise.all([
        import("$lib/stores/distractions.svelte"),
        import("$lib/stores/distractions-usage.svelte"),
        import("$lib/scheduling/mobile-distractions"),
      ]);
      await resumeGate.run("distractionsCopy", localizedFingerprint(), () => storeModule.getDistractions().publishMobileRules());
      await resumeGate.run("distractionsUsage", null, () => usageModule.getDistractionsUsage().refresh());
      const target = await mobileModule.takeMobileDistractionsNotificationAction();
      if (target) settingsLauncher.open("distractions", { distractionsTab: target });
    } catch (error) {
      console.warn("Failed to synchronize Android Distractions", error);
    }
  }

  /** Retries startup and returns the attempt so the notice can follow it; a document reload returns nothing. */
  function retryWorkspaceLoad(): Promise<void> | undefined {
    const failure = loadError;
    if (!failure || initializingWorkspace) return undefined;
    let attempt: Promise<void> | undefined;
    recoverLoadFailure(failure, () => {
      attempt = initializeWorkspace();
    });
    return attempt;
  }

  /** Retries a deferred surface and returns the attempt so the notice can follow it. */
  function retryDeferredSurface(surface: DeferredSurface): Promise<void> | undefined {
    const failure = deferredLoadErrors[surface];
    if (!failure) return undefined;
    let attempt: Promise<void> | undefined;
    recoverLoadFailure(failure, () => {
      attempt = prepareDeferredSurface(surface);
    });
    return attempt;
  }

  function formatAwayDuration(totalSeconds: number): string {
    const hours = Math.floor(totalSeconds / 3600);
    const minutes = Math.floor((totalSeconds % 3600) / 60);
    if (hours > 0 && minutes > 0) return t("focusDialog.awayHoursMinutes", hours, minutes);
    if (hours > 0) return t("focusDialog.awayHours", hours);
    if (minutes > 0) return t("focusDialog.awayMinutes", minutes);
    return t("focusDialog.awaySeconds", totalSeconds);
  }

  function stopSuspendedSession(): void {
    void pomodoro.dismissSuspend(false);
  }

  function closePomodoro(): void {
    removePomodoroBackLayer();
    removePomodoroBackLayer = () => undefined;
    pomodoroAnchor = null;
  }

  /** Opens the Pomodoro menu beside `anchor`, or closes it when it already shows. */
  function togglePomodoro(anchor: HTMLElement): void {
    if (pomodoroAnchor) {
      closePomodoro();
      return;
    }
    pomodoroAnchor = anchor;
    removePomodoroBackLayer();
    removePomodoroBackLayer = mobileBackStack.activate({ handle: closePomodoro });
  }

  /** Closes the panels that float over the shell, before something else takes the screen. */
  function closeFloatingPanels(): void {
    closePomodoro();
  }

  /** Opens the sync panel below `anchor`, the sync button at the end of the notifications header. */
  function openSync(anchor: HTMLElement): void {
    syncControl?.openFrom(anchor);
  }

  /** Closes the open page, and the Settings request with it, so the section behind shows again. */
  function closePage(): void {
    removePageBackLayer();
    removePageBackLayer = () => undefined;
    const closing = page;
    page = null;
    if (closing === "settings" && settingsLauncher.isOpen) settingsLauncher.close();
  }

  /** Opens a page above the bar in place of any other page or the tab switcher; all but Settings wait for the database. */
  function openPage(target: MobilePage): void {
    if (page === target) return;
    if (target !== "settings" && !backendReady) return;
    if (target === "music" && !musicAvailable) return;
    closeFloatingPanels();
    tabSwitcher = "closed";
    closePage();
    page = target;
    void prepareDeferredSurface(target);
    removePageBackLayer = mobileBackStack.activate({ handle: closePage });
  }

  /** Shows a section of the bar, closing any page or tab switcher above it. */
  function showSection(target: MobileSection): void {
    closeFloatingPanels();
    tabSwitcher = "closed";
    closePage();
    section = target;
  }

  // Before the page updates, so finishing the screen is what removes it and not the first project it adds.
  $effect.pre(() => {
    if (projectSetupShown) projectSetupStarted = true;
  });

  /** Opens the first project the person added in the active tab, which had nothing to show. */
  function finishProjectSetup(projectId: string | null): void {
    projectSetupStarted = false;
    if (projectId !== null && tabAwaitsProject) workspaceTabs.navigate({ kind: "projects", projectId, item: null });
  }

  function selectBarDestination(destination: MobileBarDestination): void {
    if (destination === "calendar" || destination === "projects") showSection(destination);
    else openPage(destination);
  }

  $effect(() => {
    if (!settingsLauncher.isOpen || page === "settings") return;
    openPage("settings");
  });

  // Every navigation lands in a tab, which only the Projects section shows, so it brings that section forward.
  let seenNavigationRequests = untrack(() => workspaceTabs.navigationRequests);
  $effect(() => {
    const requests = workspaceTabs.navigationRequests;
    if (requests === seenNavigationRequests) return;
    seenNavigationRequests = requests;
    untrack(() => showSection("projects"));
  });

  // Temporary entry to replay the onboarding tour during development; system back leaves it like any other layer.
  function openOnboardingReplay(): void {
    closeFloatingPanels();
    tabSwitcher = "closed";
    closePage();
    onboardingReplay.open();
  }

  $effect(() => {
    if (!onboardingReplay.isOpen) return;
    return mobileBackStack.activate({ handle: () => onboardingReplay.close() });
  });

  // The break screen takes Back without acting on it. Registering keeps the system listener on while it shows.
  $effect(() => {
    if (!breakShown) return;
    return mobileBackStack.activate({ handle: () => undefined });
  });

  function handleSystemBack(): void {
    // A layer that opens under the break screen registers above it, so the screen answers before the stack.
    if (breakShown) return;
    const action = resolveMobileBackAction({
      featureLayerOpen: mobileBackStack.hasActiveLayer,
      section,
      firstTabActive,
    });
    if (action === "consume-feature-layer") {
      mobileBackStack.consume();
    } else if (action === "activate-first-tab") {
      const firstTab = workspaceTabs.tabs[0];
      if (firstTab) workspaceTabs.activate(firstTab.id);
    } else if (action === "show-calendar") {
      showSection("calendar");
    } else {
      void backListenerController.setEnabled(false);
    }
  }

  $effect(() => {
    if (!viewport.keyboardOpen) searchKeyboardLeaving = false;
  });

  function setSearchShown(shown: boolean): void {
    searchShown = shown;
    searchKeyboardLeaving = !shown && viewport.keyboardOpen;
  }

  /** A field that takes over the search field's keyboard makes the page follow it. */
  function handleFocusIn(event: FocusEvent): void {
    if (event.target instanceof Element && isTextEntryElement(event.target)) searchKeyboardLeaving = false;
  }

  // The surface holding the caret shrinks on every frame of the keyboard slide, so the caret is kept above the
  // keyboard on the same frame.
  $effect(() => {
    if (!viewport.keyboardOpen) return;
    revealFocusedTextEntry(document, viewport.visibleBottom);
  });

  onMount(() => {
    mobileAppDisposed = false;
    loadSearchField();
    const detachPersistenceLifecycle = persistenceLifecycle.attach();
    const stopInteractionHolds = watchInteractionHolds(document, deferredSurfaces);
    // Menus and drafts under the break screen close on a press outside them. Listening from the start of the shell puts
    // this before their own window listeners; the buttons of the screen act on the click that follows.
    const pressEvents = ["pointerdown", "mousedown", "touchstart"] as const;
    const keepPressOnBreakScreen = (event: Event): void => {
      if (breakShown) event.stopImmediatePropagation();
    };
    for (const type of pressEvents) window.addEventListener(type, keepPressOnBreakScreen, true);
    let schedulerResume: Promise<void> | null = null;
    const handleMusicAssignmentInspection = (event: Event): void => {
      if (!(event instanceof CustomEvent) || event.detail?.ready === true || (section === "calendar" && page === null)) return;
      const eventId = typeof event.detail?.eventId === "string" ? event.detail.eventId : null;
      if (!eventId) return;
      showSection("calendar");
      window.setTimeout(() => {
        window.dispatchEvent(new CustomEvent("ganbaru:inspect-music-assignment", {
          detail: { eventId, ready: true },
        }));
      }, 0);
    };
    const resumeLifecycleSchedulers = (): void => {
      if (document.visibilityState !== "visible" || !backendReady) return;
      if (schedulerResume) return;
      schedulerResume = (async () => {
        await recoverFocusRun();
        await Promise.all([reconcileNotificationSchedules(), synchronizeMobileDistractions()]);
        const eventId = await calendarNotificationScheduler?.takeAction();
        if (eventId) showSection("calendar");
        await openTappedQuickNoteReminder();
      })().catch((error) => {
        console.error("Failed to resume mobile focus schedulers", error);
      }).finally(() => {
        schedulerResume = null;
      });
    };
    // Opening the app from a message or mention notification shows the notifications list.
    const reportSyncForeground = (): void => {
      setSyncForeground(document.visibilityState === "visible").then((report) => {
        if (!report.openNotifications) return;
        void backendReadyOnce.then(() => {
          if (!mobileAppDisposed) openPage("notifications");
        });
      }, (error: unknown) => {
        console.error("Failed to report the app visibility to sync", error);
      });
    };
    const handleVisibilityChange = (): void => {
      reportSyncForeground();
      if (document.visibilityState === "hidden") {
        pomodoro.prepareForMobileBackground();
        return;
      }
      resumeLifecycleSchedulers();
    };
    const openLinkedNote = (): void => {
      if (!window.location.hash) return;
      void backendReadyOnce
        .then(() => import("$lib/stores/notes-opener"))
        .then(({ followNotesLinkHash }) => followNotesLinkHash())
        .catch((error: unknown) => console.error("Failed to open a linked note", error));
    };
    openLinkedNote();
    window.addEventListener("hashchange", openLinkedNote);
    window.addEventListener("ganbaru:inspect-music-assignment", handleMusicAssignmentInspection);
    document.addEventListener("visibilitychange", handleVisibilityChange);
    window.addEventListener("focus", resumeLifecycleSchedulers);
    reportSyncForeground();

    void initializeWorkspace();

    return () => {
      mobileAppDisposed = true;
      stopInteractionHolds();
      for (const type of pressEvents) window.removeEventListener(type, keepPressOnBreakScreen, true);
      deferredSurfaces.dispose();
      stopQuickNoteReminderWatch?.();
      stopQuickNoteReminderWatch = null;
      window.removeEventListener("hashchange", openLinkedNote);
      window.removeEventListener("ganbaru:inspect-music-assignment", handleMusicAssignmentInspection);
      document.removeEventListener("visibilitychange", handleVisibilityChange);
      window.removeEventListener("focus", resumeLifecycleSchedulers);
      stopNotifications();
      removePomodoroBackLayer();
      removePageBackLayer();
      detachPersistenceLifecycle();
      stopMusicPreload();
      void persistenceLifecycle.flush();
      void backListenerController.dispose();
      calendarNotificationSchedulerDisposed = true;
      calendarNotificationScheduler = null;
      pomodoroScheduleScheduler = null;
      quickNoteReminderScheduler = null;
    };
  });

  $effect(() => {
    if (!backendReady) return;
    void startJobTimers().catch((error: unknown) => {
      console.error("Failed to start the timers of background jobs", error);
    });
  });

  $effect(() => {
    void backListenerController.setEnabled(shouldInterceptSystemBack);
  });

  // The keyboard covers the bar once its inset reaches the bar's height at the current zoom.
  $effect(() => {
    const declared = Number.parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--mobile-bottom-nav-h"));
    setKeyboardBottomChrome(Number.isFinite(declared) ? declared * zoom.level : 0);
    return () => setKeyboardBottomChrome(0);
  });

  // Pages, toasts, and panels end above the bar, or above a keyboard that covers it.
  $effect(() => {
    const root = document.documentElement;
    root.style.setProperty("--mobile-bottom-chrome-h", !viewport.bottomChromeCovered ? "var(--mobile-bottom-nav-h)" : "0px");
    return () => root.style.removeProperty("--mobile-bottom-chrome-h");
  });

  $effect(() => {
    const _calendarVersion = calendar.indexVersion;
    const _notificationLocale = localization.locale;
    const _notificationTimeFormat = preferences.calendarTimeFormat;
    if (!backendReady || !calendar.loaded) return;
    void calendarNotificationScheduler?.reconcile();
    void pomodoroScheduleScheduler?.reconcile();
  });

  /** The phone notification text last stored, so startup and repeated language reads store it once. */
  let savedPhoneLabels: string | null = null;

  // Background passes post message and mention notifications in the app language, so its text is stored again when the language changes.
  $effect(() => {
    const _notificationLocale = localization.locale;
    if (!backendReady) return;
    const labels = buildPhoneLabels(t);
    const serialized = JSON.stringify(labels);
    if (serialized === savedPhoneLabels) return;
    savedPhoneLabels = serialized;
    savePhoneNotificationLabels(labels).catch((error: unknown) => {
      savedPhoneLabels = null;
      console.error("Failed to store the phone notification text", error);
    });
  });

  // Reminder copy follows the app language, so a language change reschedules the alarms with the new text.
  $effect(() => {
    const _notificationLocale = localization.locale;
    if (!backendReady || !quickNoteReminderScheduler) return;
    void reconcileQuickNoteReminders();
  });

  // Prepare whatever the active tab shows, including a project's Notes or Chat view.
  $effect(() => {
    if (!backendReady || !currentDeferredSurface) return;
    void prepareDeferredSurface(currentDeferredSurface);
  });

  $effect(() => {
    if (workspaceSurface !== "notes" || !NotesSurface || !notesStore) return;
    notesSurfaceMounted = true;
  });

  // Every phone Calendar draws the Pomodoro square above its create button once its menu can open.
  const mobileCalendarPomodoro = getMobileCalendarPomodoro();
  $effect(() => {
    if (!PomodoroMenuSurface || !SyncDevicesControlSurface) return;
    return mobileCalendarPomodoro.provide(calendarPomodoroTrigger);
  });
</script>

{#snippet calendarPomodoroTrigger()}
  <MobilePomodoroTrigger open={pomodoroAnchor !== null} onToggle={togglePomodoro} />
{/snippet}

{#snippet projectContentViews()}
  {#if ProjectViewSwitcherSurface && projectsStore?.selectedProjectId}
    <ProjectViewSwitcherSurface
      projectId={projectsStore.selectedProjectId}
      onSelectView={(view) => projectsStore?.selectView(view)}
    />
  {/if}
{/snippet}

{#snippet loadingRing()}
  <svg
    viewBox="0 0 48 48"
    class="ganbaru-loading-ring size-12 text-foreground"
    aria-hidden="true"
  >
    <circle
      class="ganbaru-loading-ring-stroke"
      cx="24"
      cy="24"
      r="18"
      fill="none"
      stroke="currentColor"
      stroke-width="3"
      stroke-linecap="round"
    />
  </svg>
{/snippet}

{#snippet deferredSurfacePlaceholder(
  surface: DeferredSurface,
  title: string,
  onClose: (() => void) | null = null,
)}
  {#if deferredLoadErrors[surface]}
    {@const failure = deferredLoadErrors[surface]}
    <div class="flex h-full w-full p-6">
      <Notice
        layout="fill"
        class="text-sm"
        message={t("common.viewLoadFailed", title)}
        copy={failure.message}
        onRetry={() => retryDeferredSurface(surface)}
        onDismiss={onClose ?? undefined}
      />
    </div>
  {:else}
    <div class="flex h-full w-full flex-col items-center justify-center gap-3 p-6 text-center">
      <div role="status" aria-label={t("common.loading")}>
        {@render loadingRing()}
      </div>
    </div>
  {/if}
{/snippet}

<svelte:document onfocusin={handleFocusIn} />

<div
  bind:this={shellElement}
  class="mobile-app-shell mobile-viewport-height flex w-screen flex-col overflow-hidden text-foreground"
  data-size-class={viewport.sizeClass}
  style:--page-keyboard-inset={keyboardOverShell ? "0px" : undefined}
  style="background-color: var(--cal-bg); width: calc(100vw * var(--mobile-interface-scale-inverse, 1)); height: calc((100vh - var(--page-keyboard-inset)) * var(--mobile-interface-scale-inverse, 1)); height: calc((100dvh - var(--page-keyboard-inset)) * var(--mobile-interface-scale-inverse, 1)); padding: var(--safe-area-top) var(--safe-area-right) var(--safe-area-bottom) var(--safe-area-left);"
>
  {#if !backendReady && !loadError}
    <section
      class="grid min-h-0 flex-1 place-items-center"
      role="status"
      aria-label={t("common.loading")}
    >
      {@render loadingRing()}
    </section>
  {:else}
  <!-- A destination sidebar opens as a side drawer in this column, from the top of the screen to the bottom bar, and
       pushes the top bar and the view aside together. -->
  <div
    class="relative flex min-h-0 flex-1 flex-col"
    inert={sectionCovered}
    aria-hidden={sectionCovered ? "true" : undefined}
    data-mobile-drawer-host
  >
    <div bind:this={drawerPageElement} class="flex min-h-0 flex-1 flex-col" data-mobile-drawer-page>
    {#if topBarVisible}
    <MobileTopBar
      project={topBarProject}
      {SearchFieldSurface}
      {searchFieldFailure}
      onRetrySearchField={loadSearchField}
      onSearchShown={setSearchShown}
      onOpenTabs={() => void openTabs()}
    />
    {/if}

    <main bind:this={sectionElement} class="relative min-h-0 min-w-0 flex-1 overflow-hidden" style="background-color: var(--cal-bg);" data-mobile-search-host>
      <!-- A new tab shows an empty page over the last place, and the search field shows its results over it. The place stays mounted, so
           leaving either is instant. While one shows, the place is its own stacking context, so none of its layers, such as the Calendar
           create button, paint above the page.
           Project setup hides the places instead, so the ones left stay mounted for when setup ends. -->
      <div
        class="h-full"
        class:hidden={projectSetupShown}
        class:isolate={blankTab || searchShown}
        inert={blankTab || searchShown || projectSetupShown}
        aria-hidden={blankTab || searchShown ? "true" : undefined}
      >
        {#if loadError}
          <div class="flex h-full p-6">
            <Notice
              layout="fill"
              class="text-sm"
              message={t("common.viewLoadFailed", currentTitle)}
              copy={loadError.message}
              onRetry={retryWorkspaceLoad}
            />
          </div>
        {:else if !shownPlace && !projectSetupShown}
          {#if currentDeferredSurface}
            {@render deferredSurfacePlaceholder(currentDeferredSurface, t(`titleBar.tab.${workspaceSurface}`))}
          {:else}
            <div class="flex h-full items-center justify-center">
              {@render loadingRing()}
            </div>
          {/if}
        {/if}
        {#each mountedPlaces as entry (entry.place)}
          <MobileKeptPlace place={entry.place} hidden={entry.place !== shownPlace?.place}>
            {#if entry.place === "calendar" && CalendarSurface}
              <CalendarSurface initialViewMode="day" mobileLayout />
            {:else if entry.place === "projects" && ProjectsSurface && projectViewComponents}
              <ProjectsSurface
                mobileLayout
                viewComponents={projectViewComponents}
              />
            {:else if entry.place === "notes" && NotesSurface}
              <NotesSurface mobileLayout inProject={entry.inProject} projectViewSwitcher={entry.inProject ? projectContentViews : undefined} />
            {:else if entry.place === "chat" && ChatSurface}
              <ChatSurface projectViewSwitcher={entry.inProject ? projectContentViews : undefined} />
            {/if}
          </MobileKeptPlace>
        {/each}
      </div>
      {#if blankTab && !projectSetupShown}
        <div class="absolute inset-0 z-1" style="background-color: var(--cal-bg);" data-mobile-new-tab-page></div>
      {/if}
      {#if ProjectSetupSurface && (projectSetupShown || projectSetupStarted)}
        <!-- It stays mounted behind another section or tab, so nothing typed is lost. The shell already ends above the
             keyboard, so the screen leaves no room for it. -->
        <div
          class="h-full"
          class:hidden={!projectSetupShown}
          class:isolate={searchShown}
          style="--page-keyboard-inset: 0px; --background: var(--cal-bg);"
          inert={!projectSetupShown || searchShown}
        >
          <ProjectSetupSurface listsInvitations onDone={finishProjectSetup} />
        </div>
      {/if}
    </main>
    </div>
    {#if TabSwitcherSurface}
      <MobileSideDrawer
        side="end"
        open={tabSwitcher === "open"}
        enabled={() => tabsDrawerEnabled}
        label={t("mobile.tabs.switcher")}
        lazy
        onOpen={openTabsFromSwipe}
        onClose={() => { tabSwitcher = "closed"; }}
      >
        <TabSwitcherSurface tabs={workspaceTabs} onOpenHelp={openOnboardingReplay} onClose={() => { tabSwitcher = "closed"; }} />
      </MobileSideDrawer>
    {/if}
  </div>

  {#if PomodoroMenuSurface && SyncDevicesControlSurface}
    <div class="contents" inert={suspendDecisionOpen} aria-hidden={suspendDecisionOpen ? "true" : undefined}>
      <MobileBottomBar
        current={barDestination}
        visible={bottomNavigationVisible}
        pagesDisabled={!backendReady}
        musicVisible={musicAvailable}
        onSelect={selectBarDestination}
        onPrepare={prepareBarDestination}
        unreadNotifications={notificationsStore?.unread ?? 0}
      />
      {#if pomodoroAnchor}
        <MobilePomodoroMenu anchor={pomodoroAnchor} {PomodoroMenuSurface} onClose={closePomodoro} />
      {/if}
      <!-- One Sync panel for the whole shell, opened from the notifications header, so its status stays current
           while the page is closed. Its layer paints above the pages. -->
      <div class="relative z-75">
        <SyncDevicesControlSurface
          bind:this={syncControl}
          bind:summary={syncSummary}
          bind:open={syncOpen}
          platform="android"
          presentation="mobile"
          showTrigger={false}
          onOpened={closeFloatingPanels}
        />
      </div>
    </div>
  {/if}

  {#if MusicPlaybackHostSurface}
    <MusicPlaybackHostSurface />
  {/if}
  {#if MusicSoundscapeCoordinatorSurface}
    <MusicSoundscapeCoordinatorSurface />
  {/if}

  <!-- Music stays mounted once opened, so its player keeps its place while another page or section shows. -->
  {#if musicPanelMounted && MusicSurface}
    <div inert={page !== "music" || suspendDecisionOpen} aria-hidden={page !== "music" || suspendDecisionOpen ? "true" : undefined}>
      <MusicSurface
        visible={page === "music"}
        presentation="mobile"
        onClose={closePage}
      />
    </div>
  {:else if page === "music"}
    <div class="fixed z-50" inert={suspendDecisionOpen} aria-hidden={suspendDecisionOpen ? "true" : undefined} style={PAGE_FRAME_STYLE}>
      {@render deferredSurfacePlaceholder("music", t("music.title"), closePage)}
    </div>
  {/if}

  {#if page === "settings" && SettingsSurface}
    <div inert={suspendDecisionOpen} aria-hidden={suspendDecisionOpen ? "true" : undefined}>
      <SettingsSurface
        presentation="mobile"
        initialSection={settingsLauncher.targetSection}
        initialDistractionsTab={settingsLauncher.targetDistractionsTab}
        onClose={closePage}
      />
    </div>
  {:else if page === "settings"}
    <!-- Settings covers the whole screen, bottom bar included. -->
    <div class="fixed inset-0 z-80" inert={suspendDecisionOpen} aria-hidden={suspendDecisionOpen ? "true" : undefined} style="background-color: var(--cal-bg); padding: var(--safe-area-top) var(--safe-area-right) var(--safe-area-bottom) var(--safe-area-left);">
      {@render deferredSurfacePlaceholder("settings", t("settings.title"), closePage)}
    </div>
  {/if}

  {#if page === "quickNotes"}
    <div class="fixed z-50" inert={suspendDecisionOpen} aria-hidden={suspendDecisionOpen ? "true" : undefined} style={PAGE_FRAME_STYLE}>
      {#if QuickNotesSurface}
        <QuickNotesSurface mobileLayout onClose={closePage} />
      {:else}
        {@render deferredSurfacePlaceholder("quickNotes", t("quickNotes.title"), closePage)}
      {/if}
    </div>
  {:else if page === "notifications"}
    <div class="fixed z-50" inert={suspendDecisionOpen} aria-hidden={suspendDecisionOpen ? "true" : undefined} style={PAGE_FRAME_STYLE}>
      {#if NotificationsPanelSurface}
        <MobileNotifications {NotificationsPanelSurface} {syncSummary} {syncOpen} onOpenSync={openSync} onClose={closePage} />
      {:else}
        {@render deferredSurfacePlaceholder("notifications", t("notifications.title"), closePage)}
      {/if}
    </div>
  {/if}

  {#if suspendInfo}
    <ConfirmDialog
      title={t("focusDialog.resumeTitle")}
      message={t("focusDialog.awayMessage", formatAwayDuration(suspendInfo.awaySeconds))}
      confirmLabel={t("focusDialog.resume")}
      cancelLabel={t("focusDialog.stopSessionCancel")}
      danger={false}
      onConfirm={() => { void pomodoro.dismissSuspend(true); }}
      onCancel={stopSuspendedSession}
      onDismiss={() => undefined}
    />
  {/if}
  {/if}

  {#await import("$lib/components/vault/FlaggedRollbackToast.svelte") then module}
    {@const FlaggedRollbackToast = module.default}
    <FlaggedRollbackToast />
  {/await}
  {#await import("$lib/components/sharing/ShareToastHost.svelte") then module}
    {@const ShareToastHost = module.default}
    <ShareToastHost />
  {/await}
  {#if backendReady}
    {#await import("$lib/components/sync/SyncHealthToastHost.svelte") then module}
      {@const SyncHealthToastHost = module.default}
      <SyncHealthToastHost />
    {/await}
    {#await import("$lib/components/mobile/MobileUpdatePrompt.svelte") then module}
      {@const MobileUpdatePrompt = module.default}
      <MobileUpdatePrompt offerFits={updateOfferFits} settingsOpen={page === "settings"} inert={suspendDecisionOpen} />
    {/await}
  {/if}
  {#if notesHeldEditNotice.current}
    {#await import("$lib/components/notes/conflicts/NotesHeldEditToast.svelte") then module}
      {@const NotesHeldEditToast = module.default}
      <NotesHeldEditToast />
    {/await}
  {/if}
  <!-- Temporary entry to replay the onboarding tour during development. -->
  {#if onboardingReplay.isOpen}
    {#await import("$lib/components/vault/OnboardingReplayView.svelte") then module}
      {@const OnboardingReplayView = module.default}
      <OnboardingReplayView onClose={() => onboardingReplay.close()} />
    {/await}
  {/if}
  <ConfirmationHost />
  {#if breakView}
    <MobileBreakScreen view={breakView} onIntent={sendBreakIntent} />
  {/if}
</div>
