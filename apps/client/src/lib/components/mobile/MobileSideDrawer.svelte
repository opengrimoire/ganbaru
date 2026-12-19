<script lang="ts">
  import { setContext, untrack, type Snippet } from "svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { SideDrawerSide } from "$lib/mobile/side-drawer";
  import { getSideDrawers, type SideDrawerElements, type SideDrawerHandle } from "$lib/mobile/side-drawers.svelte";
  import { activateModalFocus } from "$lib/modal-focus";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { cn } from "$lib/utils";
  import { portal } from "$lib/utils/portal";

  /**
   * A drawer at one edge of the phone shell, kept under the top bar and view column from the top of the screen to the
   * bottom bar. A swipe away from its edge anywhere on the column, or its owner, pushes the column aside to reveal it
   * while it brightens; a swipe back, a tap on the pushed column, or Android Back closes it. The drawer follows the
   * finger and settles by where and how fast it was released. Menus and dialogs the drawer opens belong in `children`,
   * so Back closes them first.
   */
  let {
    side,
    open,
    enabled = () => true,
    label,
    lazy = false,
    panelClass,
    onOpen,
    onClose,
    children,
  }: {
    /** The edge the drawer rests at: start for the sidebar, end for the tabs. */
    side: SideDrawerSide;
    /** Whether the owner holds the drawer open. */
    open: boolean;
    /** Whether the drawer may open now, read as a swipe starts; it closes at once when this turns false. */
    enabled?: () => boolean;
    /** Names the drawer. */
    label: string;
    /** Renders `children` only while the drawer is on screen, so closed content takes no memory. */
    lazy?: boolean;
    panelClass?: string;
    /** Asks the owner to hold the drawer open, after a swipe opened it. */
    onOpen: () => void;
    /** Asks the owner to close the drawer. */
    onClose: () => void;
    children: Snippet;
  } = $props();

  const { t } = getLocalization();
  const drawers = getSideDrawers();
  const mobileBackStack = getMobileBackStack();
  setContext(
    "ganbaru-mobile-nested-back",
    (handle: () => void) => mobileBackStack.activate({ handle }),
  );

  let layer = $state<HTMLDivElement | null>(null);
  let shade = $state<HTMLButtonElement | null>(null);
  let clip = $state<HTMLDivElement | null>(null);
  let panel = $state<HTMLDivElement | null>(null);
  let panelShade = $state<HTMLDivElement | null>(null);

  const handle: SideDrawerHandle = {
    get side() {
      return side;
    },
    enabled: () => enabled(),
    isOpen: () => open,
    onOpen: () => onOpen(),
    onClose: () => onClose(),
    elements: (): SideDrawerElements | null => (
      layer && shade && clip && panel && panelShade ? { layer, shade, clip, panel, panelShade } : null
    ),
  };
  const shown = $derived(drawers.shown === handle);

  $effect(() => {
    const element = layer;
    if (!element) return;
    return drawers.register(handle, element);
  });

  $effect(() => {
    void open;
    untrack(() => drawers.sync(handle));
  });

  $effect(() => {
    if (enabled()) return;
    untrack(() => drawers.release(handle));
  });

  $effect(() => {
    if (!open) return;
    return mobileBackStack.activate({ handle: onClose });
  });

  $effect(() => {
    if (!open || !panel) return;
    return activateModalFocus(panel, panel);
  });
</script>

<div
  bind:this={layer}
  use:portal={"[data-mobile-drawer-host]"}
  class="mobile-side-drawer"
  class:active={shown}
  inert={!shown}
  data-side={side}
  data-mobile-side-drawer={side}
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
      class={cn("mobile-side-drawer-panel", panelClass)}
      role="dialog"
      aria-modal="true"
      aria-label={label}
      tabindex="-1"
    >
      {#if !lazy || shown}
        {@render children()}
      {/if}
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

  /*
   * The shade reaches a little under the drawer, so the page edge and the shade, snapped to device pixels apart, never
   * leave an unshaded line of page beside the drawer.
   */
  .mobile-side-drawer-shade {
    position: absolute;
    inset: 0 0 0 -2px;
    background: black;
    opacity: 0;
  }

  .mobile-side-drawer[data-side="end"] .mobile-side-drawer-shade {
    inset: 0 -2px 0 0;
  }

  .mobile-side-drawer-clip {
    position: absolute;
    inset-block: 0;
    left: 0;
    width: var(--mobile-side-drawer-width);
    overflow: hidden;
  }

  .mobile-side-drawer[data-side="end"] .mobile-side-drawer-clip {
    right: 0;
    left: auto;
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
