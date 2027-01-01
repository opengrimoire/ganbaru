<script lang="ts">
  import type {
    CalendarEvent, CalendarViewMode, EventSurfaceStatus, RecurringScope,
  } from "$lib/calendar/types";
  import {
    computeViewWindow, formatDatePart,
    getWeekDays, getWorkCycleDays,
    getLocalTimezone,
  } from "$lib/calendar/utils";
  import { isTimingTooLargeMessage, isValueTooLargeMessage } from "$lib/calendar/bound-errors";
  import { useCalendar } from "$lib/stores/calendar.svelte";
  import { getCalendars } from "$lib/stores/calendars.svelte";
  import { getCalendarProjects } from "$lib/stores/calendar-projects.svelte";
  import { useProjects } from "$lib/stores/projects.svelte";
  import { calendarIdentityEmail } from "$lib/calendar/display";
  import { NO_EVENT_PLACE } from "$lib/calendar/event-place";
  import { personalEventColor } from "$lib/projects/event-default-color";
  import { eventDefaultsForPlace } from "$lib/projects/event-defaults";
  import { eventCreateDefaults } from "$lib/projects/scheduling/schedule";
  import { getPomodoro } from "$lib/stores/pomodoro.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import { calendarConflicts } from "$lib/stores/calendar-conflicts.svelte";
  import { useCalendarZoom } from "$lib/stores/calendar-zoom.svelte";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { getMobileCalendarPomodoro } from "$lib/stores/mobile-calendar-pomodoro.svelte";
  import { MOBILE_CALENDAR_CORNER_BUTTON_CLASS } from "$lib/components/mobile/calendar-pomodoro";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { technicalErrorDetail, userErrorMessage } from "$lib/i18n/user-errors";
  import { onDestroy, onMount, tick, untrack } from "svelte";
  import { getWorkspacePaneFocus } from "$lib/workspace-tabs/pane-focus";
  import { getWorkspacePaneScope } from "$lib/workspace-tabs/pane-scope";
  import {
    handlesCalendarMusicInspection,
    registerCalendarMusicInspectionTarget,
  } from "$lib/components/calendar/view/music-inspection";
  import { getNativeCalendarEditController } from "$lib/components/calendar/view/native-edit-controller.svelte";
  import type { CalendarEditDraft } from "$lib/components/calendar/view/native-edit-controller.svelte";
  import { commitDisplay, NO_COMMIT_DISPLAY, type CommitDisplaySlots } from "$lib/components/calendar/view/commit-display";
  import type { CalendarDeleteOutcome } from "$lib/api/calendar-edit";
  import { activeVaultIdentity } from "$lib/vault/active-vault";
  import CalendarX from "@lucide/svelte/icons/calendar-x";
  import Plus from "@lucide/svelte/icons/plus";
  import CalendarHeader from "./CalendarHeader.svelte";
  import { portal } from "$lib/utils/portal";
  import { cancelPendingTouchHolds, touchHoldActive, touchHoldScrollGuard } from "$lib/utils/touch-hold";
  import WeekView from "$lib/components/calendar/grid/WeekView.svelte";
  import DayView from "$lib/components/calendar/grid/DayView.svelte";
  import MonthView from "$lib/components/calendar/grid/MonthView.svelte";
  import ActionToast from "$lib/components/ui/ActionToast.svelte";
  import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { createEditSession } from "./edit-session.svelte";
  import type { EditSessionState, PanelAnchor } from "./edit-session.svelte";
  import { mark as perfMark } from "$lib/stores/perf-log.svelte";
  import { hasOnlyShortcutModifier } from "$lib/keyboard-shortcuts";
  import { getCalendarNavHandle } from "$lib/calendar/nav-handle.svelte";
  import { isPendingCreateEventId, PENDING_CREATE_ID } from "./display-events";
  import {
    activePomodoroSaveWouldStopSession,
    endActiveEventWouldStopProductivity,
    isActiveTimedCalendarEvent,
  } from "$lib/components/calendar/view/active-event-end";
  import { getCalendarEventEditLock, hasCalendarEventStarted } from "./event-edit-permissions";
  import {
    DEFAULT_DAY_HEADER_RETURN_MODE,
    type DayHeaderReturnMode,
  } from "$lib/components/calendar/view/view-navigation";
  import { createCalendarViewToastController } from "$lib/components/calendar/view/toasts.svelte";
  import {
    buildCalendarViewModel,
    createCalendarViewModelBuilder,
    calendarViewModelDays,
    type CalendarViewModel,
  } from "$lib/components/calendar/view/model";
  import { createCalendarViewConfirmationController } from "$lib/components/calendar/view/confirmation.svelte";
  import {
    createCalendarOutsideCloseAction,
    panelAnchorFromRect,
    panelAnchorFromRenderedEvent as panelAnchorFromRenderedEventElement,
  } from "$lib/components/calendar/view/panel-dom";
  import { createPersistedPomodoroSegmentsController } from "$lib/components/calendar/view/persisted-segments.svelte";
  import { createCalendarViewTargetController } from "$lib/components/calendar/view/target.svelte";
  import {
    CalendarViewPanelLifecycle,
  } from "$lib/components/calendar/view/panel-lifecycle.svelte";
  import {
    projectCalendarPanel,
    resolvePersistedCalendarPanelEvent,
    snapshotCalendarPanel,
    type PanelEditProjection,
    type PanelRenderState,
  } from "$lib/components/calendar/view/panel-projection";
  import { CalendarDragCommitController } from "$lib/components/calendar/view/drag-commit-controller";
  import {
    CalendarViewCommitService,
  } from "$lib/components/calendar/view/commit-service";
  import type { PanelSaveData } from "$lib/components/calendar/event-panel/payloads";
  import { CalendarViewDeleteController } from "$lib/components/calendar/view/delete-controller.svelte";
  import { CalendarViewNavigationController } from "$lib/components/calendar/view/navigation-controller";
  import { CalendarViewViewportController } from "$lib/components/calendar/view/viewport-controller.svelte";
  import { recallCalendarView, rememberCalendarView } from "$lib/components/calendar/view/view-memory";
  import { CalendarViewSaveController } from "$lib/components/calendar/view/save-controller.svelte";
  import {
    buildCalendarSaveFreeze,
    projectCalendarDisplay,
    projectCalendarSurfaceStatuses,
    reuseUnchangedCalendarEvents,
    visibleCalendarEvents,
  } from "$lib/components/calendar/view/display-projection";
  import { CalendarMobileSwipeController } from "$lib/components/calendar/view/mobile-swipe-controller";
  import { CalendarPinchZoomController } from "$lib/components/calendar/view/mobile-pinch-zoom";
  import { CalendarSwipePager, SETTLE_EASING_POINTS } from "$lib/components/calendar/view/mobile-swipe-pager.svelte";
  import { swipeNowDot } from "$lib/components/calendar/view/mobile-swipe-now-dot";
  import { DEFAULT_CLICK_EVENT_MINUTES, type EventCreateOrigin } from "$lib/components/calendar/grid/timed-event-drag-controller.svelte";
  import type { CalendarSwipeDirection } from "$lib/components/calendar/mobile-gestures";

  const paneScope = getWorkspacePaneScope();
  const calendarStore = useCalendar();
  const calendarsStore = getCalendars();
  const calendarProjects = getCalendarProjects();
  const projects = useProjects();
  const pomodoro = getPomodoro();
  const nativeEditor = getNativeCalendarEditController(() => pomodoro.vaultContext, "panel", paneScope);
  const directEditor = getNativeCalendarEditController(() => pomodoro.vaultContext, "direct", paneScope);
  const deleteEditor = getNativeCalendarEditController(() => pomodoro.vaultContext, "delete", paneScope);
  let viewAlive = true;
  const calendarZoom = useCalendarZoom();
  const theme = getTheme();
  const preferences = getPreferences();
  const mobileBackStack = getMobileBackStack();
  const mobilePomodoro = getMobileCalendarPomodoro();
  const { t } = getLocalization();
  const calendarBannerClass = "shrink-0 border-b border-border bg-popover px-3 py-2 text-sm";
  const toasts = createCalendarViewToastController();
  const confirm = createCalendarViewConfirmationController({
    defaultYesLabel: () => t("common.yes"),
    defaultNoLabel: () => t("common.no"),
  });
  const requestConfirm = confirm.requestConfirm;
  type CalendarCreateDefaultsInput = {
    start: string;
    end: string;
    allDay?: boolean;
  };
  type CalendarCreateDefaults = Partial<CalendarEvent>;

  const CREATE_CLOSE_GUARD_MS = 500;

  const panelLifecycle = new CalendarViewPanelLifecycle({
    importPanel: () => import("$lib/components/calendar/event-panel/EventPanel.svelte"),
    mark: perfMark,
    afterRender: (callback) => { void tick().then(callback); },
    afterPaint: (callback) => { requestAnimationFrame(callback); },
  });
  let {
    eventFilter,
    projectId = null,
    createDefaults,
    initialViewMode,
    onViewModeChange,
    mobileLayout = false,
    headerTarget = null,
  }: {
    eventFilter?: (event: CalendarEvent) => boolean;
    /** The project `eventFilter` scopes this view to, or null for the main Calendar. */
    projectId?: string | null;
    createDefaults?: (input: CalendarCreateDefaultsInput) => CalendarCreateDefaults;
    initialViewMode?: CalendarViewMode;
    onViewModeChange?: (mode: CalendarViewMode) => void;
    mobileLayout?: boolean;
    /** A host toolbar slot that shows the navigation and view controls in place of their own row. */
    headerTarget?: HTMLElement | null;
  } = $props();

  function closeSession() {
    const snapshot = snapshotCurrentPanel();
    panelLifecycle.park(snapshot);
    session.close();
  }

  function handlePanelSurfaceStatusChange(status: EventSurfaceStatus | undefined) {
    const editState = session.state;
    if (editState.mode === "create") {
      panelLifecycle.setSurfaceStatus(status, PENDING_CREATE_ID);
      return;
    }
    if (editState.mode === "edit") {
      panelLifecycle.setSurfaceStatus(status, editState.originalEvent.id);
      return;
    }
    panelLifecycle.setSurfaceStatus(undefined, undefined);
  }

  async function waitForFrames(count: number): Promise<void> {
    for (let i = 0; i < count; i++) {
      await new Promise<void>((resolve) => {
        requestAnimationFrame(() => resolve());
      });
    }
  }

  /** A pane's main Calendar comes back where it was; a Calendar inside a project view starts fresh. */
  const remembersPlace = untrack(() => eventFilter === undefined);
  const recalledPlace = remembersPlace ? recallCalendarView(paneScope) : null;

  function getInitialViewMode(): CalendarViewMode {
    return initialViewMode ?? (mobileLayout ? "day" : preferences.calendarViewMode);
  }

  let viewMode: CalendarViewMode = $state(recalledPlace?.viewMode ?? getInitialViewMode());
  let dayHeaderReturnMode: DayHeaderReturnMode = $state(
    recalledPlace?.dayHeaderReturnMode ?? DEFAULT_DAY_HEADER_RETURN_MODE,
  );
  let anchorDate: Date = $state(recalledPlace?.anchorDate ?? new Date());
  const viewportController = new CalendarViewViewportController(getLocalTimezone);
  if (recalledPlace) viewportController.scrollMinute = recalledPlace.scrollMinute;

  function getFocusIdleDefaults() {
    return {
      pauseWhenIdle: preferences.focusIdlePauseOnEventCreate,
      thresholdMinutes: preferences.focusIdleThresholdMinutes,
    };
  }

  const session = createEditSession(getFocusIdleDefaults);

  $effect(() => {
    if (session.state.mode === "create" || session.state.mode === "edit") {
      void panelLifecycle.load();
    }
  });

  // Display events are a pure overlay with no store mutation. While edits are
  // saving, preview computation is suppressed to prevent a flash: the store
  // updates before the session closes, so the preview would briefly conflict.
  let commitHolds = $state<CommitDisplaySlots>(NO_COMMIT_DISPLAY);
  const committingDisplay = $derived(commitDisplay(commitHolds));
  const suppressEditPreview = $derived(committingDisplay.suppressPreview);
  const panelCommitHidden = $derived(committingDisplay.panelHidden);
  /** Whether a touch is moving, resizing, or drawing an event on the mobile grid. */
  let mobileGridEditing = $state(false);
  /** Mounted event panel, for opening its collapsed mobile sheet from a tap on the edited event or draft. */
  let eventPanel = $state<{ revealSheet: () => boolean } | undefined>();
  const saveDisplayFreeze = $derived(committingDisplay.frozenEvents);

  // Visible viewport window. Navigation commits this target only after the
  // matching event and rail snapshots are ready.
  const viewWindow = $derived(computeViewWindow(anchorDate, viewMode));
  const multiDayRangeDays = $derived.by(() => {
    if (viewMode === "week") return getWeekDays(anchorDate);
    if (viewMode === "workweek") return getWorkCycleDays(anchorDate);
    return [];
  });

  // Keep the headless handle's cached view mode in sync so external drivers
  // (the benchmark harness) read the current value without polling. Only the primary pane drives the handle.
  $effect(() => {
    if (paneScope === "primary") getCalendarNavHandle().reportViewMode(viewMode);
  });

  /** A project's own Calendar always shows its events. */
  const hiddenProjects = $derived(eventFilter ? null : calendarProjects.hidden);

  function visibleStoreEventsForWindow(window: typeof viewWindow): CalendarEvent[] {
    return visibleCalendarEvents({
      events: calendarStore.eventsInWindow(window.start, window.end),
      visibleCalendarIds: calendarsStore.visibleIds,
      hiddenProjects,
      filter: eventFilter,
    });
  }

  const displayResult = $derived.by(() => {
    const projected = projectCalendarDisplay({
      storeEvents: calendarStore.eventsInWindow(viewWindow.start, viewWindow.end),
      frozenEvents: saveDisplayFreeze,
      state: session.state,
      createPreview: session.createPreview,
      changes: session.changes,
      dirty: session.dirty,
      nativePreview: currentNativePreview(),
      window: viewWindow,
      suppressEditPreview,
    });
    const events = visibleCalendarEvents({
      events: projected.events,
      visibleCalendarIds: calendarsStore.visibleIds,
      hiddenProjects,
      editedIds: projected.previewedIds,
      filter: eventFilter,
    });
    const visibleIds = new Set(events.map((event) => event.id));
    return { events, previewedIds: new Set([...projected.previewedIds].filter((id) => visibleIds.has(id))),
      editingId: projected.editingId && visibleIds.has(projected.editingId) ? projected.editingId : undefined };
  });

  function currentVisibleStoreEvents(): CalendarEvent[] {
    return visibleStoreEventsForWindow(viewWindow);
  }

  function currentNativePreview() {
    if (session.state.mode === "closed" || !pomodoro.vaultContext) return null;
    try {
      return nativeEditor.previewFor(commitService.editDraft(session.changes));
    } catch {
      // The preview effect exposes serialization errors while the selected card stays visible.
      return null;
    }
  }

  /** Present only the review for the current selection, scope and vault. */
  function currentDeletePreview() {
    if (session.state.mode !== "edit" || !pomodoro.vaultContext) return null;
    try {
      return deleteEditor.previewFor(currentDeleteDraft());
    } catch {
      // The deletion preview effect publishes any missing-provenance error.
      return null;
    }
  }

  /** Send the original native identity, independently of moved display dates. */
  function currentDeleteDraft(scope?: RecurringScope): CalendarEditDraft {
    const state = session.state;
    const context = pomodoro.vaultContext;
    if (state.mode !== "edit" || !context || !state.instanceEvent.recurrenceDate) {
      throw new Error("Calendar deletion requires a loaded native occurrence");
    }
    const renderZone = getLocalTimezone();
    return { ...context, sessionKey: state.sessionKey,
      edit: { kind: "delete", selection: { templateId: state.templateId,
        recurrenceDate: state.instanceEvent.recurrenceDate, scope: scope ?? session.scope }, stopActive: false },
      window: { windowStartDate: viewWindow.start.toString(), windowEndDate: viewWindow.end.toString(),
        renderZone, includeTotalEventCount: false } };
  }

  function buildSaveDisplayFreeze(): CalendarEvent[] {
    return buildCalendarSaveFreeze(displayResult.events);
  }

  const calendarIdentityById = $derived.by(() => {
    const identities = new Map<string, string>();
    for (const calendar of calendarsStore.list) {
      const identityEmail = calendarIdentityEmail(calendar);
      if (identityEmail) identities.set(calendar.id, identityEmail);
    }
    return identities;
  });

  // Identity-stable, so opening the panel or editing one occurrence leaves the other day columns untouched.
  let lastVisibleEvents: CalendarEvent[] = [];
  const visibleEvents = $derived.by(() => {
    lastVisibleEvents = reuseUnchangedCalendarEvents(lastVisibleEvents, projectCalendarSurfaceStatuses({
      events: displayResult.events,
      identityByCalendarId: calendarIdentityById,
      pendingStatus: panelLifecycle.surfaceStatus,
      pendingEventId: panelLifecycle.surfaceStatusEventId,
    }));
    return lastVisibleEvents;
  });
  const persistedSegments = createPersistedPomodoroSegmentsController({
    getSegmentVersion: () => pomodoro.segmentVersion,
    visibleStoreEventsForWindow,
  });
  const targetController = createCalendarViewTargetController({
    calendarStore,
    getAnchorDate: () => anchorDate,
    getDayHeaderReturnMode: () => dayHeaderReturnMode,
    getViewMode: () => viewMode,
    getViewWindow: () => viewWindow,
    getVisibleEventCount: () => visibleEvents.length,
    persistedSegments,
    setAnchorDate: (date) => {
      anchorDate = date;
    },
    setDayHeaderReturnMode: (mode) => {
      dayHeaderReturnMode = mode;
    },
    setPreferredViewMode: (mode) => {
      if (onViewModeChange) onViewModeChange(mode);
      else if (paneScope === "primary") preferences.setCalendarViewMode(mode);
    },
    setViewMode: (mode) => {
      viewMode = mode;
    },
  });

  $effect(() => {
    if (!calendarStore.loaded) return;
    if (!calendarStore.hasWindow(viewWindow.start, viewWindow.end)) return;
    void persistedSegments.historyVersion;
    void visibleEvents;
    persistedSegments.refreshForTarget({ mode: viewMode, date: new Date(anchorDate) });
  });
  let lastSameAnchorPrefetchKey = "";
  $effect(() => {
    if (!calendarStore.loaded) return;
    if (!calendarStore.hasWindow(viewWindow.start, viewWindow.end)) return;
    const key = `${viewMode}:${formatDatePart(anchorDate)}`;
    if (key === lastSameAnchorPrefetchKey) return;
    lastSameAnchorPrefetchKey = key;
    targetController.prefetchSameAnchor({ mode: viewMode, date: anchorDate });
    // A swipe shows the neighbor periods as soon as it starts, so the phone loads them ahead.
    if (mobileLayout) untrack(() => calendarStore.prefetchWindows(unloadedNeighborWindows()));
  });
  let bootUsablePaintMarked = false;

  $effect(() => {
    if (bootUsablePaintMarked || !calendarStore.loaded) return;
    void visibleEvents.length;
    tick().then(() => {
      requestAnimationFrame(() => {
        if (bootUsablePaintMarked || !calendarStore.loaded) return;
        bootUsablePaintMarked = true;
        perfMark("boot.usable-paint", {
          count: visibleEvents.length,
          events: calendarStore.eventCount,
        });
        // This callback runs before the frame with the events is painted, so the next one is the
        // first moment at which a person can see them.
        requestAnimationFrame(() => perfMark("boot.week-drawn"));
      });
    });
  });

  const calendarViewModelBuilder = createCalendarViewModelBuilder();
  const calendarViewModel = $derived.by(() => calendarViewModelBuilder.build({
    key: {
      storeVersion: calendarStore.indexVersion,
      windowStart: viewWindow.start.toString(),
      windowEnd: viewWindow.end.toString(),
      timezone: getLocalTimezone(),
      mode: viewMode,
    },
    events: visibleEvents,
    visibleDays: calendarViewModelDays(viewMode, anchorDate, multiDayRangeDays),
  }));
  const eventsByDay = $derived(calendarViewModel.eventsByDay);

  const suppressEditingGlow = $derived(committingDisplay.suppressGlow);
  const previewedIds = $derived(suppressEditingGlow ? new Set<string>() : displayResult.previewedIds);
  const editingId = $derived(suppressEditingGlow ? undefined : displayResult.editingId);
  const visualEditingId = $derived(
    suppressEditingGlow ? undefined : (editingId ?? panelLifecycle.pendingEditEventId),
  );

  const dragController = new CalendarDragCommitController({
    session,
    isCommitHidden: () => panelCommitHidden || saveController.saving || directEditor.committing,
    editingId: () => editingId,
    visibleEvents: () => visibleEvents,
    isRecurring,
    isActivePomodoroEvent: (event) => !isRecurring(event)
      && pomodoro.isActive
      && pomodoro.activeOccurrenceId === event.id,
    panelAnchor: panelAnchorFromRenderedEvent,
    loadPanel: () => panelLifecycle.load(),
    confirmDiscard: (action) => {
      requestConfirm(t("calendar.view.changesLost"), action, {
        title: t("calendar.view.discardUnsavedTitle"),
        yesLabel: t("calendar.view.discard"),
        noLabel: t("common.cancel"),
      });
    },
    getTemplate: calendarStore.getTemplate,
    updateEvent: persistDirectCalendarEdit,
  });
  const commitService = new CalendarViewCommitService({
    calendarStore,
    nativeEditor,
    directEditor,
    getSessionState: () => session.state,
    getBaseline: () => session.baseline,
    getScope: () => session.scope,
    getViewWindow: () => viewWindow,
    getContext: () => pomodoro.vaultContext,
    getRenderZone: getLocalTimezone,
  });
  $effect(() => {
    const state = session.state;
    const context = pomodoro.vaultContext;
    if (state.mode === "closed" || !context) {
      untrack(() => nativeEditor.update(null));
      return;
    }
    try {
      const draft = commitService.editDraft(session.changes);
      untrack(() => nativeEditor.update(draft));
    } catch (error) {
      untrack(() => {
        nativeEditor.update(null);
        nativeEditor.error = technicalErrorDetail(error) ?? t("calendar.view.previewFailed");
      });
    }
  });

  async function persistDirectCalendarEdit(event: CalendarEvent): Promise<void> {
    const toastId = toasts.showSavePendingToast(t("calendar.view.saving"));
    try {
      const original = calendarStore.eventsInWindow(viewWindow.start, viewWindow.end)
        .find((candidate) => candidate.id === event.id);
      if (!original) throw new Error("Calendar occurrence is no longer in the visible snapshot");
      await commitService.persistDirect(event, original);
      await calendarStore.refreshWindow(viewWindow.start, viewWindow.end);
      toasts.showSaveSuccessToast(toastId, t("calendar.view.saved"));
    } catch (error) {
      logPanelSaveError("panel-save", error, { ...event, description: event.description ?? "" });
      toasts.showSaveErrorToast(toastId, calendarFailureMessage(error, t("calendar.view.saveFailed")));
    }
  }

  async function retryCalendarSave(): Promise<void> {
    const editor = nativeEditor.uncertain ? nativeEditor : directEditor;
    const state = session.state;
    const retryAction = editor.pendingAction;
    let closingEdit: string | null = null;
    let closeAfterRetry = false;
    if (state.mode !== "closed" && editor === nativeEditor) {
      try {
        const draft = commitService.editDraft(session.changes, undefined, retryAction);
        closeAfterRetry = editor.matchesPending(draft);
        closingEdit = JSON.stringify(draft.edit);
      } catch (error) {
        console.warn("Calendar retry will preserve the selected draft", error);
      }
    }
    const toastId = toasts.showSavePendingToast(t("calendar.view.saving"));
    try {
      await editor.retryPending();
      calendarStore.acceptNativeEdit();
      await calendarStore.refreshWindow(viewWindow.start, viewWindow.end);
      if (closeAfterRetry && state.mode !== "closed" && session.state.mode !== "closed"
        && session.state.sessionKey === state.sessionKey) {
        try {
          if (JSON.stringify(commitService.editDraft(session.changes, undefined, retryAction).edit) === closingEdit) closeSession();
        } catch (error) {
          console.warn("Calendar retry preserved a changed draft", error);
        }
      }
      toasts.showSaveSuccessToast(toastId, t("calendar.view.saved"));
    } catch (error) {
      console.error("Calendar Save retry failed", error);
      toasts.showSaveErrorToast(toastId, calendarFailureMessage(error, t("calendar.view.saveFailed")));
    }
  }

  async function retryCalendarPreview(): Promise<void> {
    if (session.state.mode === "closed") return;
    try {
      await nativeEditor.review(commitService.editDraft(session.changes));
    } catch (error) {
      console.error("Calendar preview retry failed", error);
    }
  }

  const saveController = new CalendarViewSaveController({
    toasts,
    commitService,
    getSessionState: () => session.state,
    canEnablePomodoro: canEnablePomodoroForActiveCalendarEvent,
    isSelectedEndable: isSelectedEndableActiveOccurrence,
    wouldSaveStopSession,
    endWouldStopProductivity: selectedActiveEndWouldStopProductivity,
    confirmSaveStop: (action) => {
      requestConfirm(t("calendar.view.stopCurrentFocusSession"), action, {
        title: t("calendar.view.saveAndStopTitle"),
        yesLabel: t("calendar.view.stopAndSave"),
        noLabel: t("calendar.view.keepEditing"),
      });
    },
    confirmEndStop: (action) => {
      requestConfirm(t("calendar.view.stopCurrentFocusSession"), action, {
        title: t("calendar.view.stopFocusSessionTitle"),
        yesLabel: t("calendar.view.endEventConfirm"),
        noLabel: t("calendar.view.keepSession"),
        extraConfirmShortcut: (event) =>
          (event.key === "d" || event.key === "D") && hasOnlyShortcutModifier(event),
      });
    },
    buildFreeze: buildSaveDisplayFreeze,
    setSaveHold: (hold) => { commitHolds = { ...commitHolds, save: hold }; },
    refreshWindow: () => calendarStore.refreshWindow(viewWindow.start, viewWindow.end),
    closeSession,
    afterRender: tick,
    savePendingLabel: () => t("calendar.view.saving"),
    saveSuccessLabel: () => t("calendar.view.saved"),
    saveErrorLabel: (error) => calendarFailureMessage(error, t("calendar.view.saveFailed")),
    logError: logPanelSaveError,
  });
  const outsideClose = createCalendarOutsideCloseAction({
    closeGuardMs: CREATE_CLOSE_GUARD_MS,
    getConfirmOpen: () => !!confirm.action,
    getLastDragEndTime: () => dragController.lastDragEndTime,
    isPanelCommitHidden: () => panelCommitHidden,
    isSessionClosed: () => session.state.mode === "closed",
    keepsOpenFor: (target) => mobileDraftFollowsGrid() && target.closest("[data-day-column-shell]") !== null,
    onClose: handlePanelClose,
  });

  /**
   * Whether a touch layout keeps the open timed draft or event through grid taps, holds, and scrolls, moving it instead;
   * an event that started or is locked keeps its time, so a tap on the grid closes it.
   */
  const mobileGridMovesEdit = $derived(mobileDraftFollowsGrid());

  function mobileDraftFollowsGrid(): boolean {
    if (!mobileLayout) return false;
    const editState = session.state;
    if (editState.mode === "create") return !session.changes?.allDay;
    if (editState.mode !== "edit" || selectedEditLock.locked || panelEvent?.allDay) return false;
    return !hasCalendarEventStarted(editState.instanceEvent);
  }

  // Merged event for the panel (original + changes, so panel sees drag/resize updates)
  const panelEvent = $derived.by(() => {
    const editState = session.state;
    if (editState.mode === "edit") {
      return { ...editState.originalEvent, ...session.changes } as CalendarEvent;
    }
    return undefined;
  });

  const panelDetailsLoaded = $derived(
    session.state.mode === "edit" ? session.state.detailsLoaded : false,
  );

  // Whether clicking delete for the current event+scope would stop the
  // active pomodoro session (modal will appear). When true, the panel
  // skips its inline two-step confirmation since the modal already acts
  // as a strong confirmation step.
  const deleteWouldStopSession = $derived.by(() => {
    if (session.state.mode !== "edit") return false;
    try {
      return deleteEditor.previewFor(currentDeleteDraft())?.deletion?.requiresActiveStop ?? false;
    } catch {
      return false;
    }
  });

  const selectedEditLock = $derived.by(() => {
    const editState = session.state;
    if (editState.mode !== "edit") return { locked: false, allowArchive: false };
    return getCalendarEventEditLock(editState.instanceEvent, calendarsStore.list, {
      isActivePomodoroEvent: isSelectedActivePomodoroOccurrence(editState),
    });
  });

  function currentPanelEditProjection(): PanelEditProjection | undefined {
    const editState = session.state;
    if (editState.mode !== "edit") return undefined;
    return {
      selectedActive: isSelectedEndableActiveOccurrence(editState),
      recurring: isRecurring(editState.originalEvent),
      detailsLoaded: panelDetailsLoaded,
      locked: selectedEditLock.locked,
      allowArchive: selectedEditLock.allowArchive,
      allowPomodoroWhenReadOnly: canEnablePomodoroForActiveCalendarEvent(editState),
      deleteWouldStopSession,
      endWouldStopProductivity: selectedActiveEndWouldStopProductivity(editState),
    };
  }

  function snapshotCurrentPanel() {
    return snapshotCalendarPanel({
      state: session.state,
      changes: session.changes,
      panelEvent,
      edit: currentPanelEditProjection(),
    });
  }

  const panelRender = $derived.by<PanelRenderState | null>(() => {
    return projectCalendarPanel({
      hidden: panelCommitHidden,
      state: session.state,
      changes: session.changes,
      dirty: session.dirty,
      panelEvent,
      parked: panelLifecycle.parkedSnapshot,
      endingActiveEvent: saveController.endingActiveEvent,
      edit: currentPanelEditProjection(),
    });
  });

  const panelCalendarIdentityEmail = $derived.by(() => {
    if (!panelRender || panelRender.mode !== "edit") return undefined;
    return calendarIdentityEmail(
      calendarsStore.list.find((calendar) => calendar.id === panelRender.event.calendarId),
    );
  });
  let musicInspectionEventId = $state<string | null>(null);

  function isRecurring(event: CalendarEvent): boolean {
    return !!event.recurringParentId || !!event.recurrence;
  }

  function isLocalWritableEvent(event: CalendarEvent): boolean {
    const calendar = calendarsStore.list.find((item) => item.id === event.calendarId);
    return calendar?.source === "local" && calendar.readOnly !== true;
  }

  function isSelectedActivePomodoroOccurrence(editState: Extract<EditSessionState, { mode: "edit" }>): boolean {
    return pomodoro.isActive && editState.instanceEvent.id === pomodoro.activeOccurrenceId;
  }

  function isSelectedActiveCalendarOccurrence(editState: Extract<EditSessionState, { mode: "edit" }>): boolean {
    return isLocalWritableEvent(editState.originalEvent) && isActiveTimedCalendarEvent(editState.instanceEvent);
  }

  function isSelectedEndableActiveOccurrence(editState: Extract<EditSessionState, { mode: "edit" }>): boolean {
    return isSelectedActivePomodoroOccurrence(editState) || isSelectedActiveCalendarOccurrence(editState);
  }

  function canEnablePomodoroForActiveCalendarEvent(
    editState: Extract<EditSessionState, { mode: "edit" }>,
  ): boolean {
    return !pomodoro.isActive
      && !isRecurring(editState.originalEvent)
      && !editState.instanceEvent.pomodoroConfig
      && isSelectedActiveCalendarOccurrence(editState);
  }

  function selectedActiveEndWouldStopProductivity(
    editState: Extract<EditSessionState, { mode: "edit" }>,
  ): boolean {
    if (!isSelectedActivePomodoroOccurrence(editState)) return false;
    return endActiveEventWouldStopProductivity(
      editState.instanceEvent,
      calendarStore.eventsInWindow(viewWindow.start, viewWindow.end),
      new Date(),
    );
  }

  function effectiveRecurringScope(
    editState: Extract<EditSessionState, { mode: "edit" }>,
    requested?: RecurringScope,
  ): RecurringScope {
    return isSelectedEndableActiveOccurrence(editState) ? "this" : requested ?? session.scope;
  }

  /** Whether this save removes the active pomodoro or moves it out of the current time window. */
  function wouldSaveStopSession(data: PanelSaveData, _scope?: RecurringScope): boolean {
    if (!pomodoro.isActive || !pomodoro.activeOccurrenceId || session.state.mode !== "edit") return false;

    const editState = session.state;
    // Active recurring occurrences are isolated to this occurrence. Future
    // "following" or "all" edits in the same series do not move the active run.
    if (!isSelectedActivePomodoroOccurrence(editState)) return false;
    return activePomodoroSaveWouldStopSession(data);
  }

  /** Explain native size limits by their stable codes, and otherwise show localized text or the given fallback. */
  function calendarFailureMessage(error: unknown, fallback: string): string {
    const detail = technicalErrorDetail(error) ?? "";
    if (isTimingTooLargeMessage(detail)) return t("calendar.view.tooManyChangedOccurrences");
    if (isValueTooLargeMessage(detail)) return t("calendar.view.valueTooLarge");
    return userErrorMessage(error, fallback);
  }

  function logPanelSaveError(
    context: "enable-active-pomodoro" | "panel-save",
    error: unknown,
    data: PanelSaveData,
    scope?: RecurringScope,
  ): void {
    const editState = session.state;
    console.error("[CalendarView] event save failed", {
      context,
      mode: editState.mode,
      eventId: editState.mode === "edit" ? editState.originalEvent.id : undefined,
      scope,
      keys: Object.keys(data).sort(),
      hasPomodoroConfig: !!data.pomodoroConfig,
      allDay: !!data.allDay,
      error,
    });
  }

  function swipeViewportWidth(): number {
    return viewportController.viewWrapper?.clientWidth ?? window.innerWidth;
  }

  /** A neighbor period drawn beside the live view while a swipe moves it. */
  interface SwipePeek {
    direction: CalendarSwipeDirection;
    mode: CalendarViewMode;
    anchorDate: Date;
    days: Date[];
    model: CalendarViewModel;
  }

  /** Anchors of the neighbor periods, fixed when a swipe starts so a commit does not redraw them. */
  let swipePeekAnchors = $state<{ mode: CalendarViewMode; back: Date; forward: Date } | null>(null);
  /** Clip of the neighbor layer to the live day area, measured at rest when a swipe starts. */
  let swipePeekClip = $state("none");
  /** Live day area at rest, measured when a swipe starts. */
  let swipeDayArea: DOMRect | null = null;
  let swipeTrack = $state<HTMLElement | null>(null);
  const swipeNowDotAttachment = swipeNowDot({
    active: () => swipePager.peeking,
    settle: () => (swipePager.phase.kind === "settling" ? swipePager.phase.motion : null),
    settleEasing: SETTLE_EASING_POINTS,
    track: () => swipeTrack,
    dayArea: () => swipeDayArea,
  });

  function rangeDaysFor(mode: CalendarViewMode, date: Date): Date[] {
    if (mode === "week") return getWeekDays(date);
    if (mode === "workweek") return getWorkCycleDays(date);
    return [];
  }

  /** Windows of the neighbor periods a swipe reveals that the store has not loaded yet. */
  function unloadedNeighborWindows(): Array<ReturnType<typeof computeViewWindow>> {
    const mode = targetController.currentState().mode;
    return (["back", "forward"] as const)
      .map((direction) => computeViewWindow(targetController.targetAnchorForNavigation(direction), mode))
      .filter((window) => !calendarStore.hasWindow(window.start, window.end));
  }

  function buildSwipePeek(direction: CalendarSwipeDirection, mode: CalendarViewMode, date: Date): SwipePeek {
    const peekWindow = computeViewWindow(date, mode);
    const days = rangeDaysFor(mode, date);
    const events = projectCalendarSurfaceStatuses({
      events: visibleStoreEventsForWindow(peekWindow),
      identityByCalendarId: calendarIdentityById,
      pendingStatus: undefined,
      pendingEventId: undefined,
    });
    const model = buildCalendarViewModel({
      key: {
        storeVersion: calendarStore.indexVersion,
        windowStart: peekWindow.start.toString(),
        windowEnd: peekWindow.end.toString(),
        timezone: getLocalTimezone(),
        mode,
      },
      events,
      visibleDays: calendarViewModelDays(mode, date, days),
    });
    return { direction, mode, anchorDate: date, days, model };
  }

  const swipePeeks = $derived.by((): SwipePeek[] => {
    const anchors = swipePeekAnchors;
    if (!anchors) return [];
    return [
      buildSwipePeek("back", anchors.mode, anchors.back),
      buildSwipePeek("forward", anchors.mode, anchors.forward),
    ];
  });

  /** Handler for the read-only neighbor periods, which are inert and never raise events. */
  function ignoreSwipePeekEvent(): void {}

  const swipePager = new CalendarSwipePager({
    getViewportWidth: swipeViewportWidth,
    navigate: (direction) => {
      perfMark("nav.start", { dir: direction, source: "touch" });
      return targetController.request(
        { mode: targetController.currentState().mode, date: targetController.targetAnchorForNavigation(direction) },
        { history: false, reason: "nav" },
      );
    },
    afterRender: () => tick(),
  });

  $effect(() => {
    if (!swipePager.peeking) swipePeekAnchors = null;
  });

  /** Width of the gutter edge that stays in place while the day columns slide, the gridline width. */
  const GUTTER_EDGE_WIDTH = 1;

  /**
   * Clips the neighbor layer to the live day area, so neighbor days entering from the left slide
   * under the time gutter instead of over it. The clip stays fixed for the whole swipe, so it never
   * lags behind the moving days. It starts past the gutter edge, so the gutter edge stays in view.
   */
  function neighborLayerClip(days: DOMRect | null): string {
    const wrapper = viewportController.viewWrapper;
    if (!wrapper || !days) return "none";
    const view = wrapper.getBoundingClientRect();
    const left = Math.max(0, days.left - view.left + GUTTER_EDGE_WIDTH);
    const right = Math.max(0, view.right - days.right);
    return `inset(0 ${right}px 0 ${left}px)`;
  }

  /** Slide role of the live day columns; desktop never swipes, so its view has none. */
  const liveSwipeSlide = $derived(mobileLayout ? swipePager.slide("live") : undefined);

  const mobileSwipe = new CalendarMobileSwipeController({
    canStart: () => mobileLayout && session.state.mode === "closed" && !confirm.action,
    canClaim: () => swipePager.idle,
    onPress: swipePager.hurry,
    onSwipeStart: () => {
      const mode = targetController.currentState().mode;
      swipePeekAnchors = {
        mode,
        back: targetController.targetAnchorForNavigation("back"),
        forward: targetController.targetAnchorForNavigation("forward"),
      };
      calendarStore.prefetchWindows(unloadedNeighborWindows());
      swipeDayArea = swipePager.liveDayArea();
      swipePeekClip = neighborLayerClip(swipeDayArea);
      swipePager.start();
    },
    onSwipeMove: swipePager.move,
    onSwipeRelease: swipePager.release,
    onSwipeAbort: swipePager.abort,
  });

  const mobilePinch = new CalendarPinchZoomController({
    canStart: () => mobileLayout && !confirm.action && swipePager.idle && !mobileSwipe.claimed && !touchHoldActive(),
    onPinchStart: () => {
      mobileSwipe.reset();
      cancelPendingTouchHolds();
    },
    zoom: calendarZoom,
  });

  function handleMobileContextMenu(event: MouseEvent): void {
    if (mobileLayout) event.preventDefault();
  }

  function handleMobileTouchEditStart(): void {
    mobileSwipe.reset();
    mobileGridEditing = true;
  }

  function handleMobileTouchEditEnd(): void {
    mobileSwipe.suppressNextClick();
    mobileGridEditing = false;
  }

  onDestroy(() => {
    if (remembersPlace) {
      rememberCalendarView(paneScope, {
        anchorDate,
        viewMode,
        dayHeaderReturnMode,
        scrollMinute: viewportController.scrollMinute,
      });
    }
    viewAlive = false;
    mobileSwipe.reset();
    swipePager.destroy();
    nativeEditor.reset();
    directEditor.reset();
    deleteEditor.reset();
    void deleteController.dismissUndo();
    toasts.destroy();
  });

  let containerEl: HTMLDivElement | undefined = $state();

  const paneFocused = getWorkspacePaneFocus();
  const navigationController = new CalendarViewNavigationController({
    getViewMode: () => viewMode,
    isFocused: paneFocused,
    getSessionClosed: () => session.state.mode === "closed",
    getConfirmOpen: () => !!confirm.action,
    getViewWrapper: () => viewportController.viewWrapper,
    getVisibleEventCount: () => visibleEvents.length,
    closePanel: handlePanelClose,
    navigate: (direction, source) => navigate(direction, source),
    canRepeat: targetController.canRepeatHeldNavigation,
    waitForSettled: targetController.waitForSettled,
    mark: perfMark,
  });

  $effect(() => {
    if (!mobileLayout || session.state.mode === "closed") return;
    return mobileBackStack.activate({
      handle: handlePanelClose,
    });
  });

  onMount(() => persistedSegments.followOtherDevices());

  // Reads the open sync conflicts for event badges, and again after sync or a resolution marks them stale.
  $effect(() => {
    void calendarConflicts.revision;
    void calendarConflicts.ensure();
  });

  onMount(() => {
    const removeNavigationListeners = navigationController.installWindowListeners();
    void calendarStore.loadInitialWindow(viewWindow.start, viewWindow.end).catch((error: unknown) => {
      console.error("[calendar] initial window load failed", error);
    });
    // A Calendar tab inspects music assignments, one per split; a calendar scoped to a project leaves them to it.
    const musicInspectionTarget = { scope: paneScope, isFocused: paneFocused };
    const unregisterMusicInspection = eventFilter
      ? () => {}
      : registerCalendarMusicInspectionTarget(musicInspectionTarget);
    const inspectMusicAssignment = (event: Event) => {
      if (eventFilter || !handlesCalendarMusicInspection(musicInspectionTarget)) return;
      if (!(event instanceof CustomEvent) || typeof event.detail?.eventId !== "string") return;
      const eventId = event.detail.eventId;
      const selected = currentVisibleStoreEvents().find((candidate) => candidate.id === eventId)
        ?? calendarStore.sourceEvents.find((candidate) => candidate.id === eventId);
      if (!selected) return;
      musicInspectionEventId = selected.id;
      void handleEventClick(selected, new DOMRect(window.innerWidth / 2, window.innerHeight / 3, 0, 0));
    };
    window.addEventListener("ganbaru:inspect-music-assignment", inspectMusicAssignment);

    tick().then(() => {
      requestAnimationFrame(() => {
        perfMark("boot.first-paint", { count: visibleEvents.length });
      });
    });

    // Expose navigate / view-mode setters through the headless handle so the
    // benchmark harness (and any future scripted driver) can drive the
    // calendar without reaching into component internals. Only the primary pane registers it.
    const unregisterNav = paneScope !== "primary" ? () => {} : navigationController.registerBenchmark({
      navigate,
      setViewMode: (mode) => changeView(mode),
      setAnchorDate: (date) => {
        void targetController.request({ mode: targetController.currentState().mode, date }, {
          history: false,
          reason: "programmatic",
        });
      },
      openVisibleEvent: openVisibleEventForBenchmark,
      getVisibleEventCount: getVisibleEventCountForBenchmark,
      openCreatePanel: openCreatePanelForBenchmark,
      closePanel: closePanelForBenchmark,
      canRepeatHeldNavigation: targetController.canRepeatHeldNavigation,
      getViewMode: () => viewMode,
    });

    return () => {
      unregisterNav();
      unregisterMusicInspection();
      removeNavigationListeners();
      window.removeEventListener("ganbaru:inspect-music-assignment", inspectMusicAssignment);
      targetController.clearPending();
    };
  });

  function navigate(
    direction: "today" | "back" | "forward",
    source: "programmatic" | "wheel" | "key" | "hold-repeat" | "touch" = "programmatic",
  ) {
    perfMark("nav.start", { dir: direction, source });
    if (direction === "today") {
      void targetController.request(
        { mode: targetController.currentState().mode, date: new Date() },
        { history: false, reason: "nav" },
      );
      return;
    }

    void targetController.request(
      {
        mode: targetController.currentState().mode,
        date: targetController.targetAnchorForNavigation(direction),
      },
      { history: false, reason: "nav" },
    );
  }

  function handleWheelNavigate(direction: "back" | "forward") {
    navigate(direction, "wheel");
  }

  function changeView(mode: CalendarViewMode) {
    perfMark("view.start", { from: viewMode, to: mode });
    void targetController.request(
      { mode, date: targetController.currentState().date },
      { history: true, reason: "view" },
    );
  }

  /** What a new event without a project starts with: the saved defaults, and the color the person chose for it. */
  function noProjectCreateDefaults(start: string, end: string, allDay: boolean | undefined, origin: EventCreateOrigin): CalendarCreateDefaults {
    const defaults = eventDefaultsForPlace(projects, NO_EVENT_PLACE);
    const personalColor = personalEventColor(NO_EVENT_PLACE);
    const color = personalColor === undefined ? {} : { color: personalColor };
    if (!defaults) return color;
    return { ...color, ...eventCreateDefaults({
      defaults,
      start,
      end,
      allDay,
      keepRange: origin === "range",
      globalIdleDefaults: {
        idlePauseEnabled: preferences.focusIdlePauseOnEventCreate,
        idleThresholdMinutes: preferences.focusIdleThresholdMinutes,
      },
    }) };
  }

  async function handleEventCreate(
    start: string,
    end: string,
    allDay?: boolean,
    createAnchor?: PanelAnchor,
    origin: EventCreateOrigin = "click",
  ) {
    if (panelCommitHidden) return;

    const openCreate = async () => {
      const initialData = createDefaults?.({ start, end, allDay })
        ?? noProjectCreateDefaults(start, end, allDay, origin);
      const initialStart = initialData.start ?? start;
      const initialEnd = initialData.end ?? end;
      const initialAllDay = initialData.allDay ?? allDay;
      panelLifecycle.pendingEditEventId = undefined;
      // Track that a create operation ended (prevents click-to-close)
      dragController.markInteractionEnd();

      const anchor: PanelAnchor = createAnchor
        ?? { x: window.innerWidth / 2, y: window.innerHeight / 3, width: 0, height: 0 };

      const panelState = session.state.mode === "closed"
        ? panelLifecycle.parkedSnapshot ? "unpark" : "open"
        : "switch";
      const requestId = panelLifecycle.beginOpen("create", panelState);
      try {
        const panelReady = panelLifecycle.ensureReady(requestId);
        session.openCreate(initialStart, initialEnd, anchor, initialAllDay, initialData);
        panelLifecycle.markStateOpen(requestId);
        if (panelReady) await panelReady;
        if (!panelLifecycle.isCurrent(requestId)) return;
        panelLifecycle.markPaintDone(requestId);
      } catch (e) {
        if (panelLifecycle.recoverFailedOpen(requestId)) session.close();
        console.error("[CalendarView] open create panel failed:", e);
      }
    };

    if (session.dirty) {
      requestConfirm(
        t("calendar.view.changesLost"),
        openCreate,
        {
          title: t("calendar.view.discardUnsavedTitle"),
          yesLabel: t("calendar.view.discard"),
          noLabel: t("common.cancel"),
        },
      );
      return;
    }

    await openCreate();
  }

  /** Create from a press on the grid; on a touch layout with an open timed draft, the press moves the draft instead. */
  function handleGridEventCreate(
    start: string,
    end: string,
    allDay?: boolean,
    createAnchor?: PanelAnchor,
    origin?: EventCreateOrigin,
  ): Promise<void> {
    if (!allDay && !panelCommitHidden && mobileDraftFollowsGrid()) {
      dragController.markInteractionEnd();
      session.updateChanges({ start, end });
      return Promise.resolve();
    }
    return handleEventCreate(start, end, allDay, createAnchor, origin);
  }

  function formatMinuteOfDay(minute: number): string {
    const hour = Math.floor(minute / 60);
    const minutePart = minute % 60;
    return `${String(hour).padStart(2, "0")}:${String(minutePart).padStart(2, "0")}`;
  }

  function openMobileEventCreate(target: HTMLButtonElement): void {
    const today = new Date();
    const isAnchorToday = formatDatePart(anchorDate) === formatDatePart(today);
    const start = new Date(anchorDate);
    start.setHours(0, 0, 0, 0);
    const startMinute = isAnchorToday
      ? Math.ceil((today.getHours() * 60 + today.getMinutes()) / 30) * 30
      : 9 * 60;
    start.setMinutes(startMinute);
    const end = new Date(start.getTime() + DEFAULT_CLICK_EVENT_MINUTES * 60 * 1000);
    const rect = target.getBoundingClientRect();
    void handleEventCreate(
      `${formatDatePart(start)} ${formatMinuteOfDay(start.getHours() * 60 + start.getMinutes())}`,
      `${formatDatePart(end)} ${formatMinuteOfDay(end.getHours() * 60 + end.getMinutes())}`,
      false,
      { x: rect.left, y: rect.top, width: rect.width, height: rect.height },
    );
  }

  function panelAnchorFromRenderedEvent(eventId: string): PanelAnchor {
    return panelAnchorFromRenderedEventElement(containerEl, eventId);
  }

  async function handleEventClick(event: CalendarEvent, rect?: DOMRect): Promise<void> {
    if (panelCommitHidden) return;
    if (isPendingCreateEventId(event.id)) {
      // A tap on the draft opens its collapsed sheet; the release of a drag on it does not.
      if (mobileLayout && Date.now() - dragController.lastDragEndTime >= CREATE_CLOSE_GUARD_MS) eventPanel?.revealSheet();
      return;
    }

    // Already editing this exact event. A clean panel is just a peek and can
    // be toggled closed. Dirty edits stay open so the event click does not
    // trigger discard confirmation.
    if (session.state.mode === "edit" && (
      session.state.originalEvent.id === event.id || editingId === event.id
    )) {
      if (mobileLayout && eventPanel?.revealSheet()) return;
      if (!session.dirty) handlePanelClose();
      return;
    }

    const persistedEvent = resolvePersistedCalendarPanelEvent(
      event.id,
      calendarStore.eventsInWindow(viewWindow.start, viewWindow.end),
    );
    if (!persistedEvent) return;
    const anchor = panelAnchorFromRect(rect);

    const openEvent = async () => {
      panelLifecycle.pendingEditEventId = event.id;
      const panelState = session.state.mode === "closed"
        ? panelLifecycle.parkedSnapshot ? "unpark" : "open"
        : "switch";
      const requestId = panelLifecycle.beginOpen("edit", panelState);
      try {
        const lookupId = persistedEvent.recurringParentId ?? persistedEvent.id;
        const [fullEvent] = await Promise.all([
          calendarStore.loadPanelEvent(lookupId).then((full) => {
            panelLifecycle.markDetailsReady(requestId, !!full);
            return full;
          }),
          panelLifecycle.ensureReady(requestId) ?? Promise.resolve(),
        ]);
        if (!panelLifecycle.isCurrent(requestId)) return;
        const hydratedEvent = resolvePersistedCalendarPanelEvent(
          event.id,
          calendarStore.eventsInWindow(viewWindow.start, viewWindow.end),
          fullEvent,
        );
        if (!hydratedEvent) {
          panelLifecycle.recoverFailedOpen(requestId);
          return;
        }
        if (isRecurring(hydratedEvent)) {
          session.openEdit(hydratedEvent, anchor, hydratedEvent, !!fullEvent);
        } else {
          session.openEdit(hydratedEvent, anchor, undefined, !!fullEvent);
        }
        panelLifecycle.markStateOpen(requestId);
        panelLifecycle.markPaintDone(requestId);
      } catch (e) {
        panelLifecycle.recoverFailedOpen(requestId);
        console.error("[CalendarView] open event failed:", e);
      } finally {
        if (panelLifecycle.isCurrent(requestId)) panelLifecycle.pendingEditEventId = undefined;
      }
    };

    if (session.dirty) {
      requestConfirm(
        t("calendar.view.changesLost"),
        async () => { await openEvent(); },
        {
          title: t("calendar.view.discardUnsavedTitle"),
          yesLabel: t("calendar.view.discard"),
          noLabel: t("common.cancel"),
        },
      );
      return;
    }

    await openEvent();
  }

  function handleEventPrefetch(event: CalendarEvent) {
    if (event.id === PENDING_CREATE_ID || event.id.startsWith(PENDING_CREATE_ID + "::")) return;
    const persistedEvent = resolvePersistedCalendarPanelEvent(
      event.id,
      calendarStore.eventsInWindow(viewWindow.start, viewWindow.end),
    );
    if (persistedEvent) {
      calendarStore.prefetchPanelEvent(persistedEvent.recurringParentId ?? persistedEvent.id);
    }
  }

  async function openVisibleEventForBenchmark(index: number): Promise<boolean> {
    const event = visibleEvents.filter((item) => !item.id.startsWith(PENDING_CREATE_ID))[index];
    if (!event) return false;
    await handleEventClick(event);
    await tick();
    await waitForFrames(2);
    return true;
  }

  function getVisibleEventCountForBenchmark(): number {
    return visibleEvents.filter((item) => !item.id.startsWith(PENDING_CREATE_ID)).length;
  }

  async function openCreatePanelForBenchmark(
    start: string,
    end: string,
    allDay?: boolean,
  ): Promise<boolean> {
    await handleEventCreate(start, end, allDay);
    await tick();
    await waitForFrames(2);
    return true;
  }

  async function closePanelForBenchmark(): Promise<void> {
    handlePanelClose();
    await tick();
    await waitForFrames(2);
  }

  const handleEventUpdate = (event: CalendarEvent): Promise<void> => dragController.handle(event);

  function handlePanelChange(data: Partial<CalendarEvent>) {
    session.updateChanges(data);
  }

  function handlePanelInitialSync(data: Partial<CalendarEvent>) {
    session.setInitialChanges(data);
  }

  function handleScopeChange(newScope: RecurringScope) {
    session.updateScope(newScope);
  }

  function handlePanelClose() {
    if (panelCommitHidden) return;
    panelLifecycle.invalidate();
    if (session.dirty) {
      requestConfirm(
        t("calendar.view.changesLost"),
        async () => { closeSession(); },
        {
          title: t("calendar.view.discardUnsavedTitle"),
          yesLabel: t("calendar.view.discard"),
          noLabel: t("common.cancel"),
        },
      );
      return;
    }
    closeSession();
  }

  const handlePanelSave = (data: PanelSaveData, scope?: RecurringScope): Promise<boolean> =>
    saveController.save(data, scope);
  const handleEndEvent = (data: PanelSaveData, scope?: RecurringScope): Promise<void> =>
    saveController.end(data, scope);
  const confirmMeetingMusic = (proceed: () => Promise<void>): void => {
    requestConfirm(t("calendar.view.meetingMusicMessage"), proceed, {
      title: t("calendar.view.meetingMusicTitle"),
      yesLabel: t("calendar.view.saveWithMusic"),
      noLabel: t("calendar.view.keepEditing"),
    });
  };

  function eventDeleteOutcomeLabel(outcome: CalendarDeleteOutcome): string {
    if (outcome === "archive") return t("calendar.view.eventArchived");
    if (outcome === "mixed") return t("calendar.view.eventsDeletedAndArchived");
    return t("calendar.view.eventDeleted");
  }

  function eventDeletePendingLabel(outcome: CalendarDeleteOutcome): string {
    if (outcome === "archive") return t("calendar.view.archiving");
    if (outcome === "mixed") return t("calendar.view.deletingAndArchiving");
    return t("calendar.view.deleting");
  }

  const deleteController = new CalendarViewDeleteController({
    calendarStore,
    nativeEditor: deleteEditor,
    toasts,
    getWindow: () => viewWindow,
    getEvents: currentVisibleStoreEvents,
    canPresent: (review) => viewAlive && (!review || activeVaultIdentity() === review.vaultId),
    isCurrent: (input) => {
      if (!viewAlive || session.state.mode !== "edit" || session.state.sessionKey !== input.sessionKey) return false;
      try {
        const current = currentDeleteDraft();
        return current.vaultId === input.vaultId && current.vaultGeneration === input.vaultGeneration
          && JSON.stringify(current.edit) === JSON.stringify(input.edit);
      } catch { return false; }
    },
    setDeleteHold: (hold) => { commitHolds = { ...commitHolds, delete: hold }; },
    closeSession,
    pendingLabel: eventDeletePendingLabel,
    outcomeLabel: eventDeleteOutcomeLabel,
    errorLabel: (error) => calendarFailureMessage(error, t("calendar.view.deleteFailed")),
  });
  const undoDeletedEvent = (): Promise<void> => deleteController.undoCurrent();


  function reportDeleteError(error: unknown): void {
    const label = calendarFailureMessage(error, t("calendar.view.deleteFailed"));
    const toastId = toasts.showSavePendingToast(label);
    toasts.showSaveErrorToast(toastId, label);
  }

  /** Whether a deletion is being reviewed before it commits; the panel hides from the press on. */
  let deleteReviewing = $state(false);

  async function handleDelete(id: string, scope?: RecurringScope): Promise<void> {
    try {
      deleteReviewing = true;
      if (session.state.mode !== "edit" || session.state.instanceEvent.id !== id) throw new Error("Calendar deletion selection changed");
      const input = currentDeleteDraft(scope);
      const review = await deleteEditor.reviewDeletion(input);
      if (!review.deletion) throw new Error("Native Calendar deletion review is unavailable");
      const outcome = review.deletion.outcome;
      if (review.deletion.requiresActiveStop) {
        // The stop confirmation asks about the open event, so the panel shows again beneath it.
        deleteReviewing = false;
        requestConfirm(
          outcome === "archive"
            ? t("calendar.view.stopBeforeArchived")
            : t("calendar.view.stopBeforeDeleted"),
          async () => {
            try { await deleteController.execute(input, review, true); }
            catch (error) { reportDeleteError(error); }
          },
          {
            title: outcome === "archive"
              ? t("calendar.view.stopAndArchiveEventTitle")
              : t("calendar.view.stopAndDeleteEventTitle"),
            yesLabel: outcome === "archive"
              ? t("calendar.view.stopAndArchive")
              : t("calendar.view.stopAndDelete"),
            noLabel: t("calendar.view.keepSession"),
            extraConfirmShortcut: (e) =>
              (e.key === "d" || e.key === "D") && hasOnlyShortcutModifier(e),
          },
        );
        return;
      }

      await deleteController.execute(input, review, false);
    } catch (error) { reportDeleteError(error); }
    finally { deleteReviewing = false; }
  }

  $effect(() => {
    if (deleteEditor.committing || deleteEditor.uncertain || deleteEditor.resultPending) return;
    if (session.state.mode !== "edit" || !pomodoro.vaultContext) {
      untrack(() => deleteEditor.update(null));
      return;
    }
    try {
      const input = currentDeleteDraft();
      untrack(() => deleteEditor.update(input));
    } catch (error) {
      untrack(() => { deleteEditor.update(null); deleteEditor.error = technicalErrorDetail(error) ?? t("calendar.view.deleteFailed"); });
    }
  });

  function handleDayClickFromMonth(date: Date) {
    void targetController.request({ mode: "day", date }, { history: true, reason: "view" });
  }

  function handleWeekDayHeaderClick(date: Date) {
    void targetController.request({ mode: "day", date }, { history: true, reason: "view" });
  }

  function handleDayHeaderClick() {
    void targetController.request(
      { mode: dayHeaderReturnMode, date: targetController.currentState().date },
      { history: true, reason: "view" },
    );
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<!-- The mobile edge fade would mask the time grid under its sticky headers, so the Calendar opts out of it. -->
<div bind:this={containerEl} use:outsideClose data-mobile-scroll-fade-off class="relative flex h-full flex-col select-none overflow-hidden">
  {#snippet header(embedded: boolean)}
    <CalendarHeader
      {anchorDate}
      {viewMode}
      {mobileLayout}
      {embedded}
      {projectId}
      onNavigate={navigate}
      onViewChange={changeView}
      onDaySelect={(date) => {
        void targetController.request({ mode: targetController.currentState().mode, date }, {
          history: false,
          reason: "programmatic",
        });
      }}
    />
  {/snippet}
  {#if headerTarget}
    <div class="flex shrink-0 select-none" use:portal={headerTarget}>
      {@render header(true)}
    </div>
  {:else}
    {@render header(false)}
  {/if}

  {#if (deleteEditor.uncertain || deleteEditor.resultPending) && !deleteController.completing}
    <Notice
      class={calendarBannerClass}
      role="status"
      tone="warning"
      copy={false}
      message={t(deleteEditor.uncertain ? "calendar.view.deleteUncertain" : "calendar.view.deleteRefreshPending")}
      onRetry={() => (deleteEditor.committing ? undefined : deleteController.retry())}
    />
  {:else if nativeEditor.uncertain || directEditor.uncertain}
    <Notice
      class={calendarBannerClass}
      role="status"
      tone="warning"
      copy={false}
      message={t("calendar.view.saveUncertain")}
      onRetry={() => (nativeEditor.committing || directEditor.committing ? undefined : retryCalendarSave())}
    />
  {:else if nativeEditor.error && session.state.mode !== "closed" && !nativeEditor.committing && !panelCommitHidden}
    <Notice
      class={calendarBannerClass}
      role="status"
      message={t("calendar.view.previewFailed")}
      copy={nativeEditor.error}
      onRetry={retryCalendarPreview}
    />
  {/if}

  {#if persistedSegments.unavailable}
    <Notice
      class={calendarBannerClass}
      role="status"
      icon={CalendarX}
      copy={false}
      message={t("calendar.view.historyUnavailable")}
      onRetry={() => persistedSegments.refreshForTarget({ mode: viewMode, date: new Date(anchorDate) })}
    />
  {/if}

  {#if calendarStore.expansionDiagnostics.length > 0}
    <Notice
      class={calendarBannerClass}
      role="status"
      tone="warning"
      icon={CalendarX}
      message={t("calendar.view.eventsUnreadable", calendarStore.expansionDiagnostics.length)}
      copy={calendarStore.expansionDiagnostics
        .map((diagnostic) => `${diagnostic.event_id}: ${diagnostic.message}`)
        .join("\n")}
    />
  {/if}

  {#if calendarStore.omittedTemplateCount > 0}
    <Notice
      class={calendarBannerClass}
      role="status"
      tone="warning"
      icon={CalendarX}
      copy={false}
      message={t("calendar.view.eventsOmitted", calendarStore.omittedTemplateCount)}
    />
  {/if}

  {#if calendarStore.windowLoadFailed}
    <Notice
      class={calendarBannerClass}
      role="status"
      tone="warning"
      icon={CalendarX}
      copy={false}
      message={t("calendar.view.eventsLoadFailed")}
      onRetry={() => calendarStore.retryWindow()}
    />
  {/if}

  <div
    bind:this={viewportController.viewWrapper}
    class="min-w-0 flex-1 overflow-hidden"
    style="background-color: var(--cal-bg); touch-action: {mobileLayout ? 'pan-y' : 'auto'};"
    {@attach touchHoldScrollGuard}
    {@attach mobilePinch.attach}
    {@attach mobileSwipe.scrollGuard}
    onpointerdowncapture={mobileSwipe.handleStart}
    onclickcapture={mobileSwipe.handleClick}
    oncontextmenu={handleMobileContextMenu}
  >
    <div
      bind:this={swipeTrack}
      class="swipe-track relative h-full min-h-0"
      data-swiping={swipePager.peeking ? "" : undefined}
    >
    {#if viewMode === "week" || viewMode === "workweek"}
      <WeekView
        {anchorDate}
        days={multiDayRangeDays}
        events={visibleEvents}
        positionedTimedEventsByDay={calendarViewModel.positionedTimedEventsByDay}
        positionedAllDayEvents={calendarViewModel.positionedAllDayEvents}
        theme={theme.current}
        timezones={viewportController.timezones}
        timezoneAbbreviationMode={viewportController.timezoneAbbreviationMode}
        editingId={visualEditingId}
        gridMovesEdit={mobileGridMovesEdit}
        {previewedIds}
        persistedSegmentsByEvent={persistedSegments.byEvent}
        otherDeviceRun={persistedSegments.otherDeviceRun}
        initialScrollMinute={viewportController.scrollMinute}
        onScrollChange={(minute) => { viewportController.scrollMinute = minute; }}
        onEventClick={handleEventClick}
        onEventPrefetch={handleEventPrefetch}
        onEventUpdate={handleEventUpdate}
        onEventCreate={handleGridEventCreate}
        onAddTimezone={(timezone) => viewportController.addTimezone(timezone)}
        onRemoveTimezone={(index) => viewportController.removeTimezone(index)}
        onReorderTimezone={(from, to) => viewportController.reorderTimezone(from, to)}
        onTimezoneAbbreviationModeChange={(mode) => { viewportController.timezoneAbbreviationMode = mode; }}
        onWheelNavigate={handleWheelNavigate}
        onDayHeaderClick={handleWeekDayHeaderClick}
        {mobileLayout}
        swipeSlide={liveSwipeSlide}
        onMobileTouchEditStart={handleMobileTouchEditStart}
        onMobileTouchEditEnd={handleMobileTouchEditEnd}
      />
    {:else if viewMode === "day"}
      <DayView
        {anchorDate}
        events={visibleEvents}
        positionedTimedEventsByDay={calendarViewModel.positionedTimedEventsByDay}
        allDayEventsByDay={calendarViewModel.allDayEventsByDay}
        theme={theme.current}
        timezones={viewportController.timezones}
        timezoneAbbreviationMode={viewportController.timezoneAbbreviationMode}
        editingId={visualEditingId}
        gridMovesEdit={mobileGridMovesEdit}
        {previewedIds}
        persistedSegmentsByEvent={persistedSegments.byEvent}
        otherDeviceRun={persistedSegments.otherDeviceRun}
        initialScrollMinute={viewportController.scrollMinute}
        onScrollChange={(minute) => { viewportController.scrollMinute = minute; }}
        onEventClick={handleEventClick}
        onEventPrefetch={handleEventPrefetch}
        onEventUpdate={handleEventUpdate}
        onEventCreate={handleGridEventCreate}
        onAddTimezone={(timezone) => viewportController.addTimezone(timezone)}
        onRemoveTimezone={(index) => viewportController.removeTimezone(index)}
        onReorderTimezone={(from, to) => viewportController.reorderTimezone(from, to)}
        onTimezoneAbbreviationModeChange={(mode) => { viewportController.timezoneAbbreviationMode = mode; }}
        onWheelNavigate={handleWheelNavigate}
        onDayHeaderClick={handleDayHeaderClick}
        allowPointerEditing={true}
        {mobileLayout}
        swipeSlide={liveSwipeSlide}
        onMobileTouchEditStart={handleMobileTouchEditStart}
        onMobileTouchEditEnd={handleMobileTouchEditEnd}
      />
    {:else}
      <div class="h-full" {@attach liveSwipeSlide}>
        <MonthView
          {anchorDate}
          {eventsByDay}
          theme={theme.current}
          onDayClick={handleDayClickFromMonth}
          onEventClick={handleEventClick}
          onEventPrefetch={handleEventPrefetch}
          onRequestPanelClose={handlePanelClose}
          onWheelNavigate={handleWheelNavigate}
        />
      </div>
    {/if}
    {#each swipePeeks as peek (peek.direction)}
      <!-- Overlays the live view without painting; only its slides show, entering beside the live days. -->
      <div class="pointer-events-none invisible absolute inset-0 z-45" style:clip-path={swipePeekClip} inert aria-hidden="true">
        {#if peek.mode === "week" || peek.mode === "workweek"}
          <WeekView
            anchorDate={peek.anchorDate}
            days={peek.days}
            events={peek.model.events}
            positionedTimedEventsByDay={peek.model.positionedTimedEventsByDay}
            positionedAllDayEvents={peek.model.positionedAllDayEvents}
            theme={theme.current}
            timezones={viewportController.timezones}
            timezoneAbbreviationMode={viewportController.timezoneAbbreviationMode}
            persistedSegmentsByEvent={persistedSegments.byEvent}
            otherDeviceRun={persistedSegments.otherDeviceRun}
            initialScrollMinute={viewportController.scrollMinute}
            onEventClick={ignoreSwipePeekEvent}
            onEventUpdate={ignoreSwipePeekEvent}
            onEventCreate={ignoreSwipePeekEvent}
            {mobileLayout}
            swipeSlide={swipePager.slide(peek.direction)}
            peek
          />
        {:else if peek.mode === "day"}
          <DayView
            anchorDate={peek.anchorDate}
            events={peek.model.events}
            positionedTimedEventsByDay={peek.model.positionedTimedEventsByDay}
            allDayEventsByDay={peek.model.allDayEventsByDay}
            theme={theme.current}
            timezones={viewportController.timezones}
            timezoneAbbreviationMode={viewportController.timezoneAbbreviationMode}
            persistedSegmentsByEvent={persistedSegments.byEvent}
            otherDeviceRun={persistedSegments.otherDeviceRun}
            initialScrollMinute={viewportController.scrollMinute}
            onEventClick={ignoreSwipePeekEvent}
            onEventUpdate={ignoreSwipePeekEvent}
            onEventCreate={ignoreSwipePeekEvent}
            {mobileLayout}
            swipeSlide={swipePager.slide(peek.direction)}
            peek
          />
        {:else}
          <div class="h-full" style:visibility="visible" {@attach swipePager.slide(peek.direction)}>
            <MonthView
              anchorDate={peek.anchorDate}
              eventsByDay={peek.model.eventsByDay}
              theme={theme.current}
              onDayClick={ignoreSwipePeekEvent}
              onEventClick={ignoreSwipePeekEvent}
            />
          </div>
        {/if}
      </div>
    {/each}
    {#if mobileLayout}
      <!-- Current-time dot that stays above the time gutter while the day columns slide. -->
      <div
        class="pointer-events-none absolute left-0 top-0 z-46 size-2.5 rounded-full"
        style="background-color: var(--cal-current-time);"
        aria-hidden="true"
        {@attach swipeNowDotAttachment}
      ></div>
    {/if}
    </div>
  </div>

  {#if mobileLayout}
    <!-- The phone shell's Pomodoro square stacks above the create button. -->
    <div class="absolute bottom-4 right-4 z-50 flex flex-col items-center gap-3">
      {#if mobilePomodoro.current}{@render mobilePomodoro.current()}{/if}
      <button
        type="button"
        aria-label={t("mobile.createEvent")}
        onclick={(event) => openMobileEventCreate(event.currentTarget)}
        class={MOBILE_CALENDAR_CORNER_BUTTON_CLASS}
      >
        <Plus size={25} strokeWidth={2} aria-hidden="true" />
      </button>
    </div>
  {/if}

  {#if confirm.action}
    <ConfirmDialog
      title={confirm.title}
      message={confirm.message}
      confirmLabel={confirm.yesLabel}
      cancelLabel={confirm.noLabel}
      extraConfirmShortcut={confirm.extraShortcut}
      onConfirm={confirm.confirmYes}
      onCancel={confirm.confirmNo}
    />
  {/if}

  <!-- Floating event panel -->
  {#if panelLifecycle.component && panelRender}
    {@const Panel = panelLifecycle.component}
    {@const render = panelRender}
    <Panel
      bind:this={eventPanel}
      {mobileLayout}
      gridEditing={mobileGridEditing}
      revealEventId={visualEditingId}
      followsGrid={mobileDraftFollowsGrid()}
      parked={render.parked}
      mode={render.mode}
      panelSessionKey={render.sessionKey}
      start={render.start}
      end={render.end}
      event={render.mode === "edit" ? render.event : undefined}
      initialCreateData={render.mode === "create" ? render.initialCreateData : undefined}
      recurringScopeEnabled={render.mode === "edit" ? render.recurringScopeEnabled : false}
      anchor={render.anchor}
      initialAllDay={render.initialAllDay}
      detailsLoaded={render.detailsLoaded}
      externalDirty={render.externalDirty}
      initialSyncSeeded
      readOnly={render.readOnly || saveController.saving}
      allowDeleteWhenReadOnly={render.allowDeleteWhenReadOnly && !saveController.saving}
      allowPomodoroWhenReadOnly={render.allowPomodoroWhenReadOnly && !saveController.saving}
      skipInlineDeleteConfirm={render.skipInlineDeleteConfirm}
      inlineEndEventConfirm={render.mode === "edit" ? render.inlineEndEventConfirm : false}
      lockStartControls={render.mode === "edit" ? render.endActiveEventAvailable : false}
      openMusicSection={render.mode === "edit" && render.event.id === musicInspectionEventId}
      calendarIdentityEmail={panelCalendarIdentityEmail}
      loadFullEvent={calendarStore.loadPanelEvent}
      onSave={handlePanelSave}
      {confirmMeetingMusic}
      deletionOutcome={currentDeletePreview()?.deletion?.outcome}
      deletionOutcomePending={!currentDeletePreview() && !deleteEditor.error}
      concealed={saveController.saving || deleteReviewing || deleteController.completing}
      onDelete={render.mode === "edit" && !render.parked ? handleDelete : undefined}
      onEndEvent={render.mode === "edit" && !render.parked && render.endActiveEventAvailable
        ? handleEndEvent
        : undefined}
      onChange={handlePanelChange}
      onInitialSync={handlePanelInitialSync}
      onClose={handlePanelClose}
      onScopeChange={handleScopeChange}
      onSurfaceStatusChange={handlePanelSurfaceStatusChange}
    />
  {/if}

  {#if toasts.deleteUndoToast}
    {@const deleteToast = toasts.deleteUndoToast}
    <ActionToast
      message={deleteToast.label}
      actionLabel={!deleteToast.pending && deleteToast.restore ? t("calendar.view.undo") : undefined}
      reserveActionLabel={t("calendar.view.undo")}
      controlsVisible={!deleteToast.pending}
      dismissLabel={t("calendar.view.dismissEventNotification")}
      undoes
      onAction={undoDeletedEvent}
      onDismiss={() => deleteController.dismissUndo()}
    />
  {/if}


  {#if toasts.saveToast}
    {@const saveToast = toasts.saveToast}
    <ActionToast
      message={saveToast.message}
      variant={saveToast.variant}
      stacked={!!toasts.deleteUndoToast}
      controlsVisible={!saveToast.pending}
      dismissLabel={t("calendar.view.dismissSaveNotification")}
      onDismiss={() => toasts.dismissSaveToastIfCurrent(saveToast.id)}
    />
  {/if}

</div>

<style>
  /* The floating dot stands in for the dots the day columns paint while they slide. */
  .swipe-track[data-swiping] :global([data-now-dot]) {
    visibility: hidden;
  }

  /* The gutter keeps its edge while the first day column, which paints it at rest, slides away. */
  .swipe-track[data-swiping] :global([data-gutter-edge]) {
    display: block;
  }
</style>
