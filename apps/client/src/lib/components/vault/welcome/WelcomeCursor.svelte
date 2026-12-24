<script lang="ts">
  import { untrack } from "svelte";
  import {
    WELCOME_CURSOR_SIZE_PX,
    WELCOME_TOUCH_SIZE_PX,
    welcomeCursorFrame,
    welcomeTouchLook,
    type WelcomeCursorKind,
    type WelcomeCursorPoint,
    type WelcomeCursorScript,
    type WelcomeCursorStop,
  } from "$lib/vault/welcome-cursor";

  /**
   * The welcome scenes' pointer. It covers the scene's drawing, finds each place of `script` by the `data-cursor` names
   * inside the drawing, and glides between them, so it lands on a control wherever the drawing lays it out. Once it
   * lands it stays put while the drawing scrolls or changes under it, unless its place follows an element it drags.
   * Elements laid out but hidden are not places it can go, and it fades away while it rests idle for a while. A place
   * below the drawing is straight under where it leaves from, past the bottom edge, where the layer clips it. A
   * place outside the drawing is an element of the screen around it, which the pointer heads for past the drawing's edge,
   * or straight up while that element is not drawn.
   *
   * As a mouse pointer, a held button shows as a ring under a slightly smaller pointer, and it keeps the system's black
   * arrow with a white edge in every theme, as the real one does. As a phone's touch, it is a fingertip's soft circle
   * centered on its place, in the theme's foreground with an edge in its background, so it shows over surfaces of either
   * color, that presses deeper while it is held. A finger that swipes content moves with the content's element while it
   * holds it, kept within the drawing, and stays where it lets go.
   */
  let {
    script,
    elapsed,
    width,
    kind = "pointer",
    size = kind === "touch" ? WELCOME_TOUCH_SIZE_PX : WELCOME_CURSOR_SIZE_PX,
    position = $bindable(null),
  }: {
    script: WelcomeCursorScript;
    elapsed: number;
    /** The drawing's width in logical pixels, which maps measured positions back into the zoomed drawing. */
    width: number;
    /** Whether it draws as a mouse pointer or as a phone's touch. */
    kind?: WelcomeCursorKind;
    /** The pointer's drawn size, or the touch's diameter, in logical pixels. */
    size?: number;
    /** Where the pointer is, or null before it first finds its place, so a scene can draw what it hovers. */
    position?: Point | null;
  } = $props();

  type Point = WelcomeCursorPoint;

  /** The point of each shape that clicks, in its 24 unit view box. */
  const HOTSPOTS = { arrow: [5, 2], pointer: [9.5, 1.5], text: [12, 12] } as const;

  let layer: HTMLDivElement | undefined = $state();
  const frame = $derived(welcomeCursorFrame(script, elapsed));

  /** Where the pointer left from, and the place it is heading to, so a path keeps its start once that element goes. */
  let origin: Point | null = null;
  let heading: WelcomeCursorStop | null = null;
  /** The drawing's width when the pointer landed on its place, after which it stays put until the drawing resizes. */
  let landedWidth: number | null = null;
  /** Where the content a finger holds was when it took hold, and where the finger was then, so it moves as the content does. */
  let grip: { content: Point; finger: Point } | null = null;

  /** Where `stop` lands in the drawing, or null while its element is not drawn or is laid out but hidden. */
  function locate(stop: WelcomeCursorStop, root: Element, layerRect: DOMRect, scale: number): Point | null {
    for (const element of root.querySelectorAll(`[data-cursor~="${CSS.escape(stop.target)}"]`)) {
      const rect = element.getBoundingClientRect();
      if (rect.width === 0 && rect.height === 0) continue;
      if (getComputedStyle(element).visibility === "hidden") continue;
      const [x, y] = stop.anchor ?? [0.5, 0.5];
      return { x: (rect.left - layerRect.left + rect.width * x) * scale, y: (rect.top - layerRect.top + rect.height * y) * scale };
    }
    return null;
  }

  /** The top left corner of the first drawn element named `name`, or null while none is drawn. */
  function corner(name: string, root: Element, layerRect: DOMRect, scale: number): Point | null {
    for (const element of root.querySelectorAll(`[data-cursor~="${CSS.escape(name)}"]`)) {
      const rect = element.getBoundingClientRect();
      if (rect.width === 0 && rect.height === 0) continue;
      return { x: (rect.left - layerRect.left) * scale, y: (rect.top - layerRect.top) * scale };
    }
    return null;
  }

  /** `point` kept within the drawing, so a finger dragging content never leaves the screen it drags on. */
  function inside(point: Point, layerRect: DOMRect, scale: number): Point {
    const radius = size / 2;
    const clamp = (value: number, end: number) => Math.min(Math.max(value, radius), Math.max(radius, end - radius));
    return { x: clamp(point.x, width), y: clamp(point.y, layerRect.height * scale) };
  }

  /** The point straight below where the pointer left from, far enough under the drawing that the layer clips all of it. */
  function below(layerRect: DOMRect, scale: number): Point {
    return { x: origin?.x ?? width / 2, y: layerRect.height * scale + size };
  }

  /** The zoom between the layer and the nearest element that also holds `element`. */
  function zoomWithin(element: Element): number {
    let zoom = 1;
    for (let node: Element | null | undefined = layer; node && !node.contains(element); node = node.parentElement) {
      zoom *= Number.parseFloat(getComputedStyle(node).zoom) || 1;
    }
    return zoom;
  }

  /**
   * Where `stop`'s element of the surrounding screen is from the drawing, or a point straight above it while it is not
   * drawn. Some engines measure a zoomed element in its own zoomed units, so the outer element's box is brought to the
   * units the layer was measured in.
   */
  function outside(stop: WelcomeCursorStop, layerRect: DOMRect, scale: number): Point {
    const element = document.querySelector(`[data-cursor~="${CSS.escape(stop.target)}"]`);
    const rect = element?.getBoundingClientRect();
    if (!element || !rect || rect.width === 0) return { x: origin?.x ?? width / 2, y: -size };
    const unit = layerRect.width / (width * zoomWithin(element));
    const [x, y] = stop.anchor ?? [0.5, 0.5];
    return { x: ((rect.left + rect.width * x) * unit - layerRect.left) * scale, y: ((rect.top + rect.height * y) * unit - layerRect.top) * scale };
  }

  $effect(() => {
    const { to, progress, held } = frame;
    const root = layer?.parentElement;
    if (!layer || !root) return;
    if (heading !== to) {
      heading = to;
      origin = untrack(() => position);
      landedWidth = null;
      grip = null;
    }
    const finger = untrack(() => position);
    const holding = held !== null && landedWidth === width && finger !== null;
    // A landed pointer stays put, as a mouse does while the drawing changes or scrolls under it, and a finger that has
    // let go of the content it swiped stays where it lifted while the content glides on.
    if (!holding && (grip !== null || (landedWidth === width && !to.follow))) return;
    const layerRect = layer.getBoundingClientRect();
    if (layerRect.width === 0) return;
    const scale = width / layerRect.width;
    if (holding) {
      // A finger holding content moves with it, keeping the point it pressed on under itself.
      const content = corner(held, root, layerRect, scale);
      if (content === null) return;
      grip ??= { content, finger };
      position = inside({ x: grip.finger.x + content.x - grip.content.x, y: grip.finger.y + content.y - grip.content.y }, layerRect, scale);
      return;
    }
    grip = null;
    const target = to.below ? below(layerRect, scale) : to.outside ? outside(to, layerRect, scale) : locate(to, root, layerRect, scale);
    if (target === null) return;
    const moving = origin !== null && !to.follow && progress < 1;
    position = moving && origin ? { x: origin.x + (target.x - origin.x) * progress, y: origin.y + (target.y - origin.y) * progress } : target;
    if (!moving) landedWidth = width;
  });

  const hotspot = $derived(HOTSPOTS[frame.glyph]);
  const scale = $derived(1 - 0.12 * frame.pressed);
  const touch = $derived(welcomeTouchLook(frame.pressed));
</script>

<div bind:this={layer} class="pointer-events-none absolute inset-0 z-100 overflow-hidden" aria-hidden="true">
  {#if position && frame.shown > 0 && kind === "touch"}
    <span
      class="absolute -translate-1/2 rounded-full"
      style:left={`${position.x}px`}
      style:top={`${position.y}px`}
      style:width={`${size}px`}
      style:height={`${size}px`}
      style:opacity={frame.shown < 1 ? frame.shown : undefined}
      style:transform={`scale(${touch.scale})`}
      style:background-color={`color-mix(in srgb, var(--foreground) ${touch.fill * 100}%, transparent)`}
      style:box-shadow={`0 0 0 ${touch.ringWidth}px color-mix(in srgb, var(--foreground) ${touch.ring * 100}%, transparent), 0 0 0 ${touch.ringWidth + touch.edgeWidth}px color-mix(in srgb, var(--background) ${touch.edge * 100}%, transparent)`}
    ></span>
  {:else if position && frame.shown > 0}
    {#if frame.pressed > 0}
      <span
        class="absolute -translate-1/2 rounded-full bg-foreground/15 ring-1 ring-foreground/30"
        style:left={`${position.x}px`}
        style:top={`${position.y}px`}
        style:width={`${size}px`}
        style:height={`${size}px`}
        style:opacity={frame.pressed * frame.shown}
      ></span>
    {/if}
    <svg
      class="absolute overflow-visible"
      width={size}
      height={size}
      viewBox="0 0 24 24"
      style:left={`${position.x - (hotspot[0] * size) / 24}px`}
      style:top={`${position.y - (hotspot[1] * size) / 24}px`}
      style:opacity={frame.shown < 1 ? frame.shown : undefined}
      style:transform={`scale(${scale})`}
      style:transform-origin={`${(hotspot[0] * 100) / 24}% ${(hotspot[1] * 100) / 24}%`}
    >
      {#if frame.glyph === "text"}
        <g fill="none" stroke-linecap="round" stroke-linejoin="round">
          <path class="stroke-white" stroke-width="3.6" d="M8.5 3h2c.9 0 1.5.6 1.5 1.5 0-.9.6-1.5 1.5-1.5h2M12 4.5v15M8.5 21h2c.9 0 1.5-.6 1.5-1.5 0 .9.6 1.5 1.5 1.5h2" />
          <path class="stroke-black" stroke-width="1.5" d="M8.5 3h2c.9 0 1.5.6 1.5 1.5 0-.9.6-1.5 1.5-1.5h2M12 4.5v15M8.5 21h2c.9 0 1.5-.6 1.5-1.5 0 .9.6 1.5 1.5 1.5h2" />
        </g>
      {:else if frame.glyph === "pointer"}
        <g stroke-linecap="round" stroke-linejoin="round">
          <path
            class="fill-white stroke-black"
            stroke-width="1.4"
            d="M7.5 3.5a2 2 0 0 1 4 0v6.7a2 2 0 0 1 3.6.6 2 2 0 0 1 3.6.8 2 2 0 0 1 3.3 1.4V17c0 3.6-2.5 6.5-6.1 6.5h-3c-2.1 0-3.4-.8-4.7-2.3L3.3 16.9a1.8 1.8 0 0 1 2.6-2.6l1.6 1.7Z"
          />
          <path class="fill-none stroke-black" stroke-width="1.1" d="M11.5 10.2v3.6M15.1 10.8v3.2M18.7 11.6v2.6" />
        </g>
      {:else}
        <path class="fill-black stroke-white" stroke-width="1.5" stroke-linejoin="round" d="M5 2v17.5l4.4-4 3 6.5 3-1.3-2.9-6.4H18.5Z" />
      {/if}
    </svg>
  {/if}
</div>
