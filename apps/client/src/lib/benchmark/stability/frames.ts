/**
 * Pure parts of the stability probe: what changed on a surface between the first frame it is
 * shown in and the frames after it. Frames are counted by animation frame index and never by wall
 * time, so a slow machine draws fewer frames per second but reports the same counts.
 */

/** Animation frames sampled after the first one a surface is shown in. */
export const PROBED_FRAMES = 60;

/** Difference in CSS pixels below which an edge counts as still, so subpixel rounding is ignored. */
export const STILL_TOLERANCE_PX = 0.5;

/** Most distinct descriptors kept per list, so a busy surface stays inside the report limit. */
export const MAX_DESCRIPTORS = 40;

/** One visible element in one frame. */
export interface ElementBox {
  descriptor: string;
  x: number;
  y: number;
  width: number;
  height: number;
}

/** Visible elements of one frame by an id that stays with the element while it exists. */
export type FrameBoxes = ReadonlyMap<number, ElementBox>;

/** Elements sharing a descriptor, and how many of them there are. */
export interface DescriptorCount {
  descriptor: string;
  count: number;
}

/** What one surface did after its first frame. */
export interface StabilityResult {
  elementsInFirstFrame: number;
  /** A drop says content now comes after the probed frames, which no other count would show. */
  elementsInLastFrame: number;
  /** Elements visible in a later frame that were not visible in the first one. */
  appeared: number;
  /** Elements whose box changed from the first frame they were visible in. */
  movedOrResized: number;
  /** Elements of the first frame that were gone in a later one. */
  disappeared: number;
  /** Last frame index that differs from the frame before it; 0 when nothing changed. */
  settledFrame: number;
  /** False when the last probed frame still differed from the one before it. */
  settled: boolean;
  appearedElements: DescriptorCount[];
  movedElements: DescriptorCount[];
  disappearedElements: DescriptorCount[];
}

function sameBox(left: ElementBox, right: ElementBox): boolean {
  return Math.abs(left.x - right.x) <= STILL_TOLERANCE_PX
    && Math.abs(left.y - right.y) <= STILL_TOLERANCE_PX
    && Math.abs(left.width - right.width) <= STILL_TOLERANCE_PX
    && Math.abs(left.height - right.height) <= STILL_TOLERANCE_PX;
}

function framesDiffer(previous: FrameBoxes, current: FrameBoxes): boolean {
  if (previous.size !== current.size) return true;
  for (const [id, box] of current) {
    const before = previous.get(id);
    if (before === undefined || !sameBox(before, box)) return true;
  }
  return false;
}

/**
 * Groups descriptors, largest group first and then by name, so two reports of the same behavior
 * are equal text.
 */
export function countDescriptors(descriptors: Iterable<string>): DescriptorCount[] {
  const counts = new Map<string, number>();
  for (const descriptor of descriptors) counts.set(descriptor, (counts.get(descriptor) ?? 0) + 1);
  return [...counts]
    .map(([descriptor, count]) => ({ descriptor, count }))
    .sort((a, b) => b.count - a.count || (a.descriptor < b.descriptor ? -1 : 1))
    .slice(0, MAX_DESCRIPTORS);
}

/** Folds frames in order into a {@link StabilityResult}, holding only the previous frame. */
export class StabilityTracker {
  readonly #firstFrame = new Map<number, string>();
  readonly #firstSeen = new Map<number, ElementBox>();
  readonly #appeared = new Map<number, string>();
  readonly #moved = new Map<number, string>();
  readonly #disappeared = new Map<number, string>();
  #previous: FrameBoxes | null = null;
  #frame = -1;
  #settledFrame = 0;

  /** Adds the next frame; the first call is frame 0, the first one the surface is shown in. */
  add(boxes: FrameBoxes): void {
    this.#frame++;
    const previous = this.#previous;
    this.#previous = boxes;
    if (previous === null) {
      for (const [id, box] of boxes) {
        this.#firstFrame.set(id, box.descriptor);
        this.#firstSeen.set(id, box);
      }
      return;
    }
    if (framesDiffer(previous, boxes)) this.#settledFrame = this.#frame;
    for (const [id, box] of boxes) {
      const seen = this.#firstSeen.get(id);
      if (seen === undefined) {
        this.#firstSeen.set(id, box);
        this.#appeared.set(id, box.descriptor);
      } else if (!sameBox(seen, box)) {
        this.#moved.set(id, seen.descriptor);
      }
    }
    for (const [id, descriptor] of this.#firstFrame) {
      if (!boxes.has(id)) this.#disappeared.set(id, descriptor);
    }
  }

  /** Last frame index that differs from the frame before it; 0 when nothing changed. */
  get lastChangedFrame(): number {
    return this.#settledFrame;
  }

  /**
   * The counts over every added frame.
   *
   * @throws Error when no frame after the first was added, since nothing was compared then.
   */
  result(): StabilityResult {
    if (this.#frame < 1) throw new Error("the stability probe compared no frames");
    return {
      elementsInFirstFrame: this.#firstFrame.size,
      elementsInLastFrame: this.#previous?.size ?? 0,
      appeared: this.#appeared.size,
      movedOrResized: this.#moved.size,
      disappeared: this.#disappeared.size,
      settledFrame: this.#settledFrame,
      settled: this.#settledFrame < this.#frame,
      appearedElements: countDescriptors(this.#appeared.values()),
      movedElements: countDescriptors(this.#moved.values()),
      disappearedElements: countDescriptors(this.#disappeared.values()),
    };
  }
}
