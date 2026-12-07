<script lang="ts">
  import { onMount, tick } from "svelte";
  import ArrowLeft from "@lucide/svelte/icons/arrow-left";
  import Brush from "@lucide/svelte/icons/brush";
  import Check from "@lucide/svelte/icons/check";
  import EllipsisVertical from "@lucide/svelte/icons/ellipsis-vertical";
  import Eraser from "@lucide/svelte/icons/eraser";
  import Highlighter from "@lucide/svelte/icons/highlighter";
  import LassoSelect from "@lucide/svelte/icons/lasso-select";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Pen from "@lucide/svelte/icons/pen";
  import Redo2 from "@lucide/svelte/icons/redo-2";
  import Trash2 from "@lucide/svelte/icons/trash";
  import Undo2 from "@lucide/svelte/icons/undo-2";
  import { importQuickNoteImage, QuickNoteImageError } from "$lib/api/quick-notes";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import {
    DRAWING_BRUSH_DEFAULTS,
    DRAWING_BRUSH_SIZES,
    DRAWING_COLORS,
    DRAWING_MAX_POINTS,
    DRAWING_TOOLS,
    DRAWING_WIDTH,
    appendDrawingPoint,
    clampDrawingMove,
    clampDrawingPoint,
    createDrawingHistory,
    drawingBrushOpacity,
    drawingContentBottom,
    drawingExportScale,
    drawingHistoryReducer,
    drawingPointCount,
    drawingSavedHeight,
    drawingStrokeAt,
    drawingStrokeCommands,
    drawingStrokesBounds,
    drawingStrokesInLasso,
    drawingStrokesTouched,
    encodeDrawingPng,
    grownDrawingHeight,
    isDrawingBrush,
    moveDrawingStrokes,
    removeDrawingStrokes,
    traceDrawingPath,
    type Drawing,
    type DrawingBounds,
    type DrawingBrush,
    type DrawingBrushStyle,
    type DrawingEditorResult,
    type DrawingHistory,
    type DrawingHistoryAction,
    type DrawingPoint,
    type DrawingStroke,
    type DrawingTool,
  } from "$lib/quick-notes/drawing";
  import { quickNoteHistoryShortcutAction } from "$lib/quick-notes/history";
  import { QUICK_NOTE_IMAGE_MAX_BYTES } from "$lib/quick-notes/types";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { portal } from "$lib/utils/portal";

  /**
   * Full-window drawing editor for a Quick note. It edits strokes on a white page of fixed logical width that grows
   * downward, and on close saves them as a PNG image whose text chunk carries the strokes for later editing.
   */
  let {
    drawing = null,
    onDone,
  }: {
    /** The drawing to edit, or null to start a new one. */
    drawing?: Drawing | null;
    /** Runs once the editor closes, with what the note should do with the drawing. */
    onDone: (result: DrawingEditorResult) => void;
  } = $props();

  /** Widest the page shows, in CSS pixels; wider windows show neutral space beside it. */
  const MAX_PAGE_CSS_WIDTH = 840;
  /** Pointer travel between kept samples, in CSS pixels. */
  const SAMPLE_SPACING = 1.5;
  /** Eraser reach around the pointer, in CSS pixels. */
  const ERASER_RADIUS = 10;
  /** Reach of a tap that selects one stroke, in CSS pixels. */
  const TAP_RADIUS = 8;
  /** Lasso travel below which a select press counts as a tap, in CSS pixels. */
  const TAP_SLOP = 6;
  /** Space around the selection box that still grabs the selection, in CSS pixels. */
  const SELECTION_PADDING = 10;
  const PAGE_COLOR = "#ffffff";
  const GUIDE_COLOR = "#5f6368";
  const NOTICE_MS = 2600;

  type Gesture =
    | { kind: "draw"; pointerId: number; brush: DrawingBrush; style: DrawingBrushStyle; points: readonly DrawingPoint[] }
    | { kind: "erase"; pointerId: number; last: DrawingPoint; erased: Set<string> }
    | { kind: "lasso"; pointerId: number; points: DrawingPoint[]; travel: number }
    | { kind: "move"; pointerId: number; start: DrawingPoint; bounds: DrawingBounds; offset: DrawingPoint }
    | { kind: "pan"; startScroll: number; startMid: number };

  type SaveState =
    | { kind: "idle" }
    | { kind: "saving" }
    | { kind: "failed"; message: string };

  type Panel = "options" | "more" | null;

  const { t } = getLocalization();
  const mobileBackStack = getMobileBackStack();
  // The editor opens once per drawing, so the opening drawing is read once.
  // svelte-ignore state_referenced_locally
  const opening = drawing;

  const openingHistory = createDrawingHistory(opening?.strokes ?? []);
  /** The strokes the editor opened with; the drawing changed when the present strokes are another array. */
  const initialStrokes = openingHistory.present;
  let history = $state.raw<DrawingHistory>(openingHistory);
  /** Page height in logical units; it only grows. */
  let height = $state(opening?.height ?? 1);
  let tool = $state<DrawingTool>("pen");
  let brushStyles = $state<Record<DrawingBrush, DrawingBrushStyle>>({
    pen: { ...DRAWING_BRUSH_DEFAULTS.pen },
    marker: { ...DRAWING_BRUSH_DEFAULTS.marker },
    highlighter: { ...DRAWING_BRUSH_DEFAULTS.highlighter },
  });
  let panel = $state<Panel>(null);
  let selection = $state.raw<ReadonlySet<string>>(new Set());
  let save = $state<SaveState>({ kind: "idle" });
  let notice = $state<string | null>(null);
  let stageSize = $state({ width: 0, height: 0 });
  let scrollTop = $state(0);

  let root = $state<HTMLDivElement | null>(null);
  let scroller = $state<HTMLDivElement | null>(null);
  let baseCanvas = $state<HTMLCanvasElement | null>(null);
  let liveCanvas = $state<HTMLCanvasElement | null>(null);
  let panelElement = $state<HTMLDivElement | null>(null);
  let optionsTrigger = $state<HTMLElement | null>(null);
  let moreButton = $state<HTMLButtonElement | null>(null);

  /** The gesture in progress; plain state, since the canvases redraw on demand rather than through reactivity. */
  let gesture: Gesture | null = null;
  const touches = new Map<number, { x: number; y: number }>();
  let strokeCounter = 0;
  let frame = 0;
  let baseDirty = true;
  let noticeTimer: ReturnType<typeof setTimeout> | null = null;
  let closed = false;
  const paths = new WeakMap<DrawingStroke, Path2D>();
  const boundsCache = new WeakMap<DrawingStroke, DrawingBounds | null>();

  const strokes = $derived(history.present);
  const pageWidth = $derived(Math.max(1, Math.min(stageSize.width, MAX_PAGE_CSS_WIDTH)));
  const pageLeft = $derived(Math.max(0, (stageSize.width - pageWidth) / 2));
  /** CSS pixels per logical unit. */
  const scale = $derived(pageWidth / DRAWING_WIDTH);
  const viewportUnits = $derived(stageSize.height / scale);
  const liveSelection = $derived(new Set(strokes.filter((stroke) => selection.has(stroke.id)).map((stroke) => stroke.id)));
  const canUndo = $derived(history.past.length > 0);
  const canRedo = $derived(history.future.length > 0);
  const busy = $derived(save.kind === "saving");
  const activeBrush = $derived(isDrawingBrush(tool) ? tool : null);

  // The page always fills the window below the bars, and grows when the window does.
  $effect(() => {
    if (stageSize.height > 0 && height < viewportUnits) height = Math.ceil(viewportUnits);
  });

  $effect(() => {
    void strokes;
    void height;
    void stageSize;
    void scrollTop;
    void liveSelection;
    requestDraw(true);
  });

  function toolLabel(value: DrawingTool): string {
    return t(`quickNotes.drawing.tool.${value}`);
  }

  function showNotice(message: string): void {
    notice = message;
    if (noticeTimer) clearTimeout(noticeTimer);
    noticeTimer = setTimeout(() => { notice = null; }, NOTICE_MS);
  }

  function dispatch(action: DrawingHistoryAction): void {
    history = drawingHistoryReducer(history, action);
  }

  function commit(next: readonly DrawingStroke[]): void {
    dispatch({ type: "commit", strokes: next });
    height = grownDrawingHeight(height, drawingContentBottom(next), viewportUnits);
  }

  function step(action: "undo" | "redo"): void {
    if (gesture || busy) return;
    dispatch({ type: action });
  }

  // Drawing.

  function strokePath(stroke: DrawingStroke): Path2D {
    const cached = paths.get(stroke);
    if (cached) return cached;
    const path = new Path2D();
    traceDrawingPath(path, drawingStrokeCommands(stroke.points));
    paths.set(stroke, path);
    return path;
  }

  function strokeBounds(stroke: DrawingStroke): DrawingBounds | null {
    if (boundsCache.has(stroke)) return boundsCache.get(stroke) ?? null;
    const bounds = drawingStrokesBounds([stroke]);
    boundsCache.set(stroke, bounds);
    return bounds;
  }

  function prepareStroke(context: CanvasRenderingContext2D, brush: DrawingBrush, style: DrawingBrushStyle): void {
    context.strokeStyle = style.color;
    context.lineWidth = style.size;
    context.lineCap = brush === "highlighter" ? "square" : "round";
    context.lineJoin = "round";
    context.globalAlpha = drawingBrushOpacity(brush);
    context.globalCompositeOperation = brush === "highlighter" ? "multiply" : "source-over";
  }

  function paintStroke(context: CanvasRenderingContext2D, stroke: DrawingStroke): void {
    prepareStroke(context, stroke.brush, stroke);
    context.stroke(strokePath(stroke));
  }

  /** Paints strokes onto a context already scaled to logical units, skipping the hidden ones and those outside `top` to `bottom`. */
  function paintStrokes(
    context: CanvasRenderingContext2D,
    list: readonly DrawingStroke[],
    hidden: ReadonlySet<string> | null,
    top: number,
    bottom: number,
  ): void {
    for (const stroke of list) {
      if (hidden?.has(stroke.id)) continue;
      const bounds = strokeBounds(stroke);
      if (!bounds || bounds.maxY < top || bounds.minY > bottom) continue;
      paintStroke(context, stroke);
    }
    context.globalAlpha = 1;
    context.globalCompositeOperation = "source-over";
  }

  function prepareCanvas(canvas: HTMLCanvasElement | null): CanvasRenderingContext2D | null {
    if (!canvas || stageSize.width === 0) return null;
    const ratio = window.devicePixelRatio || 1;
    const width = Math.round(stageSize.width * ratio);
    const canvasHeight = Math.round(stageSize.height * ratio);
    if (canvas.width !== width) canvas.width = width;
    if (canvas.height !== canvasHeight) canvas.height = canvasHeight;
    const context = canvas.getContext("2d");
    if (!context) return null;
    context.setTransform(1, 0, 0, 1, 0, 0);
    context.clearRect(0, 0, canvas.width, canvas.height);
    context.setTransform(ratio * scale, 0, 0, ratio * scale, ratio * pageLeft, -ratio * scrollTop);
    return context;
  }

  function drawBase(): void {
    const context = prepareCanvas(baseCanvas);
    if (!context) return;
    context.fillStyle = PAGE_COLOR;
    context.fillRect(0, 0, DRAWING_WIDTH, height);
    let hidden: ReadonlySet<string> | null = null;
    if (gesture?.kind === "erase") hidden = gesture.erased;
    else if (gesture?.kind === "move") hidden = liveSelection;
    const top = scrollTop / scale;
    paintStrokes(context, strokes, hidden, top, top + viewportUnits);
  }

  function selectionBox(context: CanvasRenderingContext2D, bounds: DrawingBounds, offset: DrawingPoint): void {
    const pad = SELECTION_PADDING / scale;
    context.globalAlpha = 1;
    context.globalCompositeOperation = "source-over";
    context.strokeStyle = GUIDE_COLOR;
    context.lineWidth = 1.5 / scale;
    context.setLineDash([6 / scale, 4 / scale]);
    context.strokeRect(
      bounds.minX + offset.x - pad,
      bounds.minY + offset.y - pad,
      bounds.maxX - bounds.minX + pad * 2,
      bounds.maxY - bounds.minY + pad * 2,
    );
    context.setLineDash([]);
  }

  function drawLive(): void {
    const context = prepareCanvas(liveCanvas);
    if (!context) return;
    const current = gesture;
    if (current?.kind === "draw" && current.points.length > 0) {
      prepareStroke(context, current.brush, current.style);
      // The live layer multiplies onto the page through CSS, so a highlighter paints normally here.
      context.globalCompositeOperation = "source-over";
      context.beginPath();
      traceDrawingPath(context, drawingStrokeCommands(current.points));
      context.stroke();
      context.globalAlpha = 1;
    } else if (current?.kind === "lasso" && current.points.length > 1) {
      context.strokeStyle = GUIDE_COLOR;
      context.lineWidth = 1.5 / scale;
      context.setLineDash([6 / scale, 4 / scale]);
      context.beginPath();
      current.points.forEach((point, index) => {
        if (index === 0) context.moveTo(point.x, point.y);
        else context.lineTo(point.x, point.y);
      });
      context.stroke();
      context.setLineDash([]);
    } else if (current?.kind === "move") {
      context.save();
      context.translate(current.offset.x, current.offset.y);
      paintStrokes(context, strokes.filter((stroke) => liveSelection.has(stroke.id)), null, -Infinity, Infinity);
      context.restore();
      selectionBox(context, current.bounds, current.offset);
    }
    if (current?.kind !== "move" && current?.kind !== "lasso" && liveSelection.size > 0) {
      const bounds = drawingStrokesBounds(strokes.filter((stroke) => liveSelection.has(stroke.id)));
      if (bounds) selectionBox(context, bounds, { x: 0, y: 0 });
    }
  }

  function requestDraw(base: boolean): void {
    if (base) baseDirty = true;
    if (frame || closed) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      if (baseDirty) {
        baseDirty = false;
        drawBase();
      }
      drawLive();
    });
  }

  // Pointer input.

  function logicalPoint(event: PointerEvent): DrawingPoint {
    const rect = scroller?.getBoundingClientRect();
    const left = rect?.left ?? 0;
    const top = rect?.top ?? 0;
    return clampDrawingPoint({
      x: (event.clientX - left - pageLeft) / scale,
      y: (event.clientY - top + scrollTop) / scale,
    }, height);
  }

  function touchMidY(): number {
    let sum = 0;
    for (const touch of touches.values()) sum += touch.y;
    return touches.size > 0 ? sum / touches.size : 0;
  }

  function cancelGesture(): void {
    const hadBase = gesture?.kind === "erase" || gesture?.kind === "move";
    gesture = null;
    requestDraw(hadBase);
  }

  function selectedBounds(): DrawingBounds | null {
    return drawingStrokesBounds(strokes.filter((stroke) => liveSelection.has(stroke.id)));
  }

  function insideSelection(point: DrawingPoint): boolean {
    const bounds = selectedBounds();
    if (!bounds) return false;
    const pad = SELECTION_PADDING / scale;
    return point.x >= bounds.minX - pad && point.x <= bounds.maxX + pad
      && point.y >= bounds.minY - pad && point.y <= bounds.maxY + pad;
  }

  function handlePointerDown(event: PointerEvent): void {
    if (busy) return;
    if (event.pointerType === "touch") touches.set(event.pointerId, { x: event.clientX, y: event.clientY });
    if (touches.size >= 2) {
      // A second finger scrolls the page and drops the stroke the first one began.
      cancelGesture();
      gesture = { kind: "pan", startScroll: scroller?.scrollTop ?? 0, startMid: touchMidY() };
      return;
    }
    if (gesture || (event.pointerType === "mouse" && event.button !== 0)) return;
    event.preventDefault();
    liveCanvas?.setPointerCapture(event.pointerId);
    const point = logicalPoint(event);
    if (tool === "select") {
      if (liveSelection.size > 0 && insideSelection(point)) {
        const bounds = selectedBounds();
        if (bounds) gesture = { kind: "move", pointerId: event.pointerId, start: point, bounds, offset: { x: 0, y: 0 } };
      } else {
        selection = new Set();
        gesture = { kind: "lasso", pointerId: event.pointerId, points: [point], travel: 0 };
      }
    } else if (tool === "eraser") {
      gesture = {
        kind: "erase",
        pointerId: event.pointerId,
        last: point,
        erased: new Set(drawingStrokesTouched(strokes, point, point, ERASER_RADIUS / scale)),
      };
      requestDraw(true);
      return;
    } else {
      if (drawingPointCount(strokes) >= DRAWING_MAX_POINTS) {
        showNotice(t("quickNotes.drawing.full"));
        return;
      }
      gesture = {
        kind: "draw",
        pointerId: event.pointerId,
        brush: tool,
        style: { ...brushStyles[tool] },
        points: appendDrawingPoint([], point, 0),
      };
    }
    requestDraw(false);
  }

  function addSample(current: Gesture, event: PointerEvent): void {
    const point = logicalPoint(event);
    if (current.kind === "draw") {
      if (drawingPointCount(strokes) + current.points.length >= DRAWING_MAX_POINTS) return;
      current.points = appendDrawingPoint(current.points, point, SAMPLE_SPACING / scale);
    } else if (current.kind === "erase") {
      for (const id of drawingStrokesTouched(strokes, current.last, point, ERASER_RADIUS / scale)) current.erased.add(id);
      current.last = point;
    } else if (current.kind === "lasso") {
      const last = current.points.at(-1);
      if (last) current.travel += Math.hypot(point.x - last.x, point.y - last.y) * scale;
      current.points.push(point);
    } else if (current.kind === "move") {
      current.offset = clampDrawingMove(current.bounds, point.x - current.start.x, point.y - current.start.y);
    }
  }

  function handlePointerMove(event: PointerEvent): void {
    if (event.pointerType === "touch" && touches.has(event.pointerId)) {
      touches.set(event.pointerId, { x: event.clientX, y: event.clientY });
    }
    const current = gesture;
    if (!current) return;
    if (current.kind === "pan") {
      if (scroller && touches.size >= 2) scroller.scrollTop = current.startScroll - (touchMidY() - current.startMid);
      return;
    }
    if (current.pointerId !== event.pointerId) return;
    const samples = typeof event.getCoalescedEvents === "function" ? event.getCoalescedEvents() : [];
    for (const sample of samples.length > 0 ? samples : [event]) addSample(current, sample);
    requestDraw(current.kind === "erase");
  }

  function finishGesture(current: Gesture): void {
    if (current.kind === "draw") {
      const stroke: DrawingStroke = {
        id: `drawn-${strokeCounter += 1}`,
        brush: current.brush,
        color: current.style.color,
        size: current.style.size,
        points: current.points,
      };
      commit([...strokes, stroke]);
    } else if (current.kind === "erase") {
      if (current.erased.size > 0) commit(removeDrawingStrokes(strokes, current.erased));
    } else if (current.kind === "lasso") {
      const start = current.points[0];
      if (current.travel < TAP_SLOP && start) {
        const hit = drawingStrokeAt(strokes, start, TAP_RADIUS / scale);
        selection = new Set(hit ? [hit] : []);
      } else {
        selection = new Set(drawingStrokesInLasso(strokes, current.points));
      }
    } else if (current.kind === "move") {
      if (current.offset.x !== 0 || current.offset.y !== 0) {
        commit(moveDrawingStrokes(strokes, liveSelection, current.offset.x, current.offset.y));
      }
    }
  }

  function handlePointerEnd(event: PointerEvent, cancelled: boolean): void {
    touches.delete(event.pointerId);
    const current = gesture;
    if (!current) return;
    if (current.kind === "pan") {
      if (touches.size < 2) gesture = null;
      return;
    }
    if (current.pointerId !== event.pointerId) return;
    gesture = null;
    if (!cancelled || current.kind === "erase") finishGesture(current);
    requestDraw(true);
  }

  // Commands.

  function chooseTool(next: DrawingTool, trigger: HTMLElement): void {
    if (next === tool && next !== "select") {
      optionsTrigger = trigger;
      panel = panel === "options" ? null : "options";
      return;
    }
    panel = null;
    if (next !== "select") selection = new Set();
    tool = next;
  }

  function chooseSize(size: number): void {
    if (activeBrush) brushStyles[activeBrush].size = size;
  }

  function chooseColor(color: string): void {
    if (activeBrush) brushStyles[activeBrush].color = color;
  }

  function clearPage(): void {
    panel = null;
    if (strokes.length > 0) commit([]);
  }

  function deleteSelection(): void {
    if (liveSelection.size === 0 || gesture) return;
    commit(removeDrawingStrokes(strokes, liveSelection));
    selection = new Set();
  }

  function deleteDrawing(): void {
    panel = null;
    close({ kind: "deleted" });
  }

  function close(result: DrawingEditorResult): void {
    if (closed) return;
    closed = true;
    onDone(result);
  }

  async function exportDrawing(saved: Drawing): Promise<Uint8Array> {
    const exportScale = drawingExportScale(saved.height);
    const canvas = document.createElement("canvas");
    canvas.width = Math.max(1, Math.round(DRAWING_WIDTH * exportScale));
    canvas.height = Math.max(1, Math.round(saved.height * exportScale));
    const context = canvas.getContext("2d");
    if (!context) throw new Error("A canvas could not be created for the drawing.");
    context.fillStyle = PAGE_COLOR;
    context.fillRect(0, 0, canvas.width, canvas.height);
    context.setTransform(canvas.width / DRAWING_WIDTH, 0, 0, canvas.height / saved.height, 0, 0);
    paintStrokes(context, saved.strokes, null, -Infinity, Infinity);
    const blob = await new Promise<Blob>((resolve, reject) => {
      canvas.toBlob((result) => {
        if (result) resolve(result);
        else reject(new Error("The drawing could not be encoded as PNG."));
      }, "image/png");
    });
    return encodeDrawingPng(new Uint8Array(await blob.arrayBuffer()), saved);
  }

  /** Saves the drawing and closes, or keeps the editor open with the failure and a retry. */
  async function finish(): Promise<void> {
    if (closed || busy || gesture) return;
    panel = null;
    if (strokes === initialStrokes) {
      close({ kind: "unchanged" });
      return;
    }
    if (strokes.length === 0) {
      close({ kind: "empty" });
      return;
    }
    const saved: Drawing = { height: drawingSavedHeight(strokes, height), strokes };
    save = { kind: "saving" };
    try {
      const bytes = await exportDrawing(saved);
      if (bytes.byteLength > QUICK_NOTE_IMAGE_MAX_BYTES) {
        save = { kind: "failed", message: t("quickNotes.drawing.tooLarge") };
        return;
      }
      const image = await importQuickNoteImage(bytes);
      save = { kind: "idle" };
      close({ kind: "saved", image, drawing: saved });
    } catch (error: unknown) {
      console.error("Quick note drawing could not be saved", error);
      const tooLarge = error instanceof QuickNoteImageError && error.code === "too_large";
      save = { kind: "failed", message: t(tooLarge ? "quickNotes.drawing.tooLarge" : "quickNotes.drawing.saveFailed") };
    }
  }

  /** Back and Escape close the innermost layer: an open panel, then the selection, then the editor itself. */
  function goBack(): void {
    if (panel) {
      panel = null;
      return;
    }
    if (liveSelection.size > 0) {
      selection = new Set();
      return;
    }
    void finish();
  }

  function handleKeydown(event: KeyboardEvent): void {
    if (event.isComposing || closed) return;
    const action = quickNoteHistoryShortcutAction(event);
    if (event.key === "Escape") goBack();
    else if (action) step(action);
    else if ((event.key === "Delete" || event.key === "Backspace") && liveSelection.size > 0) deleteSelection();
    else return;
    event.preventDefault();
    event.stopPropagation();
  }

  function handleOutsidePointer(event: PointerEvent): void {
    if (!panel || !(event.target instanceof Node)) return;
    if (panelElement?.contains(event.target)) return;
    const trigger = panel === "more" ? moreButton : optionsTrigger;
    if (trigger?.contains(event.target)) return;
    panel = null;
    // A press on the page only closes the panel, so it does not also leave a mark.
    if (scroller?.contains(event.target)) {
      event.preventDefault();
      event.stopPropagation();
    }
  }

  onMount(() => {
    const returnFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const returnContainer = returnFocus?.closest<HTMLElement>("[role='dialog']") ?? null;
    const deactivateMobileBack = mobileBackStack.activate({ handle: goBack });
    window.addEventListener("keydown", handleKeydown, true);
    document.addEventListener("pointerdown", handleOutsidePointer, true);
    const observer = new ResizeObserver(() => {
      if (scroller) stageSize = { width: scroller.clientWidth, height: scroller.clientHeight };
    });
    if (scroller) {
      stageSize = { width: scroller.clientWidth, height: scroller.clientHeight };
      observer.observe(scroller);
    }
    void tick().then(() => root?.focus());
    return () => {
      closed = true;
      if (frame) cancelAnimationFrame(frame);
      if (noticeTimer) clearTimeout(noticeTimer);
      observer.disconnect();
      deactivateMobileBack();
      window.removeEventListener("keydown", handleKeydown, true);
      document.removeEventListener("pointerdown", handleOutsidePointer, true);
      // The editor stays covered until this one is gone, so focus returns once both have updated.
      queueMicrotask(() => {
        if (returnFocus?.isConnected) returnFocus.focus({ preventScroll: true });
        else returnContainer?.focus({ preventScroll: true });
      });
    };
  });

  const controlClass = "flex size-8 shrink-0 items-center justify-center rounded-floating-item text-muted-foreground transition-colors hover:bg-accent hover:text-accent-foreground focus-visible:outline-2 focus-visible:outline-ring disabled:opacity-40 disabled:hover:bg-transparent disabled:hover:text-muted-foreground pointer-coarse:size-11";
  const toolClass = "relative flex size-10 shrink-0 items-center justify-center rounded-floating-item text-muted-foreground transition-colors hover:bg-accent hover:text-accent-foreground focus-visible:outline-2 focus-visible:outline-ring pointer-coarse:size-11";
</script>

{#snippet toolIcon(value: DrawingTool)}
  {#if value === "select"}
    <LassoSelect class="size-5" strokeWidth={1.5} aria-hidden="true" />
  {:else if value === "eraser"}
    <Eraser class="size-5" strokeWidth={1.5} aria-hidden="true" />
  {:else if value === "pen"}
    <Pen class="size-5" strokeWidth={1.5} aria-hidden="true" />
  {:else if value === "marker"}
    <Brush class="size-5" strokeWidth={1.5} aria-hidden="true" />
  {:else}
    <Highlighter class="size-5" strokeWidth={1.5} aria-hidden="true" />
  {/if}
{/snippet}

<div
  use:portal
  bind:this={root}
  class="quick-note-drawing-editor fixed inset-0 z-90 flex flex-col bg-background text-foreground outline-none"
  role="dialog"
  aria-modal="true"
  aria-label={t("quickNotes.drawing.title")}
  tabindex="-1"
  data-app-shortcuts="ignore"
>
  <div class="relative flex h-12 shrink-0 items-center gap-1 px-2">
    <button class={controlClass} type="button" aria-label={t("quickNotes.drawing.done")} title={t("quickNotes.drawing.done")} disabled={busy} onclick={() => { void finish(); }}>
      <ArrowLeft class="size-5" strokeWidth={1.5} />
    </button>
    <div class="min-w-0 flex-1"></div>
    {#if liveSelection.size > 0}
      <button class={controlClass} type="button" aria-label={t("quickNotes.drawing.deleteSelection")} title={t("quickNotes.drawing.deleteSelection")} disabled={busy} onclick={deleteSelection}>
        <Trash2 class="size-5" strokeWidth={1.5} />
      </button>
    {/if}
    <button class={controlClass} type="button" aria-label={t("quickNotes.drawing.undo")} title={t("quickNotes.drawing.undo")} disabled={!canUndo || busy} onclick={() => step("undo")}>
      <Undo2 class="size-5" strokeWidth={1.5} />
    </button>
    <button class={controlClass} type="button" aria-label={t("quickNotes.drawing.redo")} title={t("quickNotes.drawing.redo")} disabled={!canRedo || busy} onclick={() => step("redo")}>
      <Redo2 class="size-5" strokeWidth={1.5} />
    </button>
    <button
      bind:this={moreButton}
      class={controlClass}
      type="button"
      aria-label={t("quickNotes.drawing.more")}
      title={t("quickNotes.drawing.more")}
      aria-haspopup="menu"
      aria-expanded={panel === "more"}
      disabled={busy}
      onclick={() => { panel = panel === "more" ? null : "more"; }}
    >
      <EllipsisVertical class="size-5" strokeWidth={1.5} />
    </button>
    {#if panel === "more"}
      <div bind:this={panelElement} class="surface-floating surface-floating-body absolute top-full right-2 z-10 flex w-floating-sm flex-col" role="menu" aria-label={t("quickNotes.drawing.more")}>
        <button type="button" role="menuitem" class="menu-item menu-item-destructive" onclick={deleteDrawing}>
          <Trash2 strokeWidth={1.5} aria-hidden="true" />
          <span class="min-w-0 flex-1 truncate">{t("quickNotes.drawing.delete")}</span>
        </button>
      </div>
    {/if}
  </div>

  <div class="relative min-h-0 flex-1" role="region" aria-label={t("quickNotes.drawing.canvas")}>
    <div
      bind:this={scroller}
      class="absolute inset-0 overflow-x-hidden overflow-y-auto bg-muted"
      onscroll={() => { scrollTop = scroller?.scrollTop ?? 0; }}
    >
      <div class="relative" style:height="{Math.max(height * scale, stageSize.height)}px">
        <div class="sticky top-0 w-full" style:height="{stageSize.height}px">
          <canvas bind:this={baseCanvas} class="absolute inset-0 size-full" aria-hidden="true"></canvas>
          <canvas
            bind:this={liveCanvas}
            class="quick-note-drawing-live absolute inset-0 size-full"
            class:cursor-crosshair={tool !== "select"}
            onpointerdown={handlePointerDown}
            onpointermove={handlePointerMove}
            onpointerup={(event) => handlePointerEnd(event, false)}
            onpointercancel={(event) => handlePointerEnd(event, true)}
            oncontextmenu={(event) => event.preventDefault()}
          ></canvas>
        </div>
      </div>
    </div>
    <div class="pointer-events-none absolute inset-x-0 bottom-3 flex justify-center px-4" role="status" aria-live="polite">
      {#if busy}
        <span class="surface-floating flex items-center gap-2 px-3 py-1.5">
          <LoaderCircle class="size-4 animate-spin" strokeWidth={1.5} aria-hidden="true" />
          {t("quickNotes.drawing.saving")}
        </span>
      {:else if save.kind === "failed"}
        <span class="surface-floating pointer-events-auto flex flex-wrap items-center gap-2 px-3 py-1.5">
          <span>{save.message}</span>
          <button class="rounded-floating-item px-2 py-1 font-medium text-primary hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring" type="button" onclick={() => { void finish(); }}>{t("common.retry")}</button>
          <button class="rounded-floating-item px-2 py-1 text-muted-foreground hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring" type="button" onclick={() => close({ kind: "unchanged" })}>{t("quickNotes.drawing.discard")}</button>
        </span>
      {:else if notice}
        <span class="surface-floating px-3 py-1.5">{notice}</span>
      {/if}
    </div>
  </div>

  <div class="relative flex shrink-0 justify-center px-2 py-1.5">
    {#if panel === "options"}
      <div
        bind:this={panelElement}
        class="surface-floating surface-floating-body absolute bottom-full left-1/2 z-10 mb-1 flex max-w-[calc(100vw-1rem)] -translate-x-1/2 flex-col gap-2"
        role="group"
        aria-label={t("quickNotes.drawing.options", toolLabel(tool))}
      >
        {#if activeBrush}
          {@const style = brushStyles[activeBrush]}
          <div class="flex items-center justify-center gap-1" role="group" aria-label={t("quickNotes.drawing.sizes")}>
            {#each DRAWING_BRUSH_SIZES[activeBrush] as size, index (size)}
              <button
                class="flex size-9 items-center justify-center rounded-floating-item hover:bg-accent focus-visible:outline-2 focus-visible:outline-ring"
                class:bg-accent={style.size === size}
                type="button"
                aria-label={t("quickNotes.drawing.size", index + 1)}
                aria-pressed={style.size === size}
                onclick={() => chooseSize(size)}
              >
                <span class="block rounded-full bg-foreground" style:width="{4 + index * 4}px" style:height="{4 + index * 4}px"></span>
              </button>
            {/each}
          </div>
          <div class="grid grid-cols-7 gap-1" role="group" aria-label={t("quickNotes.drawing.colors")}>
            {#each DRAWING_COLORS as color, index (color)}
              <button
                class="flex size-8 items-center justify-center rounded-full border border-border focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring pointer-coarse:size-9"
                style:background-color={color}
                type="button"
                aria-label={t("quickNotes.drawing.color", index + 1)}
                aria-pressed={style.color === color}
                onclick={() => chooseColor(color)}
              >
                {#if style.color === color}
                  <Check class="size-4 text-white" strokeWidth={2.5} aria-hidden="true" />
                {/if}
              </button>
            {/each}
          </div>
        {:else if tool === "eraser"}
          <button type="button" class="menu-item menu-item-destructive" disabled={strokes.length === 0} onclick={clearPage}>
            <Trash2 strokeWidth={1.5} aria-hidden="true" />
            <span class="min-w-0 flex-1 truncate">{t("quickNotes.drawing.clearPage")}</span>
          </button>
        {/if}
      </div>
    {/if}
    <div class="flex items-center gap-1" role="toolbar" aria-label={t("quickNotes.drawing.tools")}>
      {#each DRAWING_TOOLS as value (value)}
        {@const active = tool === value}
        <button
          class={toolClass}
          class:bg-accent={active}
          class:text-accent-foreground={active}
          type="button"
          aria-label={toolLabel(value)}
          title={toolLabel(value)}
          aria-pressed={active}
          aria-expanded={value !== "select" && active ? panel === "options" : undefined}
          disabled={busy}
          onclick={(event) => chooseTool(value, event.currentTarget)}
        >
          {@render toolIcon(value)}
          {#if active}
            <span
              class="absolute inset-x-2.5 bottom-1 h-0.5 rounded-full bg-foreground"
              style:background-color={isDrawingBrush(value) ? brushStyles[value].color : undefined}
              aria-hidden="true"
            ></span>
          {/if}
        </button>
      {/each}
    </div>
  </div>
</div>

<style>
  .quick-note-drawing-editor {
    padding: var(--safe-area-top, 0px) var(--safe-area-right, 0px) var(--safe-area-bottom, 0px) var(--safe-area-left, 0px);
  }

  .quick-note-drawing-live {
    touch-action: none;
    mix-blend-mode: multiply;
  }
</style>
