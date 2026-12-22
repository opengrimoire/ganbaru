<!--
  @component
  A modal bottom sheet for phone surfaces: it rests on the bottom edge above the system navigation and the keyboard,
  grows with its content up to most of the screen, and scrolls inside. The backdrop, Android Back, Escape, and pulling it down from anywhere on its surface close it.
  Pickers and menus opened from inside stack above it.
  With `draggable`, it instead fills most of the screen and rests at a peek or at full height, following drags on its
  grabber and content; the content marks its scroller with `data-sheet-scroll` so the sheet sizes itself to it.
-->
<script lang="ts">
  import { onMount, setContext, tick, type Snippet } from "svelte";
  import { activateIsolatingKeyboardLayer, activateModalFocus } from "$lib/modal-focus";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { createBackdropPress } from "$lib/utils/backdrop-press";
  import { holdStepHeight } from "$lib/utils/step-height.svelte";
  import { portal } from "$lib/utils/portal";
  import { DismissibleSheetController, DraggableSheetController } from "$lib/mobile/draggable-sheet.svelte";
  import { getViewport } from "$lib/stores/viewport.svelte";
  import type { TransitionConfig } from "svelte/transition";
  import { cubicIn, linear, quintOut } from "svelte/easing";
  import { getSheetSurface, sheetSurfaceStyle } from "./sheet-surface";

  let {
    label,
    onClose,
    onBack,
    children,
    rootAttributes = {},
    onEscape,
    onKeydown,
    draggable = false,
    root = "body",
  }: {
    /** Accessible name of the sheet. */
    label: string;
    onClose: () => void;
    /** Takes Android Back and Escape instead of closing, such as to return from a nested step of the sheet to its first one. */
    onBack?: () => void;
    children: Snippet;
    /** Data attributes for the sheet element, such as the `data-floating-root` a menu inside portals into. */
    rootAttributes?: Record<`data-${string}`, string | boolean>;
    /** Takes Escape first, for example to close a menu inside the sheet; returns whether it did. */
    onEscape?: () => boolean;
    /** Sees every other key first, for example to move focus inside an open menu. */
    onKeydown?: (event: KeyboardEvent) => void;
    /** Whether the sheet rests at a peek or full height and follows vertical drags, as the event panel sheet does. */
    draggable?: boolean;
    /** Where the sheet is drawn, for a host that covers the page with a layer of its own. */
    root?: HTMLElement | "body";
  } = $props();

  const mobileBackStack = getMobileBackStack();
  const backdropPress = createBackdropPress();
  // Nested menus inside the sheet close before the sheet on Back.
  setContext("ganbaru-mobile-nested-back", (handle: () => void) => mobileBackStack.activate({ handle }));
  let element = $state<HTMLDivElement>();
  const viewport = getViewport();
  const sheetDrag = new DraggableSheetController({
    sheet: () => (draggable ? element : undefined),
    // A mouse cannot drag the sheet, so it opens at full height there.
    startFull: () => !viewport.coarsePointer,
    onClose: () => onClose(),
  });

  const sheetDismiss = new DismissibleSheetController({
    sheet: () => (draggable ? undefined : element),
    onClose: () => onClose(),
  });

  const nested = $derived(onBack !== undefined);
  const stepHeight = holdStepHeight(() => (draggable ? undefined : element), () => nested);

  // A step change removes the row that was focused, so focus returns to the sheet instead of the page behind it.
  $effect(() => {
    void nested;
    if (stepHeight.held !== null && document.activeElement === document.body) element?.focus({ preventScroll: true });
  });

  /** Shortest exit of a sheet the finger already pulled most of the way down. */
  const MIN_PULLED_EXIT_MS = 90;
  let frame = $state<HTMLDivElement>();

  /**
   * Lets the finger that closed the sheet reach what lies below while the sheet is still drawn. Written to the element
   * because Svelte pauses the effects of a leaving component.
   */
  function releasePointer(): void {
    if (frame) frame.style.pointerEvents = "none";
  }

  const surface = getSheetSurface();
  const surfaceStyle = $derived.by(() => {
    const colors = surface?.();
    return colors ? sheetSurfaceStyle(colors) : undefined;
  });

  /** Whether the sheet animates: not under reduced motion, and not where the element cannot animate, such as tests. */
  function motionAllowed(node: Element): boolean {
    if (typeof node.animate !== "function") return false;
    return typeof window.matchMedia !== "function" || !window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  }

  /**
   * Slides the sheet up from below the screen edge and back down. A draggable sheet keeps its own resting motion.
   * The sheet travels its full height, so it never pops in partway.
   */
  function slide(node: Element, { duration, easing }: { duration: number; easing: (t: number) => number }): TransitionConfig {
    if (draggable || !motionAllowed(node)) return { duration: 0 };
    // A sheet pulled down and let go leaves from where the finger left it, at speed and only for the distance left.
    const from = sheetDismiss.offset;
    if (from > 0) {
      const height = node.getBoundingClientRect().height;
      const remaining = height > 0 ? Math.max(0, 1 - from / height) : 1;
      duration = Math.max(MIN_PULLED_EXIT_MS, Math.round(duration * remaining));
      easing = linear;
    }
    return { duration, easing, css: (_t, u) => `transform: translate3d(0, calc(${from * (1 - u)}px + ${u * 100}%), 0);` };
  }

  /** Fades the backdrop with the sheet, so the dimming eases in and out instead of flashing. */
  function fadeBackdrop(node: Element, { duration }: { duration: number }): TransitionConfig {
    if (!motionAllowed(node)) return { duration: 0 };
    return { duration, css: (t) => `opacity: ${t};` };
  }

  onMount(() => {
    const deactivateBack = mobileBackStack.activate({ handle: () => (onBack ?? onClose)() });
    const deactivateKeyboard = activateIsolatingKeyboardLayer((event) => {
      if (event.key !== "Escape") {
        onKeydown?.(event);
        return event.defaultPrevented;
      }
      event.preventDefault();
      if (!onEscape?.()) (onBack ?? onClose)();
      return true;
    });
    let deactivateFocus = (): void => undefined;
    void tick().then(() => {
      if (element) deactivateFocus = activateModalFocus(element, element);
    });
    return () => {
      deactivateBack();
      deactivateKeyboard();
      deactivateFocus();
    };
  });
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  bind:this={frame}
  use:portal={root}
  data-app-floating-surface
  class="bottom-sheet-frame fixed z-80 flex flex-col justify-end"
  onpointerdown={backdropPress.start}
  onclick={(event) => { if (backdropPress.isClick(event)) onClose(); }}
>
  <div
    class="bottom-sheet-backdrop absolute inset-0"
    in:fadeBackdrop|global={{ duration: 320 }}
    out:fadeBackdrop|global={{ duration: 220 }}
  ></div>
  <div
    bind:this={element}
    {...rootAttributes}
    class="bottom-sheet surface-floating relative z-10 flex min-h-0 flex-col overflow-hidden rounded-t-sheet rounded-b-none outline-none"
    class:bottom-sheet-draggable={draggable}
    class:bottom-sheet-settling={draggable ? sheetDrag.animated : !sheetDismiss.dragging}
    style={surfaceStyle}
    style:min-height={stepHeight.held !== null ? `min(${stepHeight.held}px, 100%)` : undefined}
    style:transform={draggable ? `translate3d(0, ${sheetDrag.offset}, 0)` : sheetDismiss.offset > 0 ? `translate3d(0, ${sheetDismiss.offset}px, 0)` : undefined}
    in:slide|global={{ duration: 320, easing: quintOut }}
    out:slide|global={{ duration: 220, easing: cubicIn }}
    onoutrostart={releasePointer}
    role="dialog"
    aria-modal="true"
    aria-label={label}
    tabindex="-1"
    onclick={(event) => event.stopPropagation()}
  >
    <!-- Pulling the sheet down from anywhere closes it, as on the Calendar event sheet; a draggable sheet shows a grabber. -->
    <div class="bottom-sheet-handle" aria-hidden="true">{#if draggable}<div class="bottom-sheet-grabber"></div>{/if}</div>
    {@render children()}
  </div>
</div>

<style>
  /* The visible viewport above the keyboard; the sheet rests on its bottom edge, clear of the system navigation. */
  .bottom-sheet-frame { left:var(--visual-viewport-offset-left); top:var(--visual-viewport-offset-top); width:var(--visual-viewport-width); height:var(--visual-viewport-height); padding:calc(var(--safe-area-top) + 2.5rem) var(--safe-area-right) 0 var(--safe-area-left); }
  /* A sheet leaves most of the screen readable, so it dims less than a centered dialog. Its own compositor layer keeps the dimming even: without one, Android WebView rounds the blend differently across the page and shows a band one shade lighter. */
  .bottom-sheet-backdrop { background-color:var(--sheet-backdrop); will-change:opacity; }
  /* The two solid shadows continue the sheet under a hiding keyboard, as keyboard-skirt does; the halfway one fills the gap below a sheet shorter than the keyboard. */
  /* A sheet spans the screen width, past the side margin of floating surfaces, and its rows take the note text size, a full touch height, and the note text side margin. */
  .bottom-sheet { max-width:none; max-height:100%; padding-bottom:var(--safe-area-bottom); border-inline:0; --panel-font-size:var(--paragraph-font-size); --panel-detail-font-size:calc(var(--paragraph-font-size) * 0.875); --panel-row-height:3rem; --menu-item-gap:0.875rem; font-size:var(--panel-font-size); box-shadow:var(--floating-shadow), 0 calc(var(--keyboard-skirt-height) / 2) 0 0 var(--popover), 0 var(--keyboard-skirt-height) 0 0 var(--popover); }
  .bottom-sheet :global(.surface-floating-body) { padding-inline:0.75rem; }
  .bottom-sheet :global(.menu-item) { gap:var(--menu-item-gap); }
  .bottom-sheet :global(.menu-item > svg) { width:1.25rem; height:1.25rem; }
  .bottom-sheet-settling { transition:transform 180ms ease-out; }
  .bottom-sheet-handle { flex:0 0 auto; display:flex; justify-content:center; padding-top:0.75rem; }
  .bottom-sheet-grabber { width:2.25rem; height:2px; border-radius:9999px; background:var(--foreground); opacity:0.5; }
  /* A draggable sheet fills the frame and moves down to show part of itself; what lies below the frame is off the screen or under the keyboard. */
  .bottom-sheet-draggable { height:100%; flex:0 0 auto; }
  .bottom-sheet-draggable .bottom-sheet-handle { padding-block:1rem 0.75rem; }
  .bottom-sheet-draggable.bottom-sheet-settling { transition:transform 280ms cubic-bezier(0.2, 0.8, 0.2, 1); }
  @media (prefers-reduced-motion: reduce) { .bottom-sheet-draggable.bottom-sheet-settling { transition-duration:0ms; } }
</style>
