import { untrack } from "svelte";

/** The height a panel keeps while its contents change from one step to another. */
export interface StepHeight {
  /** Tallest height shown since the first step change, in pixels, or `null` before any change. */
  readonly held: number | null;
}

/**
 * Keeps a panel from getting shorter when a nested step replaces its contents. The height is measured right before the
 * step changes and only grows from there, so a short step, a filtered list, or a loading state never moves the panel
 * under the finger. Apply `held` as a minimum height, capped by the space the panel may take.
 *
 * Call it while a component initializes, before its template renders the step.
 *
 * @param element The panel whose height is kept.
 * @param step Identifies the shown step; a different value means the contents are about to be replaced.
 */
export function holdStepHeight(element: () => HTMLElement | undefined, step: () => unknown): StepHeight {
  let held = $state<number | null>(null);
  let shown: unknown;
  let initialized = false;

  function keep(node: HTMLElement): void {
    held = Math.max(held ?? 0, node.offsetHeight);
  }

  $effect.pre(() => {
    const next = step();
    if (initialized && next !== shown) {
      untrack(() => {
        const node = element();
        if (node) keep(node);
      });
    }
    shown = next;
    initialized = true;
  });

  const holding = $derived(held !== null);
  $effect(() => {
    const node = element();
    if (!node) {
      // The panel closed, so the next opening starts at its own height.
      held = null;
      return;
    }
    if (!holding || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => keep(node));
    observer.observe(node);
    return () => observer.disconnect();
  });

  return {
    get held() {
      return held;
    },
  };
}
