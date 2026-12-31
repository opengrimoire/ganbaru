<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import type { EventColor } from "$lib/calendar/types";
  import type { QuickNote, QuickNotesCollection, QuickNoteTag } from "$lib/quick-notes/types";
  import {
    QUICK_NOTE_DESKTOP_MASONRY_DENSITY,
    QUICK_NOTE_MASONRY_MIN_CARD_WIDTH,
    quickNoteElementOrder,
    quickNoteMasonryInsertion,
    quickNoteMasonryLayout,
    quickNoteMobileMasonryDensity,
    moveQuickNoteId,
    type MasonryPosition,
    type QuickNoteMasonryDensity,
  } from "$lib/quick-notes/masonry";
  import type { CardRect } from "$lib/quick-notes/card-navigation";
  import { quickNoteReorderStep } from "$lib/quick-notes/shortcuts";
  import type { Theme } from "$lib/themes";
  import { TouchHoldArbiter, touchMovedBeyondSlop } from "$lib/utils/touch-hold";
  import QuickNoteCard from "./QuickNoteCard.svelte";
  import CircleDashed from "@lucide/svelte/icons/circle-dashed";
  import CircleDashedCheck from "@lucide/svelte/icons/circle-dashed-check";
  import { getLocalization } from "$lib/i18n/translator.svelte";

  let {
    notes,
    collection,
    animateLayout = false,
    reorderable = false,
    theme,
    tags,
    untaggedColor,
    onOpen,
    onPin,
    onColor,
    onBackground,
    onTag,
    onCreateTag,
    onAddReminder,
    onRemoveReminder,
    onArchive,
    onUnarchive,
    onTrash,
    onCopyText,
    onRestore,
    onDelete,
    onReorder,
    mobileLayout = false,
    selectedIds = new Set<string>(),
    onSelect,
    onDeselect,
    onToggleSelect,
  }: {
    notes: readonly QuickNote[];
    collection: QuickNotesCollection;
    animateLayout?: boolean;
    reorderable?: boolean;
    theme: Theme;
    tags: readonly QuickNoteTag[];
    /** Color of untagged notes, which a new tag avoids. */
    untaggedColor: EventColor;
    onOpen: (note: QuickNote) => void;
    onPin: (note: QuickNote, pinned: boolean) => void;
    onColor: (note: QuickNote, color: QuickNote["color"]) => void;
    onBackground: (note: QuickNote, background: QuickNote["background"]) => void;
    onTag: (note: QuickNote, tagId: string | null) => void;
    onCreateTag: (name: string, color: EventColor, background: QuickNote["background"]) => Promise<QuickNoteTag>;
    onAddReminder: (note: QuickNote, remindAtMs: number) => void;
    onRemoveReminder: (note: QuickNote, remindAtMs: number) => void;
    onArchive: (note: QuickNote) => void;
    onUnarchive: (note: QuickNote) => void;
    onTrash: (note: QuickNote) => void;
    onCopyText: (note: QuickNote) => Promise<boolean>;
    onRestore: (note: QuickNote) => void;
    onDelete: (note: QuickNote) => void;
    onReorder: (orderedIds: readonly string[], movedId: string, position: number) => void;
    mobileLayout?: boolean;
    /** The notes selected for the panel's action bar. */
    selectedIds?: ReadonlySet<string>;
    /**
     * Adds a note to the selection when a touch holds it still, even where notes cannot be reordered. Without it,
     * touch holds only reorder.
     */
    onSelect?: (noteId: string) => void;
    /** Takes a held note out of the selection once it moves or lands in a new position, since that hold was a reorder. */
    onDeselect?: (noteId: string) => void;
    /** Toggles a note from the selection circle that cards show to a pointer with hover. */
    onToggleSelect?: (noteId: string) => void;
  } = $props();

  /** How long cards need to come to rest after a layout change; a little over their 200 ms transition. */
  const LAYOUT_REST_MS = 240;

  interface PendingPointer {
    pointerId: number;
    pointerType: string;
    noteId: string;
    node: HTMLDivElement;
    startX: number;
    startY: number;
    grabX: number;
    grabY: number;
    width: number;
    height: number;
    /** Touch starts a drag only after a stationary hold, so swipes scroll. */
    hold: boolean;
  }

  interface ActiveDrag extends PendingPointer {
    clientX: number;
    clientY: number;
    originalIndex: number;
  }

  const { t } = getLocalization();
  const selecting = $derived(selectedIds.size > 0);

  interface DropSettle {
    noteId: string;
    node: HTMLDivElement;
    left: number;
    top: number;
    width: number;
    height: number;
  }

  let container = $state<HTMLDivElement | null>(null);
  let width = $state(0);
  let visualOrder = $state<string[]>([]);
  /** The document order of the cards, which follows `visualOrder` only while no card moves. */
  let elementOrder = $state<string[]>([]);
  let positions = $state<Record<string, MasonryPosition>>({});
  let layoutHeight = $state(0);
  let drag = $state<ActiveDrag | null>(null);
  let settling = $state<DropSettle | null>(null);
  let handoffId = $state<string | null>(null);
  let suppressClickFor = $state<string | null>(null);
  let pendingPointer: PendingPointer | null = null;
  let dragFrame: number | null = null;
  let settleTimer: ReturnType<typeof setTimeout> | null = null;
  let previousCursor = "";
  const touchHold = new TouchHoldArbiter();
  const heights = new Map<string, number>();
  /** The note each measured card wrapper shows, for the shared observer's entries. */
  const measuredIds = new Map<Element, string>();
  /**
   * One observer for every card. It reports sizes after layout and before paint, so a card's first frame already
   * has its measured position, and one batch of entries costs one layout.
   */
  const cardObserver = new ResizeObserver((entries) => {
    let changed = false;
    for (const entry of entries) {
      const id = measuredIds.get(entry.target);
      if (id === undefined) continue;
      const height = entry.borderBoxSize?.[0]?.blockSize ?? entry.contentRect.height;
      if (heights.get(id) === height) continue;
      heights.set(id, height);
      changed = true;
    }
    if (changed) applyLayout();
  });
  let layoutScheduled = false;
  const orderedNotes = $derived(notesInOrder(visualOrder));
  const elementNotes = $derived(notesInOrder(elementOrder));

  function notesInOrder(order: readonly string[]): QuickNote[] {
    const byId = new Map(notes.map((note) => [note.id, note]));
    return order
      .map((id) => byId.get(id))
      .filter((note): note is QuickNote => note !== undefined);
  }

  function layoutWidth(): number {
    return width || container?.clientWidth || QUICK_NOTE_MASONRY_MIN_CARD_WIDTH;
  }

  function density(availableWidth: number): QuickNoteMasonryDensity {
    return mobileLayout
      ? quickNoteMobileMasonryDensity(availableWidth)
      : QUICK_NOTE_DESKTOP_MASONRY_DENSITY;
  }

  function layoutFor(availableWidth: number, cardHeights: readonly number[]): ReturnType<typeof quickNoteMasonryLayout> {
    const { minimumCardWidth, maximumColumns } = density(availableWidth);
    return quickNoteMasonryLayout(availableWidth, cardHeights, minimumCardWidth, undefined, maximumColumns);
  }

  function applyLayout(): void {
    const layout = layoutFor(layoutWidth(), orderedNotes.map((note) => heights.get(note.id) ?? 120));
    positions = Object.fromEntries(orderedNotes.map((note, index) => [note.id, layout.positions[index]]));
    layoutHeight = layout.height;
  }

  /** Lays out once after the current batch of changes, before the browser paints. */
  function scheduleLayout(): void {
    if (layoutScheduled) return;
    layoutScheduled = true;
    queueMicrotask(() => {
      layoutScheduled = false;
      applyLayout();
    });
  }

  function measure(node: HTMLElement, noteId: string): { update: (id: string) => void; destroy: () => void } {
    let id = noteId;
    measuredIds.set(node, id);
    cardObserver.observe(node);
    return {
      update(nextId: string) {
        const height = heights.get(id);
        heights.delete(id);
        id = nextId;
        measuredIds.set(node, id);
        if (height !== undefined) heights.set(id, height);
        scheduleLayout();
      },
      destroy() {
        cardObserver.unobserve(node);
        measuredIds.delete(node);
        heights.delete(id);
      },
    };
  }

  function pointerCanStart(event: PointerEvent): boolean {
    if (event.button !== 0 || !event.isPrimary) return false;
    if (!reorderable && !(onSelect && event.pointerType === "touch")) return false;
    const target = event.target instanceof Element ? event.target : null;
    return target?.closest("[data-quick-note-no-drag]") === null;
  }

  function startPointer(event: PointerEvent, noteId: string, node: HTMLDivElement): void {
    if (!pointerCanStart(event)) return;
    completeDropSettle();
    const rect = node.getBoundingClientRect();
    const pending: PendingPointer = {
      pointerId: event.pointerId,
      pointerType: event.pointerType,
      noteId,
      node,
      startX: event.clientX,
      startY: event.clientY,
      grabX: event.clientX - rect.left,
      grabY: event.clientY - rect.top,
      width: rect.width,
      height: rect.height,
      hold: event.pointerType === "touch",
    };
    pendingPointer = pending;
    if (pending.hold) {
      touchHold.begin(event, () => {
        if (pendingPointer !== pending || drag) {
          touchHold.finish();
          return;
        }
        onSelect?.(pending.noteId);
        if (reorderable) activateDrag(pending, pending.startX, pending.startY);
        else holdWithoutDrag(pending);
      });
    }
  }

  /**
   * Keeps a hold that only selects in charge of its pointer until release, so the release arrives even off the
   * card, and swallows the click the release may send.
   */
  function holdWithoutDrag(pending: PendingPointer): void {
    pending.node.setPointerCapture(pending.pointerId);
    suppressClickFor = pending.noteId;
  }

  /** Lets clicks reach the note again once the click its release sends, if any, has been swallowed. */
  function releaseClickSuppression(noteId: string): void {
    setTimeout(() => { if (suppressClickFor === noteId) suppressClickFor = null; }, 0);
  }

  /**
   * Captures the pointer only once a drag starts: a captured pointer sends the click that follows
   * to the card wrapper instead of the card's open button.
   */
  function activateDrag(pending: PendingPointer, clientX: number, clientY: number): void {
    pending.node.setPointerCapture(pending.pointerId);
    previousCursor = document.documentElement.style.cursor;
    document.documentElement.style.cursor = "grabbing";
    document.documentElement.dataset.quickNoteDragging = "true";
    suppressClickFor = pending.noteId;
    drag = {
      ...pending,
      clientX,
      clientY,
      originalIndex: visualOrder.indexOf(pending.noteId),
    };
    scheduleDragFrame();
  }

  function movePointer(event: PointerEvent): void {
    const pending = pendingPointer;
    if (!pending || pending.pointerId !== event.pointerId) return;
    if (!drag) {
      // An uncaptured press can be released outside the card, where its pointerup never arrives.
      if ((event.buttons & 1) === 0) {
        pendingPointer = null;
        touchHold.finish();
        return;
      }
      // A touch hold activates from its timer; earlier movement belongs to native scrolling.
      if (pending.hold) return;
      const threshold = pending.pointerType === "touch" ? 3 : 5;
      if (Math.hypot(event.clientX - pending.startX, event.clientY - pending.startY) < threshold) return;
      activateDrag(pending, event.clientX, event.clientY);
    } else {
      drag = { ...drag, clientX: event.clientX, clientY: event.clientY };
      // A hold that starts moving is a reorder, so the note's actions step aside.
      if (selectedIds.has(drag.noteId) && touchMovedBeyondSlop(drag.clientX - drag.startX, drag.clientY - drag.startY)) {
        onDeselect?.(drag.noteId);
      }
    }
    event.preventDefault();
    scheduleDragFrame();
  }

  function scrollVelocity(clientY: number): number {
    const scroller = container?.closest<HTMLElement>("[data-quick-notes-scroll]");
    if (!scroller) return 0;
    const rect = scroller.getBoundingClientRect();
    const edge = Math.min(72, rect.height * 0.22);
    if (clientY < rect.top + edge) return -16 * (1 - Math.max(0, clientY - rect.top) / edge);
    if (clientY > rect.bottom - edge) return 16 * (1 - Math.max(0, rect.bottom - clientY) / edge);
    return 0;
  }

  function updateDragOrder(): void {
    if (!drag || !container) return;
    const draggedIndex = visualOrder.indexOf(drag.noteId);
    if (draggedIndex < 0) return;
    const rect = container.getBoundingClientRect();
    const cardHeights = visualOrder.map((id) => heights.get(id) ?? (id === drag?.noteId ? drag.height : 120));
    const targetLeft = drag.clientX - drag.grabX - rect.left;
    const targetTop = drag.clientY - drag.grabY - rect.top;
    const availableWidth = layoutWidth();
    const insertion = quickNoteMasonryInsertion(
      availableWidth,
      cardHeights,
      draggedIndex,
      targetLeft,
      targetTop,
      draggedIndex,
      density(availableWidth),
    );
    const currentPosition = layoutFor(availableWidth, cardHeights).positions[draggedIndex];
    const currentDistance = currentPosition
      ? (currentPosition.left - targetLeft) ** 2 + (currentPosition.top - targetTop) ** 2
      : Number.POSITIVE_INFINITY;
    if (insertion.index !== draggedIndex && insertion.distanceSquared + 144 < currentDistance) {
      visualOrder = moveQuickNoteId(
        visualOrder,
        drag.noteId,
        insertion.index > draggedIndex ? 1 : -1,
      );
      if (Math.abs(insertion.index - draggedIndex) > 1) {
        const next = [...visualOrder];
        const current = next.indexOf(drag.noteId);
        next.splice(current, 1);
        next.splice(insertion.index, 0, drag.noteId);
        visualOrder = next;
      }
      applyLayout();
    }
  }

  function runDragFrame(): void {
    dragFrame = null;
    if (!drag) return;
    const scroller = container?.closest<HTMLElement>("[data-quick-notes-scroll]");
    const velocity = scrollVelocity(drag.clientY);
    if (scroller && velocity !== 0) scroller.scrollTop += velocity;
    updateDragOrder();
    if (velocity !== 0) scheduleDragFrame();
  }

  function scheduleDragFrame(): void {
    if (dragFrame === null) dragFrame = requestAnimationFrame(runDragFrame);
  }

  function restoreDocumentDragState(): void {
    document.documentElement.style.cursor = previousCursor;
    delete document.documentElement.dataset.quickNoteDragging;
  }

  function finishPointer(event: PointerEvent, cancelled: boolean): void {
    const pending = pendingPointer;
    if (!pending || pending.pointerId !== event.pointerId) return;
    if (drag) drag = { ...drag, clientX: event.clientX, clientY: event.clientY };
    updateDragOrder();
    const active = drag;
    pendingPointer = null;
    touchHold.finish();
    if (pending.node.hasPointerCapture(event.pointerId)) pending.node.releasePointerCapture(event.pointerId);
    if (!active) {
      if (suppressClickFor === pending.noteId) releaseClickSuppression(pending.noteId);
      return;
    }
    event.preventDefault();
    if (dragFrame !== null) cancelAnimationFrame(dragFrame);
    dragFrame = null;
    restoreDocumentDragState();
    if (cancelled) {
      drag = null;
      visualOrder = notes.map((note) => note.id);
      applyLayout();
      void suppressLayoutTransition(active.noteId, active.node);
    } else {
      const position = visualOrder.indexOf(active.noteId);
      if (position !== active.originalIndex) {
        onReorder(visualOrder, active.noteId, position);
        if (selectedIds.has(active.noteId)) onDeselect?.(active.noteId);
      }
      void settleDrop(active);
    }
    releaseClickSuppression(active.noteId);
  }

  async function settleDrop(active: ActiveDrag): Promise<void> {
    const position = positions[active.noteId];
    const rect = container?.getBoundingClientRect();
    if (!position || !rect) {
      drag = null;
      void suppressLayoutTransition(active.noteId, active.node);
      return;
    }
    settling = {
      noteId: active.noteId,
      node: active.node,
      left: active.clientX - active.grabX,
      top: active.clientY - active.grabY,
      width: active.width,
      height: active.height,
    };
    drag = null;
    await tick();
    if (settling?.noteId !== active.noteId) return;
    active.node.getBoundingClientRect();
    settling = {
      ...settling,
      left: rect.left + position.left,
      top: rect.top + position.top,
      width: position.width,
    };
    if (settleTimer) clearTimeout(settleTimer);
    const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    settleTimer = setTimeout(completeDropSettle, reducedMotion ? 0 : 180);
  }

  /**
   * Returns a card from fixed positioning to its masonry slot without a layout transition. The browser must compute
   * the slot position while transitions are off; otherwise turning them back on animates the card from the list's
   * corner, where `transform: none` left it, to the slot.
   */
  async function suppressLayoutTransition(noteId: string, node: HTMLElement): Promise<void> {
    handoffId = noteId;
    await tick();
    if (handoffId !== noteId) return;
    void getComputedStyle(node).transform;
    handoffId = null;
  }

  function completeDropSettle(): void {
    const active = settling;
    if (settleTimer) clearTimeout(settleTimer);
    settleTimer = null;
    settling = null;
    if (active) void suppressLayoutTransition(active.noteId, active.node);
  }

  function cancelDragFromKeyboard(event: KeyboardEvent): void {
    if (event.key !== "Escape" || !drag || !pendingPointer) return;
    event.preventDefault();
    event.stopPropagation();
    const active = drag;
    const pending = pendingPointer;
    pendingPointer = null;
    touchHold.finish();
    if (pending.node.hasPointerCapture(pending.pointerId)) pending.node.releasePointerCapture(pending.pointerId);
    if (dragFrame !== null) cancelAnimationFrame(dragFrame);
    dragFrame = null;
    restoreDocumentDragState();
    drag = null;
    visualOrder = notes.map((note) => note.id);
    applyLayout();
    void suppressLayoutTransition(active.noteId, active.node);
    releaseClickSuppression(active.noteId);
  }

  function suppressDraggedClick(event: MouseEvent, noteId: string): void {
    if (suppressClickFor !== noteId) return;
    event.preventDefault();
    event.stopPropagation();
    suppressClickFor = null;
  }

  /** Puts the cards in the document in their visual order. A moved element loses focus, so focus is put back. */
  async function alignElementOrder(): Promise<void> {
    const focused = document.activeElement;
    elementOrder = [...visualOrder];
    await tick();
    if (focused instanceof HTMLElement && container?.contains(focused) && document.activeElement !== focused) {
      focused.focus({ preventScroll: true });
    }
  }

  function keyboardMove(noteId: string, direction: -1 | 1): void {
    const next = moveQuickNoteId(visualOrder, noteId, direction);
    if (next.every((id, index) => id === visualOrder[index])) return;
    visualOrder = next;
    applyLayout();
    onReorder(visualOrder, noteId, visualOrder.indexOf(noteId));
  }

  function reorderFromKeyboard(event: KeyboardEvent, noteId: string): void {
    const step = reorderable ? quickNoteReorderStep(event) : null;
    if (step === null) return;
    event.preventDefault();
    event.stopPropagation();
    keyboardMove(noteId, step);
  }

  /**
   * The area of every card in the coordinates of the scrolled content whose top left corner shows at `origin` in the
   * window. It comes from the layout rather than the elements, which can still be moving to it.
   */
  export function cardRects(origin: { left: number; top: number }): CardRect[] {
    if (!container) return [];
    const bounds = container.getBoundingClientRect();
    return visualOrder.flatMap((id) => {
      const position = positions[id];
      if (!position) return [];
      return [{
        id,
        left: bounds.left - origin.left + position.left,
        top: bounds.top - origin.top + position.top,
        width: position.width,
        height: heights.get(id) ?? 120,
      }];
    });
  }

  function wrapperStyle(noteId: string, position: MasonryPosition | undefined): string {
    if (drag?.noteId === noteId) {
      return `position: fixed; left: ${drag.clientX - drag.grabX}px; top: ${drag.clientY - drag.grabY}px; width: ${drag.width}px; height: ${drag.height}px; transform: none; z-index: 70;`;
    }
    if (settling?.noteId === noteId) {
      return `position: fixed; left: ${settling.left}px; top: ${settling.top}px; width: ${settling.width}px; height: ${settling.height}px; transform: none; z-index: 70;`;
    }
    return position
      ? `width: ${position.width}px; transform: translate(${position.left}px, ${position.top}px);`
      : `width: ${QUICK_NOTE_MASONRY_MIN_CARD_WIDTH}px;`;
  }

  /**
   * Keeps a dragged card from scrolling the list. The listener stays registered so the browser
   * treats touches on cards as cancelable from their start.
   */
  function blockDraggedTouchScroll(event: TouchEvent): void {
    if (drag && event.cancelable) event.preventDefault();
  }

  /** Android long presses open a context menu that would interrupt a touch hold. */
  function blockMobileContextMenu(event: MouseEvent): void {
    if (mobileLayout) event.preventDefault();
  }

  /** A right click selects the note, whose actions then show in the panel's bar in place of a context menu. */
  function selectFromContextMenu(event: MouseEvent & { currentTarget: HTMLDivElement }, noteId: string): void {
    if (mobileLayout || !onSelect) return;
    event.preventDefault();
    event.currentTarget.focus({ preventScroll: true });
    onSelect(noteId);
  }

  onMount(() => {
    if (!container) return;
    const list = container;
    const observer = new ResizeObserver(([entry]) => {
      width = entry?.contentRect.width ?? container?.clientWidth ?? 0;
      applyLayout();
    });
    observer.observe(list);
    window.addEventListener("keydown", cancelDragFromKeyboard, true);
    list.addEventListener("touchmove", blockDraggedTouchScroll, { passive: false });
    width = list.clientWidth;
    scheduleLayout();
    return () => {
      observer.disconnect();
      window.removeEventListener("keydown", cancelDragFromKeyboard, true);
      list.removeEventListener("touchmove", blockDraggedTouchScroll);
      touchHold.finish();
      cardObserver.disconnect();
      if (dragFrame !== null) cancelAnimationFrame(dragFrame);
      if (settleTimer) clearTimeout(settleTimer);
      if (drag) {
        restoreDocumentDragState();
      }
    };
  });

  $effect.pre(() => {
    const sourceOrder = notes.map((note) => note.id);
    if (!drag && sourceOrder.join("|") !== visualOrder.join("|")) visualOrder = sourceOrder;
    const visual = visualOrder;
    untrack(() => { elementOrder = quickNoteElementOrder(elementOrder, visual); });
  });

  // Keyboard and screen reader order follow the document, so it catches up as soon as the cards rest.
  $effect(() => {
    if (drag || settling || elementOrder.every((id, index) => id === visualOrder[index])) return;
    const timer = setTimeout(() => void alignElementOrder(), LAYOUT_REST_MS);
    return () => clearTimeout(timer);
  });

  $effect(() => {
    void orderedNotes.map((note) => note.id).join("|");
    scheduleLayout();
  });
</script>

<div bind:this={container} class="relative w-full" style="height: {layoutHeight}px;" role="list" oncontextmenu={blockMobileContextMenu}>
  {#each elementNotes as note (note.id)}
    {@const position = positions[note.id]}
    <!-- The element with the focus takes the reorder keys, so a note keeps them wherever its focus rests. -->
    <!-- The selection outline is on a pseudo-element: when the outline of the note itself goes away, WebKitGTK leaves parts of the selection circle painted. -->
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <div
      use:measure={note.id}
      class={`absolute left-0 top-0 outline-none ${animateLayout || drag || settling ? "will-change-transform" : ""} ${drag?.noteId === note.id ? "cursor-grabbing opacity-95 shadow-2xl" : settling?.noteId === note.id ? "quick-note-drop-settling opacity-95 shadow-2xl" : reorderable ? "cursor-grab" : ""} ${(animateLayout || drag || settling) && drag?.noteId !== note.id && settling?.noteId !== note.id && handoffId !== note.id ? "motion-safe:transition-transform motion-safe:duration-200 motion-safe:ease-out" : ""} ${selectedIds.has(note.id) ? "rounded-xl after:pointer-events-none after:absolute after:inset-0 after:rounded-xl after:outline-2 after:outline-offset-2 after:outline-primary" : ""}`}
      tabindex="-1"
      data-quick-note-id={note.id}
      data-quick-note-dragged={suppressClickFor === note.id || undefined}
      style={wrapperStyle(note.id, position)}
      role="listitem"
      onpointerdown={(event) => startPointer(event, note.id, event.currentTarget)}
      onpointermove={movePointer}
      onpointerup={(event) => finishPointer(event, false)}
      onpointercancel={(event) => finishPointer(event, true)}
      onclickcapture={(event) => suppressDraggedClick(event, note.id)}
      oncontextmenu={(event) => selectFromContextMenu(event, note.id)}
      onkeydown={(event) => reorderFromKeyboard(event, note.id)}
    >
      <QuickNoteCard
        {note}
        {collection}
        {theme}
        {tags}
        {untaggedColor}
        {mobileLayout}
        onOpen={() => onOpen(note)}
        onPin={(pinned) => onPin(note, pinned)}
        onColor={(color) => onColor(note, color)}
        onBackground={(background) => onBackground(note, background)}
        onTag={(tagId) => onTag(note, tagId)}
        {onCreateTag}
        onAddReminder={(time) => onAddReminder(note, time)}
        onRemoveReminder={(time) => onRemoveReminder(note, time)}
        onArchive={() => onArchive(note)}
        onUnarchive={() => onUnarchive(note)}
        onTrash={() => onTrash(note)}
        onCopyText={() => onCopyText(note)}
        onRestore={() => onRestore(note)}
        onDelete={() => onDelete(note)}
        {selecting}
      />
      {#if onToggleSelect && !mobileLayout}
        {@const selected = selectedIds.has(note.id)}
        <button
          type="button"
          class={`quick-note-select absolute -left-1.5 -top-1.5 z-10 flex size-6 items-center justify-center rounded-full shadow-sm transition-colors ${selected ? "bg-primary text-primary-foreground" : "bg-background text-foreground hover:bg-accent"}`}
          data-shown={selecting ? "" : undefined}
          data-quick-note-no-drag
          aria-pressed={selected}
          aria-label={selected ? t("quickNotes.selection.deselect") : t("quickNotes.selection.select")}
          title={selected ? t("quickNotes.selection.deselect") : t("quickNotes.selection.select")}
          onclick={() => onToggleSelect(note.id)}
        >
          {#if selected}<CircleDashedCheck class="size-4" strokeWidth={1.75} />{:else}<CircleDashed class="size-4" strokeWidth={1.75} />{/if}
        </button>
      {/if}
    </div>
  {/each}
</div>

<style>
  /* While nothing is selected, a pointer with hover sees a card's selection circle only on the card it points at. Keyboard
     focus shows it too, while a clicked circle keeps no hold on it once the pointer leaves. It appears without a fade for
     the reason given in the card's styles. */
  @media (hover: hover) and (pointer: fine) {
    .quick-note-select:not([data-shown]) {
      opacity: 0;
    }

    [data-quick-note-id]:hover > .quick-note-select,
    [data-quick-note-id]:has(:focus-visible) > .quick-note-select {
      opacity: 1;
    }

    /* An open note covers the card, whose circle stays hidden under the pointer, as the card's actions do. */
    :global([data-quick-notes-covered]) [data-quick-note-id] > .quick-note-select:not([data-shown]) {
      opacity: 0;
    }
  }

  .quick-note-drop-settling {
    transition-property: left, top, width;
    transition-duration: 160ms;
    transition-timing-function: cubic-bezier(0.2, 0, 0, 1);
  }

  @media (prefers-reduced-motion: reduce) {
    .quick-note-drop-settling {
      transition-duration: 0ms;
    }
  }
</style>
