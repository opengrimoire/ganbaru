<script lang="ts">
  import { tick, type Component, type Snippet } from "svelte";
  import ChevronRight from "@lucide/svelte/icons/chevron-right";
  import { anchoredPanelContentHeight, anchoredSidePanelStyle } from "$lib/utils/anchored-panel";
  import {
    SUBMENU_AIM_TOLERANCES,
    SUBMENU_OPEN_DELAY_MS,
    createHoverDelay,
    isPointerAimingAtSubmenu,
    type MenuAimPoint,
  } from "$lib/utils/menu-aim";
  import { MENU_SUBMENU_KEY_EVENT, readForwardedMenuKey } from "$lib/utils/menu-submenu";
  import { portal } from "$lib/utils/portal";

  /**
   * A menu row that opens a panel beside it, on hover, click, ArrowRight, or Enter, following the hover submenu rules
   * in docs/architecture/ui-foundations.md. The panel moves into the trigger's floating root, so a parent menu can
   * count it as inside through the bindable `panel`, and it follows its content's size and the viewport. Rows inside
   * it are `menu-item` buttons with `role="menuitem"`; other controls, such as a date picker, keep their own keys.
   */
  let {
    label,
    icon: Icon,
    detail = null,
    disabled = false,
    title,
    role = "menu",
    zClass = "z-60",
    square = false,
    panel = $bindable(),
    children,
  }: {
    label: string;
    icon?: Component<{ size?: number; strokeWidth?: number }>;
    /** Muted text after the label, such as the current value. */
    detail?: string | null;
    disabled?: boolean;
    /** Why the row is disabled, shown on hover. */
    title?: string;
    /** `dialog` when the panel holds controls other than menu rows. */
    role?: "menu" | "dialog";
    /** Stacks the panel above the menu it opens from. */
    zClass?: string;
    /** Square corners, to match a parent menu that uses `surface-floating-square`. */
    square?: boolean;
    panel?: HTMLDivElement | undefined;
    children: Snippet;
  } = $props();

  const ITEM_SELECTOR = "[role='menuitem']:not(:disabled)";
  /** Lays the panel out at its natural width, unseen, so it can be measured before it is placed. */
  const MEASURE_STYLE = "position:fixed; left:0; top:0; width:max-content; visibility:hidden";

  let open = $state(false);
  let trigger: HTMLButtonElement | undefined = $state();
  let body: HTMLDivElement | undefined = $state();
  let panelStyle = $state(MEASURE_STYLE);
  /** The pointer's last position while a close is pending, to tell whether it is moving toward the submenu. */
  let aimOrigin: MenuAimPoint | null = null;
  /** Set once the person pressed inside the panel, so a pointer drifting off never discards what they were choosing. */
  let pinned = false;
  const delay = createHoverDelay();

  /**
   * The panel's width at its content's natural size, read with the width briefly unset, so content that grows, such as
   * a chooser replacing a list, widens the panel again. The read happens before the next paint, so nothing flickers.
   */
  function naturalWidth(surface: HTMLDivElement): number {
    const placed = surface.style.width;
    surface.style.width = "max-content";
    const width = Math.ceil(surface.getBoundingClientRect().width);
    surface.style.width = placed;
    return width;
  }

  function place(surface: HTMLDivElement, rows: HTMLDivElement, anchor: HTMLButtonElement): void {
    const alignOffset = (Number.parseFloat(window.getComputedStyle(surface).borderTopWidth) || 0)
      + (Number.parseFloat(window.getComputedStyle(rows).paddingTop) || 0);
    panelStyle = anchoredSidePanelStyle({
      triggerRect: anchor.getBoundingClientRect(),
      viewportWidth: window.innerWidth,
      viewportHeight: window.innerHeight,
      preferredWidth: naturalWidth(surface),
      contentHeight: anchoredPanelContentHeight(surface, [rows]),
      alignOffset,
    });
  }

  $effect(() => {
    if (!open || !panel || !body || !trigger) return;
    const surface = panel;
    const rows = body;
    const anchor = trigger;
    place(surface, rows, anchor);
    const update = () => place(surface, rows, anchor);
    const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(update);
    observer?.observe(rows);
    window.addEventListener("resize", update);
    window.addEventListener("scroll", update, true);
    return () => {
      observer?.disconnect();
      window.removeEventListener("resize", update);
      window.removeEventListener("scroll", update, true);
    };
  });

  $effect(() => () => delay.cancel());

  /** Listens for keys a surrounding keyboard layer forwarded to `element`, since that layer keeps them from it. */
  function takeForwardedKeys(element: HTMLElement, handle: (event: KeyboardEvent) => void): () => void {
    const onForwarded = (event: Event) => {
      const key = readForwardedMenuKey(event);
      if (key !== null) handle(key);
    };
    element.addEventListener(MENU_SUBMENU_KEY_EVENT, onForwarded);
    return () => element.removeEventListener(MENU_SUBMENU_KEY_EVENT, onForwarded);
  }

  $effect(() => (trigger ? takeForwardedKeys(trigger, handleTriggerKeydown) : undefined));
  $effect(() => (open && panel ? takeForwardedKeys(panel, handlePanelKeydown) : undefined));

  function items(): HTMLElement[] {
    return Array.from(panel?.querySelectorAll<HTMLElement>(ITEM_SELECTOR) ?? []);
  }

  /**
   * Open the submenu. Focus moves into it either way, onto its first row for the keyboard or onto the panel for the
   * pointer, so Escape returns to the parent row instead of closing the whole menu.
   */
  function show(focusFirst: boolean): void {
    if (disabled) return;
    delay.cancel();
    open = true;
    void tick().then(() => (focusFirst ? (items()[0] ?? panel) : panel)?.focus());
  }

  function hide(refocus: boolean): void {
    delay.cancel();
    aimOrigin = null;
    pinned = false;
    const focusInside = panel?.contains(document.activeElement) ?? false;
    open = false;
    panelStyle = MEASURE_STYLE;
    if (refocus || focusInside) trigger?.focus();
  }

  function scheduleClose(event: PointerEvent): void {
    if (!open || pinned || event.pointerType !== "mouse") return;
    aimOrigin = { x: event.clientX, y: event.clientY };
    delay.schedule(() => hide(false));
  }

  /** Keep a pending close waiting while the pointer still travels toward the submenu. */
  function handleWindowPointerMove(event: PointerEvent): void {
    if (!open || !aimOrigin || !panel || !trigger || event.pointerType !== "mouse") return;
    const point = { x: event.clientX, y: event.clientY };
    const submenu = panel.getBoundingClientRect();
    const side = submenu.left >= trigger.getBoundingClientRect().right ? "right" : "left";
    if (isPointerAimingAtSubmenu({ origin: aimOrigin, point, submenu, side, ...SUBMENU_AIM_TOLERANCES })) {
      delay.schedule(() => hide(false));
    }
    aimOrigin = point;
  }

  function handleTriggerKeydown(event: KeyboardEvent): void {
    if (event.key !== "ArrowRight" && event.key !== "Enter" && event.key !== " ") return;
    event.preventDefault();
    event.stopPropagation();
    show(true);
  }

  /** Whether a key came from a menu row or the panel itself, rather than a control with keys of its own. */
  function fromMenuRow(event: KeyboardEvent): boolean {
    const target = event.target;
    return target === panel || (target instanceof HTMLElement && target.matches(ITEM_SELECTOR));
  }

  function handlePanelKeydown(event: KeyboardEvent): void {
    if (event.key === "Escape" || (event.key === "ArrowLeft" && fromMenuRow(event))) {
      event.preventDefault();
      event.stopPropagation();
      hide(true);
      return;
    }
    if ((event.key !== "ArrowDown" && event.key !== "ArrowUp") || !fromMenuRow(event)) return;
    event.preventDefault();
    event.stopPropagation();
    const rows = items();
    if (rows.length === 0) return;
    const current = rows.findIndex((row) => row === document.activeElement);
    const step = event.key === "ArrowDown" ? 1 : -1;
    rows[(current + step + rows.length) % rows.length]?.focus();
  }
</script>

<svelte:window onpointermove={handleWindowPointerMove} />

<button
  bind:this={trigger}
  type="button"
  role="menuitem"
  class="menu-item"
  {disabled}
  {title}
  aria-haspopup={role}
  aria-expanded={open}
  data-menu-submenu-trigger
  onclick={() => (open ? hide(false) : show(false))}
  onkeydown={handleTriggerKeydown}
  onpointerenter={(event) => {
    if (event.pointerType === "mouse" && !open) delay.schedule(() => show(false), SUBMENU_OPEN_DELAY_MS);
    else if (open) delay.cancel();
  }}
  onpointerleave={(event) => {
    if (open) scheduleClose(event);
    else delay.cancel();
  }}
>
  {#if Icon}<Icon size={15} strokeWidth={2.2} />{/if}
  <span class="min-w-0 flex-1 truncate">{label}</span>
  {#if detail !== null}<span class="max-w-1/2 shrink truncate text-muted-foreground">{detail}</span>{/if}
  <ChevronRight class="size-3.5 shrink-0 text-muted-foreground" strokeWidth={1.5} aria-hidden="true" />
</button>

{#if open && trigger}
  <div
    bind:this={panel}
    use:portal={trigger.closest<HTMLElement>("[data-floating-root]") ?? "body"}
    class={["surface-floating flex flex-col overflow-hidden outline-none", square && "surface-floating-square", zClass]}
    style={panelStyle}
    {role}
    tabindex="-1"
    aria-label={label}
    data-app-floating-surface
    data-menu-submenu
    data-parent-routed-keys
    onpointerenter={() => {
      delay.cancel();
      aimOrigin = null;
    }}
    onpointerleave={scheduleClose}
    onpointerdown={() => (pinned = true)}
    onkeydown={handlePanelKeydown}
  >
    <div bind:this={body} class="surface-floating-body min-h-0 overflow-y-auto">
      {@render children()}
    </div>
  </div>
{/if}
