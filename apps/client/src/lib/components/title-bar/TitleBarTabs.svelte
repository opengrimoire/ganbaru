<script lang="ts" module>
  /**
   * Transparent image the platform drags under the pointer. It is created once, ahead of any drag, because a
   * drag image must already be loaded when the drag starts.
   */
  const EMPTY_DRAG_IMAGE = (() => {
    const image = new Image(1, 1);
    image.src = "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";
    return image;
  })();
</script>

<script lang="ts">
  import { flushSync, tick, untrack } from "svelte";
  import Plus from "@lucide/svelte/icons/plus";
  import X from "@lucide/svelte/icons/x";
  import { getEventColor } from "$lib/calendar/utils";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { formatShortcut } from "$lib/keyboard-shortcuts";
  import { getPreferences } from "$lib/stores/preferences.svelte";
  import { getTheme } from "$lib/stores/theme.svelte";
  import {
    TAB_ARRIVAL_TIMEOUT_MS,
    getWorkspaceTabs,
    type LiveTabDrag,
    type TabDragEnd,
  } from "$lib/stores/workspace-tabs.svelte";
  import { cn } from "$lib/utils";
  import { createSteadyPointerFilter, waitForPointerTravel } from "$lib/utils/hover-suppression";
  import { textOverflowAction } from "$lib/utils/scroll-overflow";
  import {
    expandedWorkspaceTabs,
    type WorkspaceTab,
    type WorkspaceTabGroup,
    type WorkspaceTabsPlace,
  } from "$lib/workspace-tabs/model";
  import {
    workspaceTabFullLabel,
    workspaceTabGroupLabel,
    workspaceTabLabel,
    workspaceTabPositionShortcut,
  } from "$lib/workspace-tabs/presentation";
  import WorkspaceTabIcon from "$lib/components/workspace-tabs/WorkspaceTabIcon.svelte";
  import {
    tabDragLeftBar,
    groupStripPlace,
    tabDragPassedTrack,
    tabStripPlace,
    tabStripRight,
    tabStripVisualLeft,
    type TabStripSlot,
    type TabStripUnit,
  } from "$lib/workspace-tabs/strip-drag";
  import {
    tabStripItems,
    tabStripLabelKey,
    withVisitingGroup,
    withVisitingTab,
  } from "$lib/workspace-tabs/strip-items";
  import WorkspaceSearchTab from "$lib/components/workspace-tabs/WorkspaceSearchTab.svelte";
  import TitleBarTabGroupEditor from "./TitleBarTabGroupEditor.svelte";
  import { TabDepartures } from "./tab-departures.svelte";
  import { RESIZE_ANIMATION_ID, TabStripResize, heldTabWidth } from "./tab-strip-resize";
  import {
    TAB_WINDOW_DRAG_MIME,
    dragEndedOutsideWindow,
    tabWindowDragData,
    tearOffWindowPosition,
    type ScreenPoint,
    type TabDragGrab,
    type TabGroupDragStarted,
  } from "$lib/windows/tab-windows";

  let {
    pomodoroMenuOpen,
    onVolumeWheel,
    onOpenContextMenu,
    trackEnd,
  }: {
    pomodoroMenuOpen: boolean;
    onVolumeWheel: (event: WheelEvent) => void;
    onOpenContextMenu: (event: MouseEvent, tabId: string) => void;
    /** Empty title bar space after the strip; a tab dragged past its end leaves the bar. */
    trackEnd: HTMLElement | undefined;
  } = $props();

  /** Where a tab goes back to, with its group, which is dropped meanwhile when the tab was its only one. */
  interface TabOrigin {
    place: WorkspaceTabsPlace;
    group: WorkspaceTabGroup | null;
  }

  /** The colored line under a group, from its label to its last tab, in strip coordinates. */
  interface GroupLine {
    id: string;
    left: number;
    width: number;
  }

  /** The dragged tab while this window holds it, measured in this strip. */
  interface HeldTabDrag extends TabDragGrab {
    id: string;
    /** Whether the tab may open in a new window of its own, which a window's last tab may not. */
    canTearOff: boolean;
  }

  /** A drag that started on one of this window's tabs, whose element must stay in the page until the drag ends. */
  interface NativeTabDrag {
    tab: WorkspaceTab;
    /** Puts the tab back where it started when the drag is cancelled. */
    origin: TabOrigin | null;
  }

  /**
   * Where a dragged group is: in the strip, pulled off the bar, or outside the window. Dropped off the bar it is
   * released until its drag ends, since the drag needs its label in the page, and then leaves for a new window.
   */
  type GroupDragStage =
    | { at: "strip" | "offBar" | "outside" | "leaving" }
    | { at: "released"; screen: ScreenPoint | null };

  /** A group of this window dragged by its label, with where the pointer holds the label and the label's width. */
  interface GroupDrag extends TabDragGrab {
    groupId: string;
    stage: GroupDragStage;
    /** Whether the group may open in a new window, which a group holding every tab of its window may not. */
    canTearOff: boolean;
    /** Puts the group back where it started when the drag is cancelled, or null with no other tab around it. */
    origin: WorkspaceTabsPlace | null;
    /** The group's tab that was shown when the drag started, which shows again once the group is back in the strip. */
    shownTabId: string | null;
  }

  const TAB_REORDER_MIME = "application/x-ganbaru-workspace-tab";
  const GROUP_REORDER_MIME = "application/x-ganbaru-workspace-tab-group";
  /** How long tabs take to slide into their new slots, to settle when dropped, and to resize as others open and close. */
  const TAB_SLIDE_MS = 220;
  /** Ease-out curve of those slides, matching the cubic ease-out of the strip's reorder animation. */
  const TAB_EASE = "cubic-bezier(0.33, 1, 0.68, 1)";
  /** Marks the animations that slide tabs and the new tab button into place, apart from the page's other animations. */
  const SLIDE_ANIMATION_ID = "titlebar-tab-slide";
  /** The place of a tab that lands in a strip showing no other tab: the end, in no group. */
  const STRIP_END: WorkspaceTabsPlace = { anchorIds: [], placement: "after", pinned: false, groupId: null };
  const ICON_SIZE = 14;
  const ICON_STROKE_WIDTH = 1.5;
  /** Events whose target tells where the pointer is. */
  const pointerTrackingEvents = ["pointermove", "pointerdown", "wheel"] as const;

  const tabs = getWorkspaceTabs();
  const preferences = getPreferences();
  const theme = getTheme();
  const { t } = getLocalization();
  const reducedMotion = typeof window.matchMedia === "function"
    && window.matchMedia("(prefers-reduced-motion: reduce)").matches;

  /** Icon-only tabs, chosen in the title bar settings. */
  const compact = $derived(preferences.titleBarVisibility.compactTabs);
  /** Tabs shrink like browser tabs; only when they no longer fit at their narrowest does the strip keep just the shown ones. */
  let activeOnly = $state(false);
  const canOpenTabs = $derived(tabs.canOpenTabs);
  /** The tab shown beside the active one, which reads as shown but not focused. */
  const partnerId = $derived(tabs.partnerTab?.id ?? null);
  /** The active tab's side of its split, so the indicator joins the partner tab like the tab itself does. */
  const activeSplitSide = $derived(splitSide(tabs.activeTabId));

  let strip: HTMLDivElement | undefined = $state();
  let addButton: HTMLButtonElement | undefined = $state();
  /** The elements of the shown labels and tabs, by their key in the strip. */
  let itemElements: Record<string, HTMLElement> = $state({});
  let groupLines = $state.raw<readonly GroupLine[]>([]);
  let indicatorStyle = $state("");
  let indicatorFrame = 0;
  let wheelCooldown = false;
  /** The tab whose slot shows its address field in place of its label, like a browser's new tab or F6. */
  const addressTabId = $derived(tabs.address?.tabId ?? null);
  /** The tab drag under way in this vault, from this window or another. */
  const live = $derived(tabs.liveDrag);
  /**
   * The dragged tab while this window holds it. A tab moves to the window whose strip it is dragged over before
   * it is dropped, so the window holding it changes during the drag.
   */
  const heldId = $derived(live && tabs.holds(live.tab.id) ? live.tab.id : null);
  const canTearOffHeld = $derived(heldId !== null && tabs.detachBlock(heldId) === null);
  /** The drag started on one of this window's tabs, until it ends. */
  let nativeDrag = $state.raw<NativeTabDrag | null>(null);
  /** The drag of a whole group, from its start until it is dropped or, when it leaves, its new window opened. */
  let groupDrag = $state.raw<GroupDrag | null>(null);
  const liftedGroupId = $derived(groupDrag && groupLifted(groupDrag) ? groupDrag.groupId : null);
  /** The group another window drags or just dropped here. */
  const visiting = $derived(tabs.visitingGroup);
  /** Place that group takes in this strip, or null while it is not on the bar. */
  let visitingPlace = $state.raw<WorkspaceTabsPlace | null>(null);
  /** That group while it holds a slot in this strip. */
  const drawnVisitor = $derived(visiting !== null && visitingPlace !== null ? visiting.drag : null);
  /** The group that follows the pointer along the strip. */
  const movingGroupId = $derived.by((): string | null => {
    if (groupDrag) return groupLifted(groupDrag) ? null : groupDrag.groupId;
    return visiting?.phase === "dragged" ? drawnVisitor?.group.id ?? null : null;
  });
  /** The dragged tab has been pulled off the title bar and floats under the pointer, leaving the window when dropped. */
  let offBar = $state(false);
  /** The drag has left this window, so nothing here draws the tab. */
  let outsideWindow = $state(false);
  /** Pointer position over this window while a tab is dragged. */
  let pointer = $state<{ x: number; y: number } | null>(null);
  /** How far the dragged tab or group is drawn from its slot so it stays under the pointer. */
  let movingOffset = $state(0);
  /** How far the new tab button is pushed right by a tab dragged past the last slot. */
  let addOffset = $state(0);
  /** Key of this window's tab, or of the label of its group, just dropped on the bar, easing from where it was drawn into its slot. */
  let settlingKey = $state<string | null>(null);
  let settleTimer: ReturnType<typeof setTimeout> | undefined;
  /** This window's tab dropped elsewhere, kept out of the strip while it moves to its new window. */
  const departures = new TabDepartures<TabOrigin | null>({
    timeoutMs: TAB_ARRIVAL_TIMEOUT_MS,
    release: (id, origin, remove) => {
      slideLayout(() => {
        remove();
        if (tabs.holds(id)) restoreTab(id, origin);
      });
    },
  });
  /** Hover highlights stay off from a drag's start until the pointer moves after it, so tabs a drag slides under the pointer do not light up. */
  let hoverHeld = $state(false);
  /**
   * Key of the label or tab under the pointer as its latest event placed it. The strip tracks hover itself because WebKitGTK keeps
   * `:hover` where a native drag started, which lights up whichever tab takes that slot after the drop.
   */
  let pointerItemKey = $state<string | null>(null);
  /** The pointer is on the new tab button, tracked like {@link pointerItemKey}. */
  let pointerOnAdd = $state(false);
  /** The dragged tab no longer holds a slot in the strip. */
  const draggedTabLifted = $derived(heldId !== null && (offBar || (outsideWindow && canTearOffHeld)));
  /** Place another window's tab takes in this strip while it is on its way here, or null while it is not on the bar. */
  let incomingPlace = $state.raw<WorkspaceTabsPlace | null>(null);
  /** How far another window's tab is drawn from its slot so it stays under the pointer. */
  let incomingOffset = $state(0);
  /** Another window's tab dropped here, which keeps its slot until it arrives. */
  let droppedTab = $state.raw<WorkspaceTab | null>(null);
  /** Another window's tab while it holds a slot in this strip. */
  const incomingTab = $derived(
    incomingPlace === null ? null : (droppedTab ?? (live && heldId === null ? live.tab : null)),
  );
  /**
   * The tabs the strip draws: this window's, with another window's dragged tab in the slot it would take. A tab
   * dragged from here keeps its element, out of sight, after it moves to another window, because the drag
   * ends on that element.
   */
  const shownTabs = $derived.by((): readonly WorkspaceTab[] => {
    const visitor = incomingTab && !tabs.tabs.some((tab) => tab.id === incomingTab.id) ? incomingTab : null;
    const shown = visitor ? withVisitingTab(tabs.tabs, visitor, incomingPlace) : tabs.tabs;
    const source = nativeDrag?.tab;
    return source && !shown.some((tab) => tab.id === source.id) ? [...shown, { ...source, groupId: null }] : shown;
  });
  /** The labels and tabs the strip draws, in order. */
  const shownItems = $derived(
    drawnVisitor && visitingPlace
      ? withVisitingGroup(shownTabs, tabs.groups, drawnVisitor, visitingPlace)
      : tabStripItems(shownTabs, tabs.groups),
  );
  /** The groups the strip draws a label and line for. */
  const shownGroups = $derived(drawnVisitor ? [...tabs.groups, drawnVisitor.group] : tabs.groups);
  /** A tab or group is dragged along this strip, so the others slide out of its way. */
  const stripDragActive = $derived(
    heldId !== null || incomingTab !== null || drawnVisitor !== null
      || (groupDrag !== null && groupDrag.stage.at !== "leaving"),
  );
  const hoverQuiet = $derived(stripDragActive || hoverHeld);
  const hoveredKey = $derived(hoverQuiet ? null : pointerItemKey);
  const addHovered = $derived(!hoverQuiet && pointerOnAdd);
  /** Tabs are dragged or still settling, so they may be drawn outside the strip. */
  const stripInMotion = $derived(stripDragActive || settlingKey !== null);
  /** Eases the strip as tabs open, close, and change width. */
  const resize = new TabStripResize();
  /** {@link slideLayout} is changing the strip, so it moves the tabs itself. */
  let slidingChange = false;
  /**
   * The width tabs keep after one is closed with the pointer, while fewer than `tabCount` are open, so the next close
   * button lands under the pointer. It ends once the pointer leaves the title bar.
   */
  let tabHold = $state.raw<{ width: number; tabCount: number } | null>(null);
  const heldWidth = $derived(tabHold && tabs.tabs.length < tabHold.tabCount ? tabHold.width : null);
  $effect(() => {
    if (tabHold && heldWidth === null) tabHold = null;
  });
  /** What the strip draws and all that sets its widths, apart from the text and the window. */
  const layoutKey = $derived([
    addressTabId,
    compact,
    heldWidth,
    ...shownItems.map((item) => (item.kind === "tab" && item.tab.pinned ? `${item.key} pinned` : item.key)),
  ].join("\n"));
  /** Tabs still slide into the places {@link slideLayout} gave them, or change width. */
  let slidingLayout = $state(false);
  /** Tabs are moving, so the active tab draws its own background and it moves with the tab, instead of the indicator. */
  const tabsDrawHighlight = $derived(stripInMotion || slidingLayout);
  /** The copy of a dragged tab that floats under the pointer once it is off the bar. */
  const floating = $derived.by((): { tab: WorkspaceTab; style: string } | null => {
    const at = pointer;
    const current = live;
    if (!at || outsideWindow || !current) return null;
    const style = `left: ${at.x - current.grabX}px; top: ${at.y - current.grabY}px; width: ${current.width}px;`;
    if (heldId !== null) {
      const tab = offBar ? tabs.tabs.find((candidate) => candidate.id === heldId) : undefined;
      return tab ? { tab, style } : null;
    }
    return incomingPlace === null && !droppedTab ? { tab: current.tab, style } : null;
  });
  /** The label of a dragged group, floating under the pointer once the group is off the bar. */
  const floatingGroup = $derived.by((): { group: WorkspaceTabGroup; style: string } | null => {
    // Only one drag runs at a time, so a tab drag means the group's window went away without ending its own.
    const visitor = !live && visiting?.phase === "dragged" && visitingPlace === null ? visiting.drag : null;
    const grab = groupDrag ?? visitor;
    const group = groupDrag
      ? (groupDrag.stage.at === "offBar" ? groupsById.get(groupDrag.groupId) : undefined)
      : visitor?.group;
    if (!pointer || !grab || !group) return null;
    const { grabX, grabY, width } = grab;
    return { group, style: `left: ${pointer.x - grabX}px; top: ${pointer.y - grabY}px; width: ${width}px;` };
  });
  /** Document drag entries minus exits while a tab or group is dragged, which reaches zero once the drag leaves the window. */
  let dragDepth = 0;
  let measureSequence = 0;
  /** The latest density measurement, which the resizing of tabs waits for. */
  let densityMeasured: Promise<void> = Promise.resolve();

  /**
   * Whether the labels and tabs are wider than the strip. Only they count: the active indicator is absolutely positioned and
   * can still sit where a closed tab was until the next frame, which would read as overflow on a short strip.
   */
  function stripOverflows(): boolean {
    if (!strip) return false;
    let contentRight = 0;
    for (const element of strip.querySelectorAll<HTMLElement>("[data-strip-key]")) {
      contentRight = Math.max(contentRight, element.offsetLeft + element.offsetWidth);
    }
    return contentRight > strip.clientWidth + 1;
  }

  /** Show every tab unless they overflow at their minimum width, measuring before the browser paints. */
  async function measureDensity(): Promise<void> {
    const sequence = ++measureSequence;
    activeOnly = false;
    await tick();
    if (sequence !== measureSequence) return;
    if (stripOverflows()) {
      activeOnly = true;
      await tick();
    }
    if (sequence === measureSequence) scheduleIndicatorUpdate();
  }

  $effect(() => {
    void tabs.tabs.length;
    void tabs.groups;
    void addressTabId;
    void compact;
    void preferences.fontFamilyId;
    void preferences.fontScale;
    untrack(() => { densityMeasured = measureDensity(); });
  });

  $effect.pre(() => {
    void layoutKey;
    untrack(() => {
      if (!strip || reducedMotion) return;
      if (slidingChange || stripDragActive || activeOnly) resize.stop();
      else resize.capture(strip);
    });
  });

  $effect(() => {
    void layoutKey;
    untrack(() => { void easeLayout(); });
  });

  /** Ease the strip into the layout it just took, once it is known whether every tab fits, before the browser paints. */
  async function easeLayout(): Promise<void> {
    if (!resize.pending) return;
    resize.pause();
    let measured: Promise<void>;
    do {
      measured = densityMeasured;
      await measured;
    } while (measured !== densityMeasured);
    if (!strip || !resize.pending) return;
    if (activeOnly) resize.stop();
    else resize.play(visibleItems(), stripGap(), { duration: TAB_SLIDE_MS, easing: TAB_EASE });
    watchSlides();
  }

  /** The labels and tabs that take room in the strip. */
  function visibleItems(): { key: string; element: HTMLElement }[] {
    return shownItems.flatMap(({ key }) => {
      const element = itemElements[key];
      return element && element.offsetParent !== null ? [{ key, element }] : [];
    });
  }

  /** Close a tab with the pointer, keeping the width of the others until the pointer leaves the title bar. */
  function closeWithPointer(tab: WorkspaceTab): void {
    const flexible = activeOnly || compact
      ? []
      : shownItems.flatMap((item) =>
        item.kind === "tab" && !item.tab.pinned ? [item.key] : [],
      );
    const sample = itemElements[flexible.includes(tab.id) ? tab.id : flexible[0]];
    const width = sample && heldTabWidth({
      width: heldWidth ?? sample.getBoundingClientRect().width,
      gap: stripGap(),
      closesLast: shownItems.at(-1)?.key === tab.id,
      remaining: flexible.filter((key) => key !== tab.id).length,
    });
    tabHold = width ? { width, tabCount: tabs.tabs.length } : null;
    tabs.close(tab.id);
  }

  $effect(() => {
    // The title bar width depends only on the window, so density changes cannot feed back into this observer.
    const element = strip?.closest<HTMLElement>(".app-title-bar");
    if (!element || typeof ResizeObserver === "undefined") return;
    let lastWidth = element.getBoundingClientRect().width;
    const observer = new ResizeObserver(([entry]) => {
      const width = entry?.contentRect.width ?? lastWidth;
      if (Math.abs(width - lastWidth) < 1) return;
      lastWidth = width;
      densityMeasured = measureDensity();
    });
    observer.observe(element);
    return () => observer.disconnect();
  });

  /**
   * The side of its split a tab shows on, or null when it is in none. A split's tabs sit next to each other in the
   * strip in the order the view shows them, so the first is also the left one here.
   */
  function splitSide(id: string): 0 | 1 | null {
    const split = tabs.splitOf(id);
    if (!split) return null;
    return split.tabIds[0] === id ? 0 : 1;
  }

  function updateIndicator(): void {
    const element = itemElements[tabs.activeTabId];
    const parent = element?.parentElement;
    // A tab kept off the strip on its way to another window, or already gone there, has no slot to mark.
    const away = departures.has(tabs.activeTabId) || !tabs.holds(tabs.activeTabId);
    if (!element || !parent || element.offsetParent === null || away) {
      indicatorStyle = "";
      return;
    }
    // Layout offsets ignore the transforms of slides still in flight, which would mark the slot a tab left.
    indicatorStyle = `left: ${element.offsetLeft}px; width: ${element.offsetWidth}px;`;
  }

  function scheduleIndicatorUpdate(): void {
    if (indicatorFrame) cancelAnimationFrame(indicatorFrame);
    indicatorFrame = requestAnimationFrame(() => {
      indicatorFrame = 0;
      updateIndicator();
    });
  }

  $effect(() => {
    void tabs.activeTabId;
    void shownItems;
    void activeOnly;
    void departures.ids;
    // The indicator comes back once tabs stop moving, already under the active tab.
    if (!tabsDrawHighlight) updateIndicator();
    scheduleIndicatorUpdate();
    return () => {
      if (indicatorFrame) cancelAnimationFrame(indicatorFrame);
      indicatorFrame = 0;
    };
  });

  /** Whether the strip draws a tab in its slot: not while it is pulled off the bar or on its way elsewhere. */
  function isLifted(tab: WorkspaceTab): boolean {
    if (tab.id === incomingTab?.id) return false;
    return !tabs.holds(tab.id) || (tab.id === heldId && draggedTabLifted) || departures.has(tab.id)
      || (tab.groupId !== null && tab.groupId === liftedGroupId);
  }

  /** Keys of a group's label and shown tabs. */
  function groupItemKeys(groupId: string): string[] {
    return shownItems.flatMap((item) =>
      (item.kind === "label" ? item.group.id : item.tab.groupId) === groupId ? [item.key] : [],
    );
  }

  /**
   * Measure each group's line from its label to its last tab, so it runs unbroken under whatever the group shows,
   * such as a new tab's address field, and follows a tab of the group dragged past the last slot. The line of a group
   * dragged as a whole is drawn shifted along with it.
   */
  function measureGroupLines(): void {
    groupLines = shownGroups.flatMap((group) => {
      if (group.id === liftedGroupId) return [];
      let left = Number.POSITIVE_INFINITY;
      let right = 0;
      for (const item of shownItems) {
        const member = item.kind === "label" ? item.group.id === group.id : item.tab.groupId === group.id;
        const element = itemElements[item.key];
        if (!member || !element || element.offsetParent === null) continue;
        if (item.kind === "tab" && isLifted(item.tab)) continue;
        const drawn = item.key === heldId ? movingOffset : item.key === incomingTab?.id ? incomingOffset : 0;
        left = Math.min(left, element.offsetLeft);
        right = Math.max(right, element.offsetLeft + element.offsetWidth + Math.max(0, drawn));
      }
      return right > left ? [{ id: group.id, left, width: right - left }] : [];
    });
  }

  $effect(() => {
    void activeOnly;
    void addressTabId;
    void compact;
    measureGroupLines();
  });

  $effect(() => {
    // Text size, fonts, the window's width, and tabs changing width move the tabs without changing the strip's items.
    const element = strip;
    if (!element || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => {
      measureGroupLines();
      if (slidingLayout) refreshHover();
    });
    observer.observe(element);
    for (const item of Object.values(itemElements)) if (item) observer.observe(item);
    return () => observer.disconnect();
  });

  export function handleWheel(event: WheelEvent): void {
    if (pomodoroMenuOpen) {
      onVolumeWheel(event);
      return;
    }
    event.preventDefault();
    if (wheelCooldown || Math.abs(event.deltaY) < 5) return;
    wheelCooldown = true;
    tabs.activateRelative(event.deltaY > 0 ? 1 : -1);
    setTimeout(() => { wheelCooldown = false; }, 300);
  }

  /** Each group by id, for the line it draws and its editor. */
  const groupsById = $derived(new Map(shownGroups.map((group) => [group.id, group])));
  /** The group whose editor is open, with the left edge it opens at. */
  let editingGroup = $state<{ id: string; left: number } | null>(null);
  const editedGroup = $derived(editingGroup ? groupsById.get(editingGroup.id) ?? null : null);

  /** Open the editor of a group below its label, or below the strip while the label is hidden. */
  export function editGroup(groupId: string): void {
    const label = itemElements[tabStripLabelKey(groupId)];
    const anchor = label && label.offsetParent !== null ? label : strip;
    if (anchor) editingGroup = { id: groupId, left: anchor.getBoundingClientRect().left };
  }

  /**
   * Close the group editor and run one of its actions. The action takes the group's id, because the markup reads the
   * open editor lazily and finds none once it is closed.
   */
  function runGroupAction(action: (groupId: string) => void): void {
    const groupId = editingGroup?.id;
    editingGroup = null;
    if (groupId !== undefined) action(groupId);
  }

  function toggleGroup(group: WorkspaceTabGroup): void {
    tabs.setGroupCollapsed(group.id, !group.collapsed);
  }

  function openGroupEditor(event: MouseEvent, group: WorkspaceTabGroup): void {
    event.preventDefault();
    // The title bar opens its own menu on a right click.
    event.stopPropagation();
    editGroup(group.id);
  }

  async function moveGroupToNewWindow(
    groupId: string,
    options: { position?: ScreenPoint | null; shownTabId?: string | null } = {},
  ): Promise<void> {
    try {
      await tabs.detachGroup(groupId, options);
    } catch (error) {
      console.error("Failed to move tab group to a new window:", error);
    }
  }

  /** The tabs that position shortcuts count, which leave out those of collapsed groups. */
  const expandedTabs = $derived(expandedWorkspaceTabs({ tabs: tabs.tabs, groups: tabs.groups }));

  function tabTitle(tab: WorkspaceTab): string {
    const label = workspaceTabFullLabel(tab, t);
    const index = expandedTabs.findIndex((candidate) => candidate.id === tab.id);
    const shortcut = index < 0 ? null : workspaceTabPositionShortcut(index, expandedTabs.length);
    return shortcut ? t("titleBar.tab.withShortcut", label, shortcut) : label;
  }

  function handleAuxClick(event: MouseEvent, tab: WorkspaceTab): void {
    if (event.button !== 1) return;
    event.preventDefault();
    closeWithPointer(tab);
  }

  /** A tab opens as soon as it is pressed, as in a browser, so a tab dragged away is the one shown. */
  function handleMouseDown(event: MouseEvent, tab: WorkspaceTab): void {
    if (event.button === 1) event.preventDefault();
    const onClose = event.target instanceof Element
      && event.target.closest(".titlebar-tab-close") !== null;
    if (event.button === 0 && !onClose) tabs.activate(tab.id);
  }

  function closeFromButton(event: MouseEvent, tab: WorkspaceTab): void {
    event.stopPropagation();
    closeWithPointer(tab);
  }

  /** The tabs that move with a dragged tab: itself and its split partner. */
  function draggedBlock(id: string): readonly string[] {
    return tabs.splitOf(id)?.tabIds ?? [id];
  }

  /** The place a run of tabs holds now, or null when no other tab is around it. */
  function currentPlace(ids: readonly string[], pinned: boolean, groupId: string | null): WorkspaceTabsPlace | null {
    const next = tabs.tabs[tabs.tabs.findLastIndex((candidate) => ids.includes(candidate.id)) + 1];
    const previous = tabs.tabs[tabs.tabs.findIndex((candidate) => ids.includes(candidate.id)) - 1];
    const anchor = next ?? previous;
    return anchor ? { anchorIds: [anchor.id], placement: next ? "before" : "after", pinned, groupId } : null;
  }

  /** What puts a tab back where it is now, or null for a tab with no other tab around it. */
  function originOf(tab: WorkspaceTab): TabOrigin | null {
    const place = currentPlace(draggedBlock(tab.id), tab.pinned, tab.groupId);
    return place && { place, group: tab.groupId ? groupsById.get(tab.groupId) ?? null : null };
  }

  /** The group a dragged tab takes along: its own, or the one its drag started in, while no other tab is in it. */
  function carriedGroup(tab: WorkspaceTab): WorkspaceTabGroup | null {
    const block = draggedBlock(tab.id);
    const own = tab.groupId ? groupsById.get(tab.groupId) : undefined;
    const started = nativeDrag?.tab.id === tab.id ? nativeDrag.origin?.group : undefined;
    const alone = (group: WorkspaceTabGroup): boolean => tabs.groupTabIds(group.id).every((id) => block.includes(id));
    return [started, own].find((group) => group && alone(group)) ?? null;
  }

  function handleDragStart(event: DragEvent, tab: WorkspaceTab): void {
    const transfer = event.dataTransfer;
    const element = event.currentTarget;
    if (!transfer || !(element instanceof HTMLElement)) return;
    const rect = element.getBoundingClientRect();
    const grab = { grabX: event.clientX - rect.left, grabY: event.clientY - rect.top, width: rect.width };
    transfer.effectAllowed = "move";
    transfer.setData(TAB_REORDER_MIME, tab.id);
    // A drag started on the close button skipped the press that opens the tab.
    tabs.activate(tab.id);
    nativeDrag = { tab, origin: originOf(tab) };
    const payload = tabs.beginDrag(tab.id, grab);
    if (payload) transfer.setData(TAB_WINDOW_DRAG_MIME, tabWindowDragData(payload));
    // The tab itself is drawn under the pointer while it is over a window, so the platform drags an empty image.
    transfer.setDragImage(EMPTY_DRAG_IMAGE, 0, 0);
    offBar = false;
    outsideWindow = false;
    pointer = { x: event.clientX, y: event.clientY };
    movingOffset = 0;
    dragDepth = 0;
  }

  /** A tab drag over this window: of the tab this window holds, or of a tab another window holds that may move here. */
  function dragKind(event: DragEvent): "held" | "foreign" | null {
    const types = event.dataTransfer?.types ?? [];
    if (!live || !(types.includes(TAB_REORDER_MIME) || types.includes(TAB_WINDOW_DRAG_MIME))) return null;
    return heldId === null ? "foreign" : "held";
  }

  /** The tab this window holds while it is dragged, measured in this strip. */
  function heldDrag(): HeldTabDrag | null {
    const current = live;
    if (!current || heldId === null) return null;
    const width = itemElements[heldId]?.offsetWidth || current.width;
    return { id: heldId, grabX: Math.min(current.grabX, width), grabY: current.grabY, width, canTearOff: canTearOffHeld };
  }

  function acceptDrag(event: DragEvent): void {
    event.preventDefault();
    // The document counts `dragenter` to tell when the drag leaves the window.
    if (event.type !== "dragenter") event.stopPropagation();
    if (event.dataTransfer) event.dataTransfer.dropEffect = "move";
  }

  /** Labels and tabs the strip shows, by their layout position so slide animations in flight do not move the slots. */
  function shownSlots(): TabStripSlot[] {
    return shownItems.flatMap(({ key }) => {
      const element = itemElements[key];
      return element && element.offsetParent !== null
        ? [{ id: key, left: element.offsetLeft, width: element.offsetWidth }]
        : [];
    });
  }

  function stripGap(): number {
    return strip ? Number.parseFloat(getComputedStyle(strip).columnGap) || 0 : 0;
  }

  /** What a tab of `block` is dragged among: the other labels and tabs the strip shows. */
  function stripUnits(block: readonly string[], gap: number): TabStripUnit[] {
    return shownItems.flatMap((item): TabStripUnit[] => {
      const element = itemElements[item.key];
      if (!element || element.offsetParent === null) return [];
      if (item.kind === "label") {
        const { id, collapsed } = item.group;
        const tabIds = tabs.groupTabIds(id).filter((tabId) => !block.includes(tabId));
        // The label of a group without other tabs moves with the dragged one.
        if (tabIds.length === 0) return [];
        return [{
          tabIds,
          width: element.offsetWidth,
          groupId: id,
          label: collapsed ? "collapsed" : "expanded",
          pinned: false,
          joined: false,
        }];
      }
      const { tab } = item;
      if (block.includes(tab.id) || !tabs.holds(tab.id) || departures.has(tab.id)) return [];
      // The second tab of a split closes the strip's gap.
      const joined = splitSide(tab.id) === 1;
      return [{
        tabIds: [tab.id],
        width: element.offsetWidth - (joined ? gap : 0),
        groupId: tab.groupId,
        label: null,
        pinned: tab.pinned,
        joined,
      }];
    });
  }

  /**
   * Where a tab grabbed at `grabX` and dragged to `clientX` lands, from the pinning and group it has so far, or null
   * when the strip shows nothing else.
   */
  function placeAt(
    clientX: number,
    tab: { id: string; grabX: number; width: number; pinned: boolean; groupId: string | null; carriedGroupId: string | null },
  ): WorkspaceTabsPlace | null {
    const gap = stripGap();
    const block = draggedBlock(tab.id);
    const { width, pinned, groupId, carriedGroupId } = tab;
    const label = carriedGroupId !== null && carriedGroupId === groupId
      ? itemElements[tabStripLabelKey(carriedGroupId)]?.offsetWidth ?? 0
      : 0;
    const partner = splitSide(tab.id) === 1 ? itemElements[block[0]]?.offsetWidth ?? 0 : 0;
    const lead = (label > 0 ? label + gap : 0) + partner;
    const dragged = { left: stripX(clientX) - tab.grabX, width, lead, pinned, groupId, carriedGroupId };
    return tabStripPlace(stripUnits(block, gap), dragged, gap);
  }

  /** Horizontal pointer position in the strip's layout coordinates. */
  function stripX(clientX: number): number {
    return strip ? clientX - strip.getBoundingClientRect().left + strip.scrollLeft : clientX;
  }

  /** Whether the pointer has been pulled far enough above or below the title bar to take a tab off it. */
  function pulledOffBar(clientY: number): boolean {
    const bar = strip?.closest<HTMLElement>(".app-title-bar");
    if (!strip || !bar) return false;
    return tabDragLeftBar(clientY, bar.getBoundingClientRect(), strip.getBoundingClientRect().height / 2);
  }

  /**
   * Right end, in strip coordinates, of the track a dragged tab slides along: past the last slot through the
   * empty title bar, up to the buttons at its end, keeping room for the new tab button that the tab pushes along.
   */
  function trackRight(): number {
    if (!strip || !trackEnd) return tabStripRight(shownSlots());
    const button = addButton
      ? addButton.offsetLeft + addButton.offsetWidth - strip.offsetLeft - strip.offsetWidth
      : 0;
    return stripX(trackEnd.getBoundingClientRect().right) - button;
  }

  /** Whether a tab dragged to `clientX` would reach the buttons at the end of the bar, which takes it off the bar. */
  function passedTrack(clientX: number, grabX: number, width: number): boolean {
    return tabDragPassedTrack(stripX(clientX), grabX, width, trackRight());
  }

  /** Push the new tab button along with a tab dragged past the last slot, whose right edge is at `right`. */
  function pushAddButton(right: number): void {
    addOffset = Math.max(0, right - tabStripRight(shownSlots()));
    // A pushed button rides with the tab instead of sliding into place.
    if (addOffset > 0 && addButton) stopSliding(addButton);
  }

  function stopSliding(element: HTMLElement): void {
    for (const animation of element.getAnimations()) {
      if (animation.id === SLIDE_ANIMATION_ID) animation.cancel();
    }
  }

  /** Shown labels and tabs other than those in `skip`, and the new tab button: everything that moves when the strip changes. */
  function slidingElements(skip: readonly string[]): HTMLElement[] {
    const elements = shownItems.flatMap(({ key }) => {
      const element = itemElements[key];
      return !skip.includes(key) && element && element.offsetParent !== null ? [element] : [];
    });
    return addButton ? [...elements, addButton] : elements;
  }

  /** The lines of the groups whose label is not in `skip`. */
  function groupLineElements(skip: readonly string[]): HTMLElement[] {
    if (!strip) return [];
    return [...strip.querySelectorAll<HTMLElement>("[data-group-line]")]
      .filter((element) => !skip.includes(element.dataset.groupLine ?? ""));
  }

  /** Where a group's line is drawn now, with a slide in flight and the shift of a dragged group included. */
  function lineExtent(element: HTMLElement): { left: string; width: string } {
    const { left, width, translate } = getComputedStyle(element);
    return { left: `${Number.parseFloat(left) + (Number.parseFloat(translate) || 0)}px`, width };
  }

  /**
   * Apply `change` to the strip, then slide the tabs and the new tab button from where they were drawn into their
   * new places, with the groups' lines, so nothing jumps when a tab is passed, lifted off the bar, or brought onto
   * it. Only sideways movement is animated, so a tab's text never stretches. `skip` has the keys of the dragged tab or
   * group, which follows the pointer.
   */
  function slideLayout(change: () => void, skip: readonly string[] = []): void {
    const before = reducedMotion
      ? new Map<HTMLElement, number>()
      : new Map(slidingElements(skip).map((element) => [element, element.getBoundingClientRect().left]));
    const linesBefore = new Map(reducedMotion ? [] : groupLineElements(skip).map((element) => [element, lineExtent(element)]));
    resize.stop();
    slidingChange = true;
    try {
      change();
      flushSync();
    } finally {
      slidingChange = false;
    }
    for (const element of groupLineElements(skip)) {
      const from = linesBefore.get(element);
      if (!from) continue;
      stopSliding(element);
      const to = lineExtent(element);
      if (from.left === to.left && from.width === to.width) continue;
      // Without an end keyframe the line eases toward its current extent, which a dragged tab may still change.
      element.animate([{ ...from, offset: 0 }], { id: SLIDE_ANIMATION_ID, duration: TAB_SLIDE_MS, easing: TAB_EASE });
    }
    for (const element of slidingElements(skip)) {
      const from = before.get(element);
      if (from === undefined) continue;
      stopSliding(element);
      const offset = from - element.getBoundingClientRect().left;
      if (Math.abs(offset) < 0.5) continue;
      const animation = element.animate(
        [{ transform: `translateX(${offset}px)` }, { transform: "none" }],
        { duration: TAB_SLIDE_MS, easing: TAB_EASE },
      );
      animation.id = SLIDE_ANIMATION_ID;
    }
    watchSlides();
  }

  /** Keep {@link slidingLayout} on until every slide and resize in the strip has finished or been cancelled. */
  function watchSlides(): void {
    const running = slidingElements([]).flatMap((element) =>
      element.getAnimations().filter(({ id }) => id === SLIDE_ANIMATION_ID || id === RESIZE_ANIMATION_ID),
    );
    slidingLayout = running.length > 0;
    if (running.length > 0) void Promise.allSettled(running.map((animation) => animation.finished)).then(watchSlides);
    else refreshHover();
  }

  /**
   * Keep the dragged tab under the pointer along the strip. The labels and tabs it passes trade places with it as
   * soon as it covers half of them, and it is then drawn shifted from its new slot so it never jumps.
   */
  function slideAlongStrip(current: HeldTabDrag, clientX: number): void {
    const left = tabStripVisualLeft(stripX(clientX), current.grabX, current.width, trackRight());
    const tab = tabs.tabs.find((candidate) => candidate.id === current.id);
    if (tab) {
      const carried = carriedGroup(tab);
      const { pinned, groupId } = tab;
      const place = placeAt(clientX, { ...current, pinned, groupId, carriedGroupId: carried?.id ?? null });
      if (place && tabs.wouldMove([tab.id], place)) slideLayout(() => tabs.place([tab.id], place, carried), [tab.id]);
    }
    const element = itemElements[current.id];
    movingOffset = element ? left - element.offsetLeft : 0;
    pushAddButton(left + current.width);
  }

  /**
   * Apply a `change` to where the held tab `id` is dragged. When it lifts out of the strip the window shows its
   * neighbor meanwhile, as a browser does, and when it lands back it is shown again.
   */
  function liftHeldTab(change: () => void, id: string): void {
    slideLayout(() => {
      const wasLifted = draggedTabLifted;
      change();
      if (draggedTabLifted === wasLifted) return;
      if (wasLifted) tabs.activate(id);
      else tabs.showNeighborOf(id);
    }, [id]);
  }

  /** Slide the dragged tab along the bar under the pointer, and lift it off once pulled away from the bar. */
  function dragOwnTab(event: DragEvent, current: HeldTabDrag): void {
    acceptDrag(event);
    if (outsideWindow) liftHeldTab(() => { outsideWindow = false; }, current.id);
    pointer = { x: event.clientX, y: event.clientY };
    const leaving = current.canTearOff
      && (pulledOffBar(event.clientY) || passedTrack(event.clientX, current.grabX, current.width));
    // The strip copy goes or comes at once, at full width, while the tabs around it slide.
    if (leaving !== offBar) liftHeldTab(() => { offBar = leaving; }, current.id);
    if (leaving) addOffset = 0;
    else slideAlongStrip(current, event.clientX);
  }

  /** Place another window's tab dragged to `clientX` takes in this strip. */
  function incomingPlaceAt(current: LiveTabDrag, clientX: number): WorkspaceTabsPlace {
    const width = itemElements[current.tab.id]?.offsetWidth || current.width;
    return placeAt(clientX, {
      id: current.tab.id,
      grabX: Math.min(current.grabX, width),
      width,
      pinned: incomingPlace?.pinned ?? current.tab.pinned,
      groupId: incomingPlace?.groupId ?? null,
      carriedGroupId: null,
    }) ?? STRIP_END;
  }

  function samePlace(a: WorkspaceTabsPlace | null, b: WorkspaceTabsPlace): boolean {
    return a !== null && a.placement === b.placement && a.pinned === b.pinned && a.groupId === b.groupId
      && a.anchorIds.join() === b.anchorIds.join();
  }

  /**
   * Draw another window's tab under the pointer in this strip, taking a slot as it enters and then trading
   * places with the tabs it passes, just like a tab of this window.
   */
  function slideIncoming(current: LiveTabDrag, clientX: number): void {
    const place = incomingPlaceAt(current, clientX);
    if (!samePlace(incomingPlace, place)) slideLayout(() => { incomingPlace = place; }, [current.tab.id]);
    const element = itemElements[current.tab.id];
    if (!element) return;
    const width = element.offsetWidth;
    const left = tabStripVisualLeft(stripX(clientX), Math.min(current.grabX, width), width, trackRight());
    incomingOffset = left - element.offsetLeft;
    pushAddButton(left + width);
  }

  /** Whether another window's tab dragged to the pointer of `event` is off this window's bar. */
  function foreignOffBar(event: DragEvent, current: LiveTabDrag): boolean {
    if (pulledOffBar(event.clientY)) return true;
    const width = (incomingPlace === null ? undefined : itemElements[current.tab.id]?.offsetWidth) ?? current.width;
    return passedTrack(event.clientX, Math.min(current.grabX, width), width);
  }

  /**
   * Draw another window's tab in the strip while it is over the bar, and ask for it, so it moves here and opens
   * before it is dropped. Off the bar, or over a full strip, it only floats under the pointer.
   */
  function dragForeignTab(event: DragEvent, current: LiveTabDrag): void {
    if (droppedTab) return;
    pointer = { x: event.clientX, y: event.clientY };
    if (!tabs.canReceiveTab || foreignOffBar(event, current)) {
      leaveStrip(current.tab.id);
      return;
    }
    acceptDrag(event);
    slideIncoming(current, event.clientX);
    tabs.claim(current.tab.id, incomingPlace);
  }

  /**
   * Take another window's tab dropped on the bar into the slot it is drawn in, or, without a drawing, the slot
   * under the pointer. It keeps that slot until it arrives.
   */
  function dropForeignTab(event: DragEvent, current: LiveTabDrag): void {
    const id = current.tab.id;
    const place = incomingPlace ?? incomingPlaceAt(current, event.clientX);
    if (!tabs.canReceiveTab || foreignOffBar(event, current) || !tabs.claim(id, place, { dropped: true })) {
      leaveStrip(id);
      return;
    }
    acceptDrag(event);
    if (incomingPlace !== null) {
      droppedTab = current.tab;
      settle(id);
    }
    tabs.finishDrag(id, { accepted: true, screen: tearOffWindowPosition(event.screenX, event.screenY) });
    incomingOffset = 0;
    endDrag();
  }

  /** Take another window's tab out of the strip once it is off the bar or outside the window, sliding the rest back. */
  function leaveStrip(id: string | null): void {
    if (incomingPlace !== null) slideLayout(() => { incomingPlace = null; }, id === null ? [] : [id]);
    addOffset = 0;
  }

  /** Stop drawing another window's tab, once its drag ended or it arrived. */
  function resetIncoming(): void {
    incomingPlace = null;
    incomingOffset = 0;
    droppedTab = null;
  }

  /** Whether a dragged group holds no slot in the strip. One that holds every tab of its window always keeps it. */
  function groupLifted({ stage, canTearOff }: GroupDrag): boolean {
    return canTearOff && stage.at !== "strip";
  }

  function handleGroupDragStart(event: DragEvent, group: WorkspaceTabGroup): void {
    const transfer = event.dataTransfer;
    const label = event.currentTarget;
    if (!transfer || !(label instanceof HTMLElement)) return;
    if (groupDrag) {
      // The previous group is still on its way to its new window.
      event.preventDefault();
      return;
    }
    const rect = label.getBoundingClientRect();
    const ids = tabs.groupTabIds(group.id);
    transfer.effectAllowed = "move";
    transfer.setData(GROUP_REORDER_MIME, group.id);
    // The group itself is drawn under the pointer, so the platform drags an empty image.
    transfer.setDragImage(EMPTY_DRAG_IMAGE, 0, 0);
    endDrag();
    pointer = { x: event.clientX, y: event.clientY };
    const grab = { grabX: event.clientX - rect.left, grabY: event.clientY - rect.top, width: rect.width };
    const shownTabId = ids.includes(tabs.activeTabId) ? tabs.activeTabId : null;
    groupDrag = {
      groupId: group.id,
      ...grab,
      stage: { at: "strip" },
      canTearOff: tabs.canDetachGroup(group.id),
      origin: currentPlace(ids, false, group.id),
      shownTabId,
    };
    tabs.beginGroupDrag(group.id, grab, shownTabId);
  }

  /** The dragged group an event over this window is about, until it is dropped. */
  function groupDragOf(event: DragEvent): GroupDrag | null {
    if (!groupDrag || groupDrag.stage.at === "released" || groupDrag.stage.at === "leaving") return null;
    return event.dataTransfer?.types.includes(GROUP_REORDER_MIME) ? groupDrag : null;
  }

  /**
   * Move a dragged group to another stage. While it is out of the strip the window shows the nearest tab outside it,
   * and the group's own tab again once it lands back.
   */
  function setGroupStage(drag: GroupDrag, stage: GroupDragStage): void {
    if (drag.stage.at === stage.at) return;
    const next = { ...drag, stage };
    const lifted = groupLifted(next);
    if (lifted === groupLifted(drag)) {
      groupDrag = next;
      return;
    }
    slideLayout(() => {
      groupDrag = next;
      if (lifted) tabs.showOutsideGroup(drag.groupId);
      else if (drag.shownTabId) tabs.activate(drag.shownTabId);
    }, groupItemKeys(drag.groupId));
  }

  /** Slide a dragged group along the bar under the pointer, and lift it off once its label is pulled away from the bar. */
  function dragGroup(event: DragEvent, drag: GroupDrag): void {
    acceptDrag(event);
    pointer = { x: event.clientX, y: event.clientY };
    const leaving = drag.canTearOff
      && (pulledOffBar(event.clientY) || passedTrack(event.clientX, drag.grabX, drag.width));
    setGroupStage(drag, { at: leaving ? "offBar" : "strip" });
    if (leaving) addOffset = 0;
    else slideGroupAlongStrip(drag, event.clientX);
  }

  /** Keep a dragged group under the pointer along the strip, trading places with what it passes like a dragged tab. */
  function slideGroupAlongStrip({ groupId, grabX }: GroupDrag, clientX: number): void {
    const keys = groupItemKeys(groupId);
    const label = itemElements[keys[0]];
    const last = itemElements[keys[keys.length - 1]];
    if (!label || !last) return;
    const width = last.offsetLeft + last.offsetWidth - label.offsetLeft;
    const left = tabStripVisualLeft(stripX(clientX), grabX, width, trackRight());
    const ids = tabs.groupTabIds(groupId);
    const gap = stripGap();
    const place = groupStripPlace(stripUnits(ids, gap), groupId, left, gap);
    if (place && tabs.wouldMove(ids, place)) slideLayout(() => tabs.place(ids, place), keys);
    movingOffset = left - label.offsetLeft;
    pushAddButton(left + width);
  }

  /** Drop a dragged group: into the slot it is drawn in, or, pulled off the bar, into a new window once the drag ends. */
  function dropGroup(event: DragEvent, drag: GroupDrag): void {
    acceptDrag(event);
    if (groupLifted(drag)) {
      groupDrag = { ...drag, stage: { at: "released", screen: tearOffWindowPosition(event.screenX, event.screenY) } };
      return;
    }
    settle(tabStripLabelKey(drag.groupId));
    groupDrag = null;
    tabs.endGroupDrag(drag.groupId);
    endDrag();
  }

  /** End a group drag that no drop in the strip ended, as the platform reports it on the group's label. */
  function handleGroupDragEnd(event: DragEvent): void {
    const drag = groupDrag;
    if (!drag) return;
    const outside = drag.stage.at === "outside"
      || dragEndedOutsideWindow(event, { width: window.innerWidth, height: window.innerHeight }, dragDepth);
    concludeGroupDrag(drag, outside ? tearOffWindowPosition(event.screenX, event.screenY) : undefined);
  }

  /**
   * End a group drag. Released off the bar, the group opens in a new window. Ended outside the window at `outside`, it
   * goes to the window it was dropped on, or else to a new one. Otherwise it goes back where it started.
   */
  function concludeGroupDrag(drag: GroupDrag, outside?: ScreenPoint | null): void {
    if (drag.stage.at === "leaving") return;
    tabs.endGroupDrag(drag.groupId);
    if (!tabs.groupTabIds(drag.groupId).some(tabs.holds)) {
      groupDrag = null;
      endDrag();
      return;
    }
    if (drag.stage.at === "released") {
      const { screen } = drag.stage;
      void sendGroupAway(drag, () => tabs.detachGroup(drag.groupId, { position: screen, shownTabId: drag.shownTabId }));
      return;
    }
    if (outside !== undefined) {
      void sendGroupAway(drag, () => tabs.tearOffGroup(drag.groupId, outside, drag.shownTabId));
      return;
    }
    slideLayout(() => {
      groupDrag = null;
      endDrag();
      restoreGroup(drag);
    });
  }

  /** Run the `move` of a dragged group to another window, out of the strip meanwhile, and put it back when it stays. */
  async function sendGroupAway(drag: GroupDrag, move: () => Promise<void>): Promise<void> {
    setGroupStage(drag, { at: "leaving" });
    endDrag();
    try {
      await move();
    } catch (error) {
      console.error("Failed to move a dragged tab group:", error);
    }
    slideLayout(() => {
      groupDrag = null;
      if (tabs.groupTabIds(drag.groupId).some(tabs.holds)) restoreGroup(drag);
    });
  }

  /** Put a group back where its drag started, showing its tab again. */
  function restoreGroup({ groupId, origin, shownTabId }: GroupDrag): void {
    if (origin) tabs.place(tabs.groupTabIds(groupId), origin);
    if (shownTabId && tabs.holds(shownTabId)) tabs.activate(shownTabId);
  }

  /** The group of another window that an event over this window drags, until it is dropped. */
  function visitorOf(event: DragEvent): TabGroupDragStarted | null {
    if (groupDrag || visiting?.phase !== "dragged") return null;
    return event.dataTransfer?.types.includes(GROUP_REORDER_MIME) ? visiting.drag : null;
  }

  /** Whether another window's group can take a slot in this strip at the pointer of `event`. */
  function visitorFits(event: DragEvent, { grabX, width }: TabGroupDragStarted): boolean {
    return tabs.canReceiveGroup && !pulledOffBar(event.clientY) && !passedTrack(event.clientX, grabX, width);
  }

  /** Left edge, in strip coordinates, of another window's group dragged to `clientX`. */
  function visitorLeft({ grabX, width }: TabGroupDragStarted, clientX: number): number {
    return tabStripVisualLeft(stripX(clientX), grabX, width, trackRight());
  }

  /** Place another window's group takes with its left edge at `left`. */
  function visitorPlaceAt({ group }: TabGroupDragStarted, left: number): WorkspaceTabsPlace {
    const gap = stripGap();
    return groupStripPlace(stripUnits([], gap), group.id, left, gap) ?? { ...STRIP_END, groupId: group.id };
  }

  /**
   * Draw the label of another window's group in the strip while it is over the bar. Off the bar, or without room for
   * all its tabs, it only floats under the pointer. The group stays in its window until it is dropped.
   */
  function dragVisitor(event: DragEvent, visitor: TabGroupDragStarted): void {
    pointer = { x: event.clientX, y: event.clientY };
    if (!visitorFits(event, visitor)) {
      visitorLeavesStrip(visitor);
      return;
    }
    acceptDrag(event);
    const key = tabStripLabelKey(visitor.group.id);
    const left = visitorLeft(visitor, event.clientX);
    const place = visitorPlaceAt(visitor, left);
    if (!samePlace(visitingPlace, place)) slideLayout(() => { visitingPlace = place; }, [key]);
    movingOffset = left - (itemElements[key]?.offsetLeft ?? left);
    pushAddButton(left + visitor.width);
  }

  /** Take another window's group dropped on the bar into the slot it is drawn in, which it keeps until it arrives. */
  function dropVisitor(event: DragEvent, visitor: TabGroupDragStarted): void {
    const place = visitingPlace ?? visitorPlaceAt(visitor, visitorLeft(visitor, event.clientX));
    if (!visitorFits(event, visitor) || !tabs.claimGroup(place)) {
      visitorLeavesStrip(visitor);
      return;
    }
    acceptDrag(event);
    visitingPlace = place;
    settle(tabStripLabelKey(visitor.group.id));
    endDrag();
  }

  /** Take another window's group out of the strip, sliding the rest back. */
  function visitorLeavesStrip({ group }: TabGroupDragStarted): void {
    if (visitingPlace !== null) slideLayout(() => { visitingPlace = null; }, [tabStripLabelKey(group.id)]);
    movingOffset = 0;
    addOffset = 0;
  }

  $effect(() => {
    // The group went back to its window, or arrived and is drawn as a group of this one.
    if (visiting !== null) return;
    untrack(() => {
      if (visitingPlace !== null || (pointer !== null && !groupDrag && !live)) {
        visitingPlace = null;
        endDrag();
      }
    });
  });

  /**
   * Tab drags are handled for the whole window before any other drop target sees them, so a tab can be dropped
   * anywhere on the title bar and pulled off it over content that accepts other drags. `dragenter` is handled
   * like `dragover`, because WebKit takes the drop effect from `dragenter` whenever the pointer crosses into
   * another element, and would refuse a drop made right after the crossing.
   */
  function handleWindowDragOver(event: DragEvent): void {
    const group = groupDragOf(event);
    if (group) {
      dragGroup(event, group);
      return;
    }
    const visitor = visitorOf(event);
    if (visitor) {
      dragVisitor(event, visitor);
      return;
    }
    const kind = dragKind(event);
    const held = kind === "held" ? heldDrag() : null;
    if (held) dragOwnTab(event, held);
    else if (kind === "foreign" && live) dragForeignTab(event, live);
  }

  /**
   * A drop on this window ends the drag here. Another window's tab moves in unless it was pulled off the bar,
   * and the tab this window holds, already in its slot, opens in a new window right away when it was pulled off.
   */
  function handleWindowDrop(event: DragEvent): void {
    const group = groupDragOf(event);
    if (group) {
      dropGroup(event, group);
      return;
    }
    const visitor = visitorOf(event);
    if (visitor) {
      dropVisitor(event, visitor);
      return;
    }
    const kind = dragKind(event);
    if (kind === "foreign" && live) {
      dropForeignTab(event, live);
      return;
    }
    const held = kind === "held" ? heldDrag() : null;
    if (!held) return;
    acceptDrag(event);
    const screen = tearOffWindowPosition(event.screenX, event.screenY);
    const lifted = offBar;
    const origin = nativeDrag?.origin ?? null;
    tabs.finishDrag(held.id, { accepted: true, screen });
    if (lifted) departures.hold(held.id, tabs.detach(held.id, screen), origin);
    else settle(held.id);
    endDrag();
  }

  /** Ease a tab, or the group with the label `key`, dropped on the bar from where it was drawn into its slot. */
  function settle(key: string): void {
    clearTimeout(settleTimer);
    settlingKey = key;
    settleTimer = setTimeout(() => { settlingKey = null; }, TAB_SLIDE_MS);
  }

  /** End a drag that started on one of this window's tabs, as the platform reports it on that tab. */
  function handleDragEnd(event: DragEvent): void {
    const native = nativeDrag;
    if (!native) return;
    const leftWindow = dragEndedOutsideWindow(event, { width: window.innerWidth, height: window.innerHeight }, dragDepth);
    const end = tabs.finishDrag(native.tab.id, {
      accepted: event.dataTransfer?.dropEffect !== "none",
      screen: tearOffWindowPosition(event.screenX, event.screenY),
    });
    if (end) concludeDrag(end, outsideWindow || leftWindow, native.origin);
    else endDrag();
  }

  /**
   * End this window's drag as cancelled when its end never arrived. WebKitGTK may not report the end of a drag
   * dropped on the desktop shell, such as the GNOME top bar, yet no press reaches the page while a drag is under
   * way. Pointer moves prove nothing, because WebKit sends them during a drag after layout changes. Where the
   * tab was dropped is unknown, so it goes back where it started.
   */
  function recoverUnfinishedDrag(): void {
    if (groupDrag) concludeGroupDrag(groupDrag);
    const native = nativeDrag;
    if (!native) return;
    const end = tabs.finishDrag(native.tab.id, { accepted: false, screen: null });
    if (end) concludeDrag(end, false, native.origin);
    else endDrag();
  }

  $effect(() => {
    if (!nativeDrag && !groupDrag) return;
    const options = { capture: true, passive: true };
    window.addEventListener("pointerdown", recoverUnfinishedDrag, options);
    return () => window.removeEventListener("pointerdown", recoverUnfinishedDrag, options);
  });

  /** Put a tab back where its drag started and show it. */
  function restoreTab(id: string, origin: TabOrigin | null): void {
    if (origin) tabs.place([id], origin.place, origin.group);
    tabs.activate(id);
  }

  /**
   * Act on the end of a drag that no drop on this window ended. When this window still holds the tab, a drop
   * another window took moves the tab there, a drag that ended `away` from this window opens the tab in a new
   * window, and otherwise, as when cancelled, the tab goes back where it started.
   */
  function concludeDrag(end: TabDragEnd, away: boolean, origin: TabOrigin | null): void {
    const id = end.tabId;
    if (!tabs.holds(id)) {
      endDrag();
      return;
    }
    const canTearOff = tabs.detachBlock(id) === null;
    if (end.accepted || (away && canTearOff)) {
      if (canTearOff) departures.hold(id, end.accepted ? null : tabs.tearOff(id, end.screen), origin);
      endDrag();
      return;
    }
    slideLayout(() => {
      endDrag();
      restoreTab(id, origin);
    });
  }

  /** Count tab and group drag entries and exits across the document, to tell when a drag left the window. */
  function trackDragDepth(event: DragEvent, change: 1 | -1): void {
    const group = groupDragOf(event);
    if (group) {
      dragDepth += change;
      if (dragDepth > 0) return;
      setGroupStage(group, { at: "outside" });
      addOffset = 0;
      return;
    }
    const visitor = visitorOf(event);
    if (visitor) {
      dragDepth += change;
      if (dragDepth > 0) return;
      visitorLeavesStrip(visitor);
      pointer = null;
      return;
    }
    if (!dragKind(event)) return;
    dragDepth += change;
    if (heldId !== null) {
      const outside = dragDepth <= 0;
      if (outside !== outsideWindow) liftHeldTab(() => { outsideWindow = outside; }, heldId);
      if (outside) addOffset = 0;
    } else if (dragDepth <= 0 && !droppedTab) {
      leaveStrip(live?.tab.id ?? null);
      pointer = null;
    }
  }

  /** Forget the drag in this strip, keeping only another window's tab dropped here until it arrives. */
  function endDrag(): void {
    nativeDrag = null;
    offBar = false;
    outsideWindow = false;
    pointer = null;
    movingOffset = 0;
    addOffset = 0;
    dragDepth = 0;
    if (!droppedTab) {
      incomingPlace = null;
      incomingOffset = 0;
    }
  }

  $effect(() => () => {
    clearTimeout(settleTimer);
    resize.stop();
    departures.dispose();
  });

  $effect(() => {
    // Departing tabs that have gone to their new window.
    const present = new Set(tabs.tabs.map((tab) => tab.id));
    if (departures.ids.some((id) => !present.has(id))) {
      untrack(() => departures.forgetGone((id) => present.has(id)));
    }
  });

  $effect(() => {
    if (stripDragActive) hoverHeld = true;
  });

  $effect(() => {
    // Engines replay the resting pointer after a drag, so only deliberate movement brings hover back.
    if (!hoverHeld || stripDragActive) return;
    return waitForPointerTravel(window, () => { hoverHeld = false; });
  });

  const steadyPointer = createSteadyPointerFilter();
  /** Where the pointer rests in this window, or null while it is outside. */
  let restingPointer: { x: number; y: number } | null = null;

  /** Take the label or tab, or the new tab button, that holds `target` as the hovered one. */
  function hoverTarget(target: Element | null): void {
    const item = target?.closest<HTMLElement>("[data-strip-key]");
    pointerItemKey = item && strip?.contains(item) ? (item.dataset.stripKey ?? null) : null;
    pointerOnAdd = target !== null && addButton?.contains(target) === true;
  }

  /** Hover whatever the strip moved under a resting pointer. */
  function refreshHover(): void {
    if (restingPointer && !hoverQuiet) hoverTarget(document.elementFromPoint(restingPointer.x, restingPointer.y));
  }

  /** Records what the pointer is on, skipping moves that jump like a replay. */
  function trackPointer(event: Event): void {
    const { clientX, clientY } = event as PointerEvent;
    const target = event.target instanceof Element ? event.target : null;
    if (tabHold && !target?.closest(".app-title-bar")) tabHold = null;
    const steady = steadyPointer(clientX, clientY);
    if (event.type === "pointermove" && !steady) return;
    restingPointer = { x: clientX, y: clientY };
    hoverTarget(target);
  }

  function forgetPointer(event: PointerEvent): void {
    if (event.relatedTarget !== null) return;
    restingPointer = null;
    tabHold = null;
    pointerItemKey = null;
    pointerOnAdd = false;
  }

  $effect(() => {
    const options = { capture: true, passive: true };
    for (const type of pointerTrackingEvents) window.addEventListener(type, trackPointer, options);
    window.addEventListener("pointerout", forgetPointer, options);
    return () => {
      for (const type of pointerTrackingEvents) window.removeEventListener(type, trackPointer, options);
      window.removeEventListener("pointerout", forgetPointer, options);
    };
  });

  $effect(() => {
    const options = { capture: true };
    window.addEventListener("dragenter", handleWindowDragOver, options);
    window.addEventListener("dragover", handleWindowDragOver, options);
    window.addEventListener("drop", handleWindowDrop, options);
    return () => {
      window.removeEventListener("dragenter", handleWindowDragOver, options);
      window.removeEventListener("dragover", handleWindowDragOver, options);
      window.removeEventListener("drop", handleWindowDrop, options);
    };
  });

  // Another window saw the drag end, so no drag end reaches this one.
  $effect(() => tabs.onDragEnd((end) => concludeDrag(end, outsideWindow, nativeDrag?.origin ?? null)));

  let previousHeldId: string | null = null;
  $effect.pre(() => {
    const id = heldId;
    untrack(() => {
      const previous = previousHeldId;
      previousHeldId = id;
      if (id === previous || !live) return;
      if (id !== null && incomingPlace !== null) {
        // The tab drawn on its way here arrived, and goes on from where it was drawn.
        movingOffset = incomingOffset;
        incomingPlace = null;
        incomingOffset = 0;
      } else if (id === null) {
        // The tab moved to another window while still dragged, so nothing here draws it until it comes back.
        offBar = false;
        outsideWindow = false;
        pointer = null;
        movingOffset = 0;
        addOffset = 0;
      }
    });
  });

  $effect(() => {
    // Another drag started over this window, which must not keep the previous one's slot.
    void live;
    untrack(() => {
      if (!droppedTab && nativeDrag === null) {
        incomingPlace = null;
        incomingOffset = 0;
      }
    });
  });

  $effect(() => {
    // A tab dropped here holds the slot it was drawn in once it arrives, or gives it back when it does not.
    const dropped = droppedTab;
    if (!dropped) return;
    if (tabs.holds(dropped.id)) {
      untrack(resetIncoming);
      return;
    }
    const timer = setTimeout(() => slideLayout(resetIncoming, [dropped.id]), TAB_ARRIVAL_TIMEOUT_MS);
    return () => clearTimeout(timer);
  });
</script>

<svelte:document
  ondragenter={(event) => trackDragDepth(event, 1)}
  ondragleave={(event) => trackDragDepth(event, -1)}
/>

{#snippet tabFace(tab: WorkspaceTab, iconOnly: boolean)}
  <WorkspaceTabIcon {tab} class="shrink-0" size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} />
  {#if !iconOnly}
    <span class="titlebar-tab-label min-w-0 flex-1 overflow-hidden text-start whitespace-nowrap" use:textOverflowAction>
      <span class="inline-block align-top">{workspaceTabLabel(tab, t)}</span>
    </span>
  {/if}
{/snippet}

<div
  class="flex h-full min-w-0 shrink items-center gap-(--tab-gap) pl-1.5"
  style:--tab-slide={`${TAB_SLIDE_MS}ms`}
  style:--tab-ease={TAB_EASE}
>
  <div
    bind:this={strip}
    class={cn(
      // As tall as the bar, so each group's line runs below its tabs, right on the content's top edge.
      "relative flex h-full min-w-0 items-center gap-(--tab-gap)",
      // A dragged tab may slide past the last slot, and stays drawn there until it settles.
      stripInMotion ? "overflow-visible" : "overflow-clip",
    )}
    style:--tab-held-width={heldWidth === null ? undefined : `${heldWidth}px`}
    role="tablist"
    aria-orientation="horizontal"
  >
    {#if indicatorStyle && !tabsDrawHighlight}
      <div
        class={cn(
          "tab-indicator titlebar-tab-layer absolute rounded-md bg-card",
          activeSplitSide === 0 && "rounded-r-none",
          activeSplitSide === 1 && "rounded-l-none",
        )}
        style={indicatorStyle}
      ></div>
    {/if}
    {#each groupLines as line (line.id)}
      <!-- A group dragged or easing over other tabs hides them, its gaps included. -->
      {#if line.id === movingGroupId || settlingKey === tabStripLabelKey(line.id)}
        <div
          class={cn("titlebar-tab-layer absolute z-2 rounded-md bg-sidebar", line.id !== movingGroupId && "titlebar-settling")}
          style:left={`${line.left}px`}
          style:width={`${line.width}px`}
          style:translate={line.id === movingGroupId ? `${movingOffset}px 0` : undefined}
          aria-hidden="true"
        ></div>
      {/if}
    {/each}
    {#each shownItems as item (item.key)}
      {#if item.kind === "label"}
        {@const { group } = item}
        {@const groupLabel = workspaceTabGroupLabel(group, t)}
        {@const moving = group.id === movingGroupId}
        {@const visitor = group.id === drawnVisitor?.group.id}
        <div
          bind:this={itemElements[item.key]}
          data-strip-key={item.key}
          data-highlighted={hoveredKey === item.key ? "" : undefined}
          class={cn(
            "titlebar-group-label relative z-1 flex shrink-0 rounded-md text-sm font-medium",
            group.title && "max-w-40",
            activeOnly && !moving && "hidden",
            moving && "titlebar-tab-moving",
            group.id === liftedGroupId && "titlebar-tab-lifted",
            settlingKey === item.key && "titlebar-settling",
          )}
          style:--group-color={getEventColor(group.color, theme.current).bg}
          style:translate={moving ? `${movingOffset}px 0` : undefined}
          draggable={!visitor}
          inert={visitor}
          role="presentation"
          title={t("titleBar.group.label", groupLabel, item.count)}
          ondragstart={(event) => handleGroupDragStart(event, group)}
          ondragend={handleGroupDragEnd}
          oncontextmenu={(event) => openGroupEditor(event, group)}
        >
          <button
            type="button"
            class={cn(
              "titlebar-group-toggle flex min-w-0 flex-1 items-center justify-center rounded-md",
              group.title && "px-2.5",
            )}
            aria-expanded={!group.collapsed}
            aria-label={groupLabel}
            onclick={() => toggleGroup(group)}
          >
            <span class="truncate">{group.title}</span>
          </button>
        </div>
      {:else}
      {@const { tab } = item}
      {@const arriving = tab.id === incomingTab?.id}
      {@const active = !arriving && tab.id === tabs.activeTabId}
      {@const fullLabel = workspaceTabFullLabel(tab, t)}
      {@const source = nativeDrag?.tab.id === tab.id}
      {@const moving = arriving || heldId === tab.id}
      {@const lifted = isLifted(tab)}
      {@const inMovingGroup = tab.groupId !== null && tab.groupId === movingGroupId}
      {@const settling = settlingKey === tab.id
        || (tab.groupId !== null && settlingKey === tabStripLabelKey(tab.groupId))}
      {@const hovered = hoveredKey === tab.id}
      {@const side = splitSide(tab.id)}
      {@const partner = !moving && tab.id === partnerId}
      {@const address = tab.id === addressTabId && canOpenTabs ? tabs.address : null}
      {@const iconOnly = compact || tab.pinned}
      <div
        bind:this={itemElements[item.key]}
        data-strip-key={item.key}
        data-active={active ? "" : undefined}
        data-bare={!active && !moving && !partner && !hovered && side === null ? "" : undefined}
        class={cn(
          "titlebar-tab relative z-1 flex items-center rounded-md text-sm font-medium",
          iconOnly && !address && "titlebar-tab-compact",
          address && "titlebar-tab-address",
          address && iconOnly && "titlebar-tab-widened",
          activeOnly && !active && !moving && !partner ? "hidden" : "",
          // A split's tabs join into one piece, closing the strip's gap and squaring their inner corners.
          side === 0 && "rounded-r-none",
          side === 1 && cn("rounded-l-none", !lifted && "-ml-(--tab-gap)"),
          // Highlights change at once, like a browser's, so none lingers on a tab the pointer or the focus left.
          active || moving
            ? "text-foreground dark:text-white"
            : partner
              ? cn("text-foreground dark:text-white", hovered ? "bg-card/75" : "bg-card/50")
              : hovered
                ? "bg-sidebar-accent text-sidebar-accent-foreground"
                : cn("text-sidebar-foreground/70", side !== null && "bg-sidebar-accent/50"),
          (active || moving) && tabsDrawHighlight && "bg-card",
          (moving || inMovingGroup) && "titlebar-tab-moving",
          lifted && "titlebar-tab-lifted",
          settling && "titlebar-settling",
        )}
        style:translate={(moving || inMovingGroup) && !lifted ? `${arriving ? incomingOffset : movingOffset}px 0` : undefined}
        draggable={!address && (!arriving || source)}
        inert={arriving && !source}
        role="presentation"
        title={tabTitle(tab)}
        ondragstart={(event) => handleDragStart(event, tab)}
        ondragend={handleDragEnd}
        oncontextmenu={(event) => onOpenContextMenu(event, tab.id)}
        onmousedown={(event) => handleMouseDown(event, tab)}
        onauxclick={(event) => handleAuxClick(event, tab)}
      >
        {#if address}
          <WorkspaceSearchTab focusRequest={address.focusRequest} listOpenTabs={activeOnly} />
        {:else}
        <button
          type="button"
          role="tab"
          aria-selected={active}
          aria-labelledby={`titlebar-tab-name-${tab.id}`}
          class={cn(
            "titlebar-tab-button flex h-full min-w-0 flex-1 items-center rounded-md",
            iconOnly ? "justify-center" : "gap-1.5 pr-1 pl-3",
          )}
          onclick={() => tabs.activate(tab.id)}
        >
          <!-- Named by a label rather than aria-label, so the tooltip centers on the whole tab, close button included. -->
          <span id={`titlebar-tab-name-${tab.id}`} class="sr-only">{tabs.splitOf(tab.id) ? t("titleBar.split.inSplit", fullLabel) : fullLabel}</span>
          {@render tabFace(tab, iconOnly)}
        </button>
        {/if}
        {#if !iconOnly || address}
          <button
            type="button"
            tabindex="-1"
            class={cn(
              "titlebar-tab-close mr-1 flex shrink-0 items-center justify-center rounded-sm",
              hovered && "hover:bg-sidebar-accent hover:opacity-100",
              active || hovered ? "opacity-70" : "opacity-0",
            )}
            aria-label={t("titleBar.tab.closeTab")}
            title={t("titleBar.tab.withShortcut", t("titleBar.tab.closeTab"), formatShortcut("Mod + W"))}
            onclick={(event) => closeFromButton(event, tab)}
          >
            <X size={12} strokeWidth={1.75} />
          </button>
        {/if}
      </div>
      {/if}
    {/each}
    {#each groupLines as line (line.id)}
      {@const group = groupsById.get(line.id)}
      {#if group}
        <div
          data-group-line={tabStripLabelKey(line.id)}
          class={cn(
            "pointer-events-none absolute bottom-0 z-3 h-(--tab-group-line) rounded-full",
            settlingKey === tabStripLabelKey(line.id) && "titlebar-settling",
          )}
          style:left={`calc(${line.left}px + var(--tab-group-line-inset))`}
          style:width={`calc(${line.width}px - 2 * var(--tab-group-line-inset))`}
          style:translate={line.id === movingGroupId ? `${movingOffset}px 0` : undefined}
          style:background-color={getEventColor(group.color, theme.current).bg}
          aria-hidden="true"
        ></div>
      {/if}
    {/each}
  </div>

  {#if canOpenTabs}
    <button
      bind:this={addButton}
      type="button"
      class={cn(
        "titlebar-add flex shrink-0 items-center justify-center rounded-md text-sidebar-foreground/70",
        addOffset > 0 && "titlebar-add-pushed",
        addHovered && "bg-sidebar-accent text-sidebar-accent-foreground",
      )}
      style:translate={addOffset > 0 ? `${addOffset}px 0` : undefined}
      aria-label={t("titleBar.tab.newTab")}
      title={t("titleBar.tab.withShortcut", t("titleBar.tab.newTab"), formatShortcut("Mod + T"))}
      onclick={() => tabs.newTab("end")}
    >
      <Plus size={ICON_SIZE} strokeWidth={ICON_STROKE_WIDTH} />
    </button>
  {/if}
</div>

{#if editingGroup && editedGroup}
  {@const groupId = editingGroup.id}
  <TitleBarTabGroupEditor
    group={editedGroup}
    left={editingGroup.left}
    canAddTab={canOpenTabs}
    canMoveToNewWindow={tabs.canDetachGroup(groupId)}
    onRename={(title) => tabs.editGroup(groupId, { title })}
    onRecolor={(color) => tabs.editGroup(groupId, { color })}
    onNewTab={() => runGroupAction(tabs.newTabInGroup)}
    onMoveToNewWindow={() => runGroupAction((id) => { void moveGroupToNewWindow(id); })}
    onUngroup={() => runGroupAction(tabs.ungroup)}
    onCloseGroup={() => runGroupAction(tabs.closeGroup)}
    onDismiss={() => { editingGroup = null; }}
  />
{/if}

{#if floating}
  <div
    class={cn(
      "titlebar-tab-floating pointer-events-none fixed z-60 flex h-7 items-center rounded-md bg-card text-sm font-medium text-foreground shadow-(--floating-shadow) dark:text-white",
      compact ? "justify-center" : "gap-1.5 px-3",
    )}
    style={floating.style}
    aria-hidden="true"
  >
    {@render tabFace(floating.tab, compact)}
  </div>
{/if}

{#if floatingGroup}
  <div
    class="pointer-events-none fixed z-60 rounded-md bg-card shadow-(--floating-shadow)"
    style={floatingGroup.style}
    aria-hidden="true"
  >
    <div
      class="titlebar-group-label flex items-center justify-center rounded-md px-2.5 text-sm font-medium"
      style:--group-color={getEventColor(floatingGroup.group.color, theme.current).bg}
    >
      <span class="truncate">{floatingGroup.group.title}</span>
    </div>
  </div>
{/if}

<style>
  /*
   * Browser-like sizing: every tab starts at the same width and all of them shrink evenly when the bar runs out
   * of room. Each tab is a size container, so its own width decides what it can still show.
   */
  .titlebar-tab {
    container-type: inline-size;
    flex: 0 1 auto;
    width: min(var(--tab-held-width, 12.5rem), 12.5rem);
    min-width: 2.25rem;
    height: var(--tab-height);
  }

  /* As wide as the tabs around it, down to the least room to type in. */
  .titlebar-tab.titlebar-tab-address {
    min-width: 4.5rem;
  }

  /* A tab that shows only its icon, and has no room to type in, takes a full tab's width. */
  .titlebar-tab.titlebar-tab-widened {
    width: 12.5rem;
    flex-shrink: 0.25;
    min-width: 7.5rem;
  }

  .titlebar-tab.titlebar-tab-compact {
    width: 28px;
    min-width: 28px;
  }

  /* A group's label, tinted with its color. Its text leans toward the foreground so pale colors stay readable. */
  .titlebar-group-label {
    min-width: 28px;
    height: var(--tab-height);
    background-color: color-mix(in srgb, var(--group-color) 24%, transparent);
    color: color-mix(in srgb, var(--group-color) 65%, var(--foreground));
  }

  .titlebar-group-label[data-highlighted] {
    background-color: color-mix(in srgb, var(--group-color) 36%, transparent);
  }

  @container (width < 6rem) {
    .titlebar-tab:not([data-active]) .titlebar-tab-close {
      display: none;
    }
  }

  /* A name that does not fit fades out at its end, as in browsers. */
  .titlebar-tab-label:global([data-text-overflow]) {
    mask-image: linear-gradient(to right, black calc(100% - min(1.25rem, 100%)), transparent);
  }

  /* The name leaves where its room runs out: at that width the centered icon stays where it was. The active tab gets
     there sooner, since it keeps its close button. */
  @container (width < 2.5rem) {
    .titlebar-tab-label {
      display: none;
    }

    .titlebar-tab-button {
      justify-content: center;
      padding-left: 0;
    }
  }

  @container (width < 4.25rem) {
    .titlebar-tab[data-active] .titlebar-tab-label {
      display: none;
    }

    .titlebar-tab[data-active] .titlebar-tab-button {
      justify-content: center;
      padding-left: 0;
    }
  }

  /* The field needs the room more than the close button does. */
  @container (width < 5.5rem) {
    .titlebar-tab-address .titlebar-tab-close {
      display: none;
    }
  }

  @container (width < 3.5rem) {
    .titlebar-tab-close {
      display: none;
    }

    .titlebar-tab-button {
      padding-right: 0;
    }
  }

  /* A faint line between two unhighlighted tabs, as browsers draw, so the strip reads as separate tabs.
     A border, because it always paints at least one whole screen pixel, where a thin box can round away. */
  .titlebar-tab[data-bare] + .titlebar-tab[data-bare]::before {
    content: "";
    position: absolute;
    top: 50%;
    left: calc(var(--tab-gap) / -2 - 0.25px);
    height: 1rem;
    translate: 0 -50%;
    border-left: 0.5px solid color-mix(in oklab, var(--sidebar-foreground) 9%, transparent);
    pointer-events: none;
  }

  .titlebar-tab-close {
    width: 18px;
    height: 18px;
  }

  /* The new tab button eases back to its place once a tab dragged past the last slot stops pushing it. */
  .titlebar-add {
    width: 28px;
    height: 28px;
    transition: translate var(--tab-slide) var(--tab-ease);
  }

  .titlebar-add.titlebar-add-pushed {
    transition: none;
  }

  /* Lies exactly behind the tabs, which the strip centers. */
  .titlebar-tab-layer {
    top: calc((100% - var(--tab-height)) / 2);
    height: var(--tab-height);
  }

  .tab-indicator {
    transition: none;
  }

  /* The dragged tab or group rides above its neighbors, following the pointer without easing. */
  .titlebar-tab-moving {
    z-index: 2;
  }

  .titlebar-tab-moving .titlebar-tab-close {
    visibility: hidden;
  }

  /* Dropped on the bar, the tab or group eases from where it was drawn into its slot. */
  .titlebar-settling {
    z-index: 2;
    transition: translate var(--tab-slide) var(--tab-ease);
  }

  /* Pulled off the bar, the tab or group gives its slot back and the strip closes around it. */
  [data-strip-key].titlebar-tab-lifted {
    width: 0;
    min-width: 0;
    margin-right: calc(-1 * var(--tab-gap));
    overflow: hidden;
    visibility: hidden;
  }

  @media (prefers-reduced-motion: reduce) {
    .titlebar-add,
    .titlebar-settling {
      transition: none;
    }
  }

  .titlebar-tab-floating {
    max-width: 12.5rem;
  }

  :global(html[data-focus-intent="keyboard"]) .titlebar-tab-button:focus,
  :global(html[data-focus-intent="keyboard"]) .titlebar-group-toggle:focus {
    outline: none;
    box-shadow: inset 0 0 0 2px var(--ring);
  }
</style>
