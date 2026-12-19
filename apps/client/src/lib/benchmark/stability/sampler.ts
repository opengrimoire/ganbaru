/**
 * Reads the boxes of every visible element once per drawn frame, after layout and before paint.
 * Finite animations are moved to their end first, so a designed transition is not counted as
 * content that moves or appears late.
 */
import { PROBED_FRAMES, StabilityTracker, type ElementBox, type FrameBoxes, type StabilityResult } from "./frames";

/** Frames in a row without a change before a surface counts as still between two probes. */
const STILL_FRAMES = 20;

/** Most frames waited for stillness before probing anyway; the report says which surfaces did. */
const MAX_STILL_WAIT_FRAMES = 900;

/** Most frames from the trigger to the first one that shows the surface. */
const MAX_FRAMES_TO_SHOW = 900;

const DESCRIPTOR_CLASSES = 3;

interface Clip {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

const NO_AREA: Clip = { left: 0, top: 0, right: 0, bottom: 0 };

const ids = new WeakMap<Node, number>();
let nextId = 1;

function idOf(node: Node): number {
  const known = ids.get(node);
  if (known !== undefined) return known;
  const id = nextId++;
  ids.set(node, id);
  return id;
}

function descriptorOf(element: Element): string {
  const role = element.getAttribute("role");
  const classes = [...element.classList].slice(0, DESCRIPTOR_CLASSES).map((name) => `.${name}`).join("");
  return `${element.localName}${role === null ? "" : `[${role}]`}${classes}`;
}

function intersect(rect: Clip, clip: Clip): Clip {
  return {
    left: Math.max(rect.left, clip.left),
    top: Math.max(rect.top, clip.top),
    right: Math.min(rect.right, clip.right),
    bottom: Math.min(rect.bottom, clip.bottom),
  };
}

function boxOf(descriptor: string, rect: Clip): ElementBox | null {
  const width = rect.right - rect.left;
  const height = rect.bottom - rect.top;
  return width > 0 && height > 0 ? { descriptor, x: rect.left, y: rect.top, width, height } : null;
}

/** Ends finite animations and holds endless ones at their start, so boxes do not depend on time. */
function holdAnimations(): void {
  for (const animation of document.getAnimations()) {
    const end = animation.effect?.getComputedTiming().endTime;
    if (typeof end === "number" && Number.isFinite(end)) {
      animation.finish();
    } else {
      animation.pause();
      animation.currentTime = 0;
    }
  }
}

/** Collects the visible boxes of one subtree. */
class BoxReader {
  readonly boxes = new Map<number, ElementBox>();
  readonly #range = document.createRange();

  /**
   * @param clip Area that overflow of the elements containing `element` leaves visible.
   * @param positionedClip The same for absolutely positioned elements, which only positioned ancestors clip.
   */
  read(element: Element, clip: Clip, positionedClip: Clip): void {
    const style = getComputedStyle(element);
    if (style.display === "none" || style.opacity === "0") return;
    const position = style.position;
    const viewport: Clip = { left: 0, top: 0, right: innerWidth, bottom: innerHeight };
    const own = position === "fixed" ? viewport : position === "absolute" ? positionedClip : clip;
    const shown = style.visibility === "visible" && !(element instanceof HTMLImageElement && !element.complete);
    const contents = style.display === "contents";
    let inner = own;
    if (!contents) {
      const rect = element.getBoundingClientRect();
      const visible = intersect(rect, own);
      if (shown) this.#add(element, () => descriptorOf(element), visible);
      if (style.overflowX !== "visible" || style.overflowY !== "visible") {
        inner = {
          left: style.overflowX === "visible" ? own.left : visible.left,
          right: style.overflowX === "visible" ? own.right : visible.right,
          top: style.overflowY === "visible" ? own.top : visible.top,
          bottom: style.overflowY === "visible" ? own.bottom : visible.bottom,
        };
        if (inner.right <= inner.left || inner.bottom <= inner.top) inner = NO_AREA;
      }
    }
    // An icon is one picture to a reader, so its paths are not counted one by one.
    if (element instanceof SVGElement) return;
    const containsAbsolute = position !== "static" || style.transform !== "none";
    const innerPositioned = containsAbsolute ? inner : positionedClip;
    for (const child of element.childNodes) {
      if (child instanceof Element) this.read(child, inner, innerPositioned);
      else if (shown && child instanceof Text && child.data.trim() !== "") {
        this.#range.selectNodeContents(child);
        this.#add(child, () => `text in ${descriptorOf(element)}`, intersect(this.#range.getBoundingClientRect(), inner));
      }
    }
  }

  #add(node: Node, descriptor: () => string, rect: Clip): void {
    const box = boxOf("", rect);
    if (box === null) return;
    box.descriptor = descriptor();
    this.boxes.set(idOf(node), box);
  }
}

/** Visible boxes below the first element matching `scope`; empty while there is none. */
function readBoxes(scope: string): FrameBoxes {
  holdAnimations();
  const reader = new BoxReader();
  const root = document.querySelector(scope);
  const viewport: Clip = { left: 0, top: 0, right: innerWidth, bottom: innerHeight };
  if (root !== null) reader.read(root, viewport, viewport);
  return reader.boxes;
}

/** Resolves with what `read` returns in the next frame, after that frame's layout. */
function inNextFrame<T>(read: () => T): Promise<T> {
  return new Promise((resolve, reject) => {
    requestAnimationFrame(() => {
      // A new observer always reports once, after layout and after the app's own observers.
      const observer = new ResizeObserver(() => {
        observer.disconnect();
        try {
          resolve(read());
        } catch (error) {
          reject(error instanceof Error ? error : new Error(String(error)));
        }
      });
      observer.observe(document.documentElement);
    });
  });
}

/**
 * Waits until `scope` stops changing.
 *
 * @returns Whether it did before the wait ran out.
 */
export async function waitForStillness(scope: string): Promise<boolean> {
  const tracker = new StabilityTracker();
  for (let frame = 0; frame < MAX_STILL_WAIT_FRAMES; frame++) {
    tracker.add(await inNextFrame(() => readBoxes(scope)));
    if (frame >= STILL_FRAMES && frame - tracker.lastChangedFrame >= STILL_FRAMES) return true;
  }
  return false;
}

/** What one surface did from the trigger that opened it on. */
export interface ProbeMeasurement extends StabilityResult {
  /** Frames drawn after the trigger before the one that first shows the surface. */
  framesToShow: number;
  /** Wall time of the probed frames, which says how fast this machine drew and is not compared. */
  probedMs: number;
}

/** How a probe tells what was there before the trigger. */
export interface ProbeOptions {
  /**
   * Reads the boxes before the trigger at once instead of in the next frame. The launch needs it:
   * the main window is hidden until the shell is mounted, so its first frame already shows the shell.
   */
  readBeforeNow?: boolean;
}

/**
 * Opens a surface and compares the frames after the first one that shows something new in `scope`.
 *
 * @param scope Selector of the element the surface draws in.
 * @param open Opens the surface the way an input does.
 * @param options How what was there before the trigger is read.
 * @throws Error when nothing new was drawn.
 */
export async function probeSurface(
  scope: string,
  open: () => void,
  { readBeforeNow = false }: ProbeOptions = {},
): Promise<ProbeMeasurement> {
  const readIds = () => new Set(readBoxes(scope).keys());
  const before = readBeforeNow ? readIds() : await inNextFrame(readIds);
  await new Promise((resolve) => setTimeout(resolve, 0));
  open();
  for (let frame = 0; frame < MAX_FRAMES_TO_SHOW; frame++) {
    const boxes = await inNextFrame(() => readBoxes(scope));
    if (![...boxes.keys()].some((id) => !before.has(id))) continue;
    const startedAt = performance.now();
    const tracker = new StabilityTracker();
    tracker.add(boxes);
    for (let probed = 0; probed < PROBED_FRAMES; probed++) {
      tracker.add(await inNextFrame(() => readBoxes(scope)));
    }
    return { ...tracker.result(), framesToShow: frame, probedMs: Math.round(performance.now() - startedAt) };
  }
  throw new Error(`nothing new was drawn in ${scope}`);
}
