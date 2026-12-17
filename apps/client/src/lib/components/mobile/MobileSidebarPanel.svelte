<script lang="ts">
  import { setContext, untrack, type Snippet } from "svelte";
  import Search from "@lucide/svelte/icons/search";
  import X from "@lucide/svelte/icons/x";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { isTextEntryElement } from "$lib/mobile/keyboard";
  import {
    SIDE_DRAWER_PAGE_SHADE,
    SIDE_DRAWER_SETTLE_EASING,
    SIDE_DRAWER_SETTLE_MS,
    SIDE_DRAWER_SIDEBAR_SHADE,
    sideDrawerClaimsDrag,
    sideDrawerDragOffset,
    sideDrawerProgress,
    sideDrawerReleaseVelocity,
    settleSideDrawer,
    type SideDrawerRest,
    type SideDrawerSample,
  } from "$lib/mobile/side-drawer";
  import { activateModalFocus } from "$lib/modal-focus";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { portal } from "$lib/utils/portal";
  import { prefersReducedMotion } from "$lib/utils/smooth-swap";
  import { TOUCH_LONG_PRESS_MS, TOUCH_SLOP_PX, touchHoldActive } from "$lib/utils/touch-hold";
  import { getWorkspacePaneShown } from "$lib/workspace-tabs/pane-shown";

  /**
   * A destination sidebar on the phone shell, kept mounted under the current view as a side drawer. A horizontal swipe
   * to the right anywhere on the view, or the sidebar button, pushes the top bar and the view aside to reveal it from the
   * top of the screen to the bottom bar while the sidebar brightens; a swipe to the left, a tap on the pushed view, or
   * Android Back closes it. The drawer follows the finger and settles by where and how fast it was released. Menus and
   * dialogs the sidebar opens belong in `children`, so Back closes them first.
   */
  let {
    open,
    title,
    searchLabel,
    clearSearchLabel,
    query = $bindable(""),
    onOpen,
    onClose,
    children,
  }: {
    /** Whether the drawer is open or opening. */
    open: boolean;
    /** Names the sidebar. */
    title: string;
    searchLabel: string;
    clearSearchLabel: string;
    /** The sidebar's search text. */
    query?: string;
    /** Asks the owner to open the drawer, after a swipe opened it. */
    onOpen: () => void;
    /** Asks the owner to close the drawer. */
    onClose: () => void;
    /** The explorer list, plus any menus and dialogs it opens. */
    children: Snippet;
  } = $props();

  const { t } = getLocalization();
  const iconStrokeWidth = 1.5;
  const mobileBackStack = getMobileBackStack();
  const paneShown = getWorkspacePaneShown();
  setContext(
    "ganbaru-mobile-nested-back",
    (handle: () => void) => mobileBackStack.activate({ handle }),
  );

  /** How the drawer moves: at a rest, under a finger, or easing toward a rest. */
  type DrawerMotion =
    | { kind: "closed" }
    | { kind: "open" }
    | { kind: "dragging"; originX: number; startOffset: number; offset: number; samples: SideDrawerSample[] }
    | { kind: "settling"; target: SideDrawerRest; timer: ReturnType<typeof setTimeout> | null };

  /** A touch that has not yet moved far enough to tell whether it is a drawer drag. */
  interface PendingTouch {
    startX: number;
    startY: number;
    startTime: number;
    target: Element | null;
    root: HTMLElement;
  }

  /** Release samples kept for velocity; older ones fall outside the velocity window anyway. */
  const MAX_SAMPLES = 8;
  /** Elements under a touch that keep horizontal drags: text entry and overlays a view opens over itself. */
  const INNER_CONTROL_SELECTOR =
    'input, textarea, select, [role="dialog"], [aria-modal="true"], .surface-floating, .surface-dialog';

  let anchor = $state<HTMLSpanElement | null>(null);
  let shade = $state<HTMLButtonElement | null>(null);
  let clip = $state<HTMLDivElement | null>(null);
  let panel = $state<HTMLDivElement | null>(null);
  let panelShade = $state<HTMLDivElement | null>(null);
  let layer = $state<HTMLDivElement | null>(null);
  let motionKind = $state<DrawerMotion["kind"]>("closed");
  let motion: DrawerMotion = { kind: "closed" };
  let pending: PendingTouch | null = null;
  /** The kept place the drawer belongs to. */
  let place = $state<HTMLElement | null>(null);
  /** The top bar and view column the drawer pushes aside. */
  let page = $state<HTMLElement | null>(null);

  function setMotion(next: DrawerMotion): void {
    if (motion.kind === "settling" && motion.timer !== null) clearTimeout(motion.timer);
    motion = next;
    motionKind = next.kind;
  }

  /** The drawer's rest, or the rest it is heading to. */
  function currentRest(): SideDrawerRest {
    if (motion.kind === "settling") return motion.target;
    if (motion.kind === "dragging") return motion.startOffset > 0 ? "open" : "closed";
    return motion.kind;
  }

  function drawerWidth(): number {
    return clip?.offsetWidth ?? 0;
  }

  /** How far the page sits pushed aside on screen right now, including partway through a settle. */
  function measuredOffset(): number {
    if (!page || !layer) return 0;
    const offset = page.getBoundingClientRect().left - layer.getBoundingClientRect().left;
    return Math.min(Math.max(offset, 0), drawerWidth());
  }

  /**
   * Write the drawer's position straight to the elements, so a drag never re-renders the views underneath. At rest the
   * sidebar carries no transform, so its fixed menus position against the screen, and a closed page carries none either.
   */
  function paint(offset: number, mode: "drag" | "settle" | "rest", duration = SIDE_DRAWER_SETTLE_MS): void {
    const width = drawerWidth();
    const progress = sideDrawerProgress(offset, width);
    const transition = mode === "settle"
      ? `transform ${duration}ms ${SIDE_DRAWER_SETTLE_EASING}, opacity ${duration}ms ${SIDE_DRAWER_SETTLE_EASING}`
      : "none";
    const resting = mode === "rest";
    for (const element of [page, shade, clip, panel, panelShade]) {
      if (element) element.style.transition = transition;
    }
    if (page) {
      page.style.transform = resting && offset === 0 ? "" : `translate3d(${offset}px, 0, 0)`;
      page.style.willChange = mode === "drag" ? "transform" : "";
    }
    if (shade) {
      shade.style.transform = `translate3d(${offset}px, 0, 0)`;
      shade.style.opacity = String(SIDE_DRAWER_PAGE_SHADE * progress);
    }
    if (clip) clip.style.transform = resting ? "" : `translate3d(${offset - width}px, 0, 0)`;
    if (panel) panel.style.transform = resting ? "" : `translate3d(${width - offset}px, 0, 0)`;
    if (panelShade) panelShade.style.opacity = String(SIDE_DRAWER_SIDEBAR_SHADE * (1 - progress));
  }

  function finish(rest: SideDrawerRest): void {
    setMotion({ kind: rest });
    paint(rest === "open" ? drawerWidth() : 0, "rest");
  }

  /**
   * Ease the drawer to `target` from `from`, the offset a finger released it at, or otherwise from where it is on screen.
   */
  function settleTo(target: SideDrawerRest, from?: number): void {
    if (from === undefined) {
      if (motion.kind === target) return;
      if (motion.kind === "settling" && motion.target === target) return;
      from = motion.kind === "closed" ? 0 : motion.kind === "open" ? drawerWidth() : measuredOffset();
    }
    const to = target === "open" ? drawerWidth() : 0;
    const duration = prefersReducedMotion() ? 0 : SIDE_DRAWER_SETTLE_MS;
    if (duration === 0 || from === to) {
      finish(target);
      return;
    }
    const settling: DrawerMotion & { kind: "settling" } = { kind: "settling", target, timer: null };
    setMotion(settling);
    paint(from, "drag");
    // Commit the start position before the transition so the browser eases from it.
    void clip?.offsetWidth;
    paint(to, "settle", duration);
    settling.timer = setTimeout(() => {
      if (motion === settling) finish(target);
    }, duration);
  }

  $effect(() => {
    place = anchor?.closest<HTMLElement>("[data-mobile-place]") ?? null;
    page = place?.closest<HTMLElement>("[data-mobile-drawer-page]") ?? null;
  });

  // Leaving the view closes its drawer at once, since the top bar it pushed aside now belongs to another view.
  $effect(() => {
    if (paneShown()) return;
    untrack(() => {
      if (motion.kind !== "closed") finish("closed");
      if (open) onClose();
    });
  });

  $effect(() => {
    const target: SideDrawerRest = open ? "open" : "closed";
    untrack(() => {
      if (motion.kind !== "dragging") settleTo(target);
    });
  });

  $effect(() => {
    if (!open) return;
    return mobileBackStack.activate({ handle: onClose });
  });

  $effect(() => {
    if (!open || !panel) return;
    return activateModalFocus(panel, panel);
  });

  $effect(() => {
    const element = page;
    if (!element) return;
    return () => {
      if (motion.kind === "closed") return;
      element.style.transform = "";
      element.style.transition = "";
      element.style.willChange = "";
    };
  });

  /** Return whether `element` scrolls on its own in the direction a finger moving `deltaX` would scroll it. */
  function scrollsHorizontallyToward(element: Element, deltaX: number): boolean {
    if (!(element instanceof HTMLElement)) return false;
    if (element.scrollWidth <= element.clientWidth + 1) return false;
    const { overflowX } = getComputedStyle(element);
    if (overflowX !== "auto" && overflowX !== "scroll") return false;
    return deltaX > 0
      ? element.scrollLeft > 0
      : element.scrollLeft + element.clientWidth < element.scrollWidth - 1;
  }

  /** Return whether `element` handles horizontal touch movement itself instead of letting the page pan. */
  function ownsHorizontalTouch(element: Element): boolean {
    const { touchAction } = getComputedStyle(element);
    return touchAction !== "" && touchAction !== "auto" && touchAction !== "manipulation" && !touchAction.includes("pan-x");
  }

  /**
   * Return whether something under the touch keeps a horizontal drag for itself: text entry, an overlay the view opened
   * over itself, a drag handle such as a column resize grip, a horizontal scroller with room to scroll, or a selection.
   */
  function innerControlKeepsDrag(touch: PendingTouch, deltaX: number): boolean {
    for (
      let current = touch.target;
      current && current !== touch.root && current !== panel;
      current = current.parentElement
    ) {
      if (current.matches(INNER_CONTROL_SELECTOR)) return true;
      if (ownsHorizontalTouch(current) || scrollsHorizontallyToward(current, deltaX)) return true;
    }
    const selection = document.getSelection();
    return Boolean(
      selection && !selection.isCollapsed && selection.anchorNode && touch.root.contains(selection.anchorNode),
    );
  }

  function handleTouchStart(event: TouchEvent, root: HTMLElement): void {
    const touch = event.touches[0];
    if (event.touches.length !== 1 || !touch || motion.kind === "dragging") {
      pending = null;
      return;
    }
    pending = {
      startX: touch.clientX,
      startY: touch.clientY,
      startTime: event.timeStamp,
      target: event.target instanceof Element ? event.target : null,
      root,
    };
  }

  function handleTouchMove(event: TouchEvent): void {
    const touch = event.touches[0];
    if (!touch || event.touches.length !== 1) return;
    if (motion.kind !== "dragging") {
      const start = pending;
      if (!start) return;
      const deltaX = touch.clientX - start.startX;
      const deltaY = touch.clientY - start.startY;
      if (Math.hypot(deltaX, deltaY) <= TOUCH_SLOP_PX) return;
      pending = null;
      if (
        event.defaultPrevented
        || touchHoldActive()
        || event.timeStamp - start.startTime >= TOUCH_LONG_PRESS_MS
        || !sideDrawerClaimsDrag(deltaX, deltaY, currentRest())
        || innerControlKeepsDrag(start, deltaX)
      ) return;
      // The drag starts where the finger is now and from the drawer's position on screen, so the page neither jumps by
      // the slop nor snaps out of a settle that is still under way.
      const startOffset = motion.kind === "open" ? drawerWidth() : motion.kind === "closed" ? 0 : measuredOffset();
      setMotion({ kind: "dragging", originX: touch.clientX, startOffset, offset: startOffset, samples: [] });
      if (document.activeElement instanceof HTMLElement && isTextEntryElement(document.activeElement)) {
        document.activeElement.blur();
      }
    }
    if (motion.kind !== "dragging") return;
    if (event.cancelable) event.preventDefault();
    motion.samples.push({ x: touch.clientX, time: event.timeStamp });
    if (motion.samples.length > MAX_SAMPLES) motion.samples.shift();
    motion.offset = sideDrawerDragOffset(motion.startOffset, touch.clientX - motion.originX, drawerWidth());
    paint(motion.offset, "drag");
  }

  function handleTouchEnd(): void {
    pending = null;
    if (motion.kind !== "dragging") return;
    const released = motion.offset;
    const target = settleSideDrawer(released, sideDrawerReleaseVelocity(motion.samples), drawerWidth());
    // The settle starts before the owner hears about it, so the effect that follows finds it under way.
    settleTo(target, released);
    if (target === "open" && !open) onOpen();
    else if (target === "closed" && open) onClose();
  }

  /** Listen for drawer drags on `element`, which receives touches while `active` says the drawer takes them there. */
  function listenForDrags(element: HTMLElement, active: () => boolean): () => void {
    const start = (event: TouchEvent) => {
      if (active()) handleTouchStart(event, element);
      else pending = null;
    };
    const move = (event: TouchEvent) => handleTouchMove(event);
    const end = () => handleTouchEnd();
    element.addEventListener("touchstart", start, { passive: true });
    element.addEventListener("touchmove", move, { passive: false });
    element.addEventListener("touchend", end);
    element.addEventListener("touchcancel", end);
    return () => {
      element.removeEventListener("touchstart", start);
      element.removeEventListener("touchmove", move);
      element.removeEventListener("touchend", end);
      element.removeEventListener("touchcancel", end);
    };
  }

  $effect(() => {
    const element = page;
    if (!element || !paneShown()) return;
    // A new tab or project setup covers the view and makes it inert, so swipes there leave the drawer shut.
    return listenForDrags(element, () => motion.kind === "closed" && !place?.closest("[inert]"));
  });

  $effect(() => {
    const element = layer;
    if (!element) return;
    return listenForDrags(element, () => motion.kind !== "closed");
  });

  $effect(() => () => {
    if (motion.kind === "settling" && motion.timer !== null) clearTimeout(motion.timer);
  });
</script>

<span bind:this={anchor} hidden></span>
<div
  bind:this={layer}
  use:portal={"[data-mobile-drawer-host]"}
  class="mobile-side-drawer"
  class:active={motionKind !== "closed"}
  inert={motionKind === "closed"}
  data-mobile-sidebar-panel
>
  <button
    bind:this={shade}
    type="button"
    tabindex="-1"
    class="mobile-side-drawer-shade"
    aria-label={t("common.close")}
    onclick={onClose}
  ></button>
  <div bind:this={clip} class="mobile-side-drawer-clip">
    <div
      bind:this={panel}
      class="mobile-side-drawer-panel explorer-chrome"
      role="dialog"
      aria-modal="true"
      aria-label={title}
      tabindex="-1"
    >
      <!-- The drawer covers the top bar, so its search takes the top bar height and address shape. -->
      <div class="flex h-(--mobile-topbar-h) shrink-0 items-center pr-(--mobile-chrome-inset) pl-2">
        <div class="flex h-10 min-w-0 flex-1 items-center gap-2 rounded-full bg-accent/55 pl-3.5">
          <Search size={18} strokeWidth={iconStrokeWidth} class="shrink-0 opacity-60" aria-hidden="true" />
          <input
            bind:value={query}
            placeholder={searchLabel}
            aria-label={searchLabel}
            class="field-bare h-full pr-3.5 font-medium text-foreground"
          />
          {#if query}
            <button
              type="button"
              class="flex h-full w-10 shrink-0 items-center justify-center rounded-full opacity-60 active:bg-accent"
              aria-label={clearSearchLabel}
              onclick={() => { query = ""; }}
            >
              <X size={18} strokeWidth={iconStrokeWidth} aria-hidden="true" />
            </button>
          {/if}
        </div>
      </div>
      {@render children()}
      <div bind:this={panelShade} class="mobile-side-drawer-panel-shade" aria-hidden="true"></div>
    </div>
  </div>
</div>

<style>
  .mobile-side-drawer {
    --mobile-side-drawer-width: min(85%, 22rem);
    position: absolute;
    inset: 0;
    z-index: 30;
    overflow: hidden;
    pointer-events: none;
    visibility: hidden;
  }

  .mobile-side-drawer.active {
    pointer-events: auto;
    visibility: visible;
  }

  .mobile-side-drawer-shade {
    position: absolute;
    inset: 0;
    background: black;
    opacity: 0;
  }

  .mobile-side-drawer-clip {
    position: absolute;
    inset-block: 0;
    left: 0;
    width: var(--mobile-side-drawer-width);
    overflow: hidden;
  }

  .mobile-side-drawer-panel {
    position: relative;
    display: flex;
    flex-direction: column;
    width: 100%;
    height: 100%;
    min-height: 0;
    background: var(--sidebar);
    color: var(--sidebar-foreground);
    outline: none;
  }

  .mobile-side-drawer-panel-shade {
    position: absolute;
    inset: 0;
    background: black;
    opacity: 0;
    pointer-events: none;
  }
</style>
