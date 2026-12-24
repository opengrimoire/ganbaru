<script lang="ts">
  import { onMount, tick } from "svelte";
  import { portal } from "$lib/utils/portal";
  import { calculateTooltipPosition, type TooltipPlacement } from "./tooltip";

  /**
   * Tooltip that a tap shows on touch layouts, where nothing hovers. It sits over its anchor like the desktop tooltip
   * and closes on the next press anywhere, a scroll, or after a few seconds.
   */
  let {
    anchor,
    text,
    visibleMs = 3000,
    onClose,
  }: {
    anchor: HTMLElement;
    text: string;
    /** How long the tooltip stays when nothing else closes it. The default is enough to read a project and group name. */
    visibleMs?: number;
    onClose: () => void;
  } = $props();

  let tooltipEl: HTMLDivElement | undefined = $state();
  let style = $state("");
  let placement = $state<TooltipPlacement>("top");
  let ready = $state(false);

  async function position(): Promise<void> {
    await tick();
    if (!tooltipEl) return;
    const result = calculateTooltipPosition(
      anchor.getBoundingClientRect(),
      tooltipEl.getBoundingClientRect(),
      { width: window.innerWidth, height: window.innerHeight },
    );
    placement = result.placement;
    style = `left: ${result.left}px; top: ${result.top}px; --tap-tooltip-arrow-left: ${result.arrowLeft}px;`;
    ready = true;
  }

  onMount(() => {
    void position();
    const timer = window.setTimeout(onClose, visibleMs);
    // A later press closes it; the press that opened it has already passed.
    const close = () => onClose();
    document.addEventListener("pointerdown", close, true);
    window.addEventListener("scroll", close, true);
    window.addEventListener("resize", close);
    return () => {
      window.clearTimeout(timer);
      document.removeEventListener("pointerdown", close, true);
      window.removeEventListener("scroll", close, true);
      window.removeEventListener("resize", close);
    };
  });
</script>

<div
  use:portal
  bind:this={tooltipEl}
  class="tap-tooltip"
  class:ready
  data-placement={placement}
  role="tooltip"
  {style}
>
  {text}
</div>

<style>
  .tap-tooltip {
    position: fixed;
    z-index: 2147483000;
    max-width: min(18rem, calc(100vw - 16px));
    padding: 0.42rem 0.65rem;
    border-radius: 0.5rem;
    border: 1px solid var(--border);
    background: var(--popover);
    color: var(--popover-foreground);
    box-shadow: 0 8px 28px rgba(0, 0, 0, 0.22);
    font-size: calc(0.8rem * var(--type-scale));
    font-weight: 500;
    line-height: 1.3;
    overflow-wrap: anywhere;
    pointer-events: none;
    opacity: 0;
  }

  .tap-tooltip.ready {
    opacity: 1;
  }

  .tap-tooltip::after {
    position: absolute;
    left: var(--tap-tooltip-arrow-left, 50%);
    width: 10px;
    height: 10px;
    border-radius: 1px;
    background: inherit;
    content: "";
    transform: translateX(-50%) rotate(45deg);
  }

  .tap-tooltip[data-placement="top"]::after {
    bottom: -4px;
  }

  .tap-tooltip[data-placement="bottom"]::after {
    top: -4px;
  }
</style>
