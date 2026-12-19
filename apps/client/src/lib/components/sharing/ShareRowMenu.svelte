<script lang="ts">
  import type { Snippet } from "svelte";
  import Ellipsis from "@lucide/svelte/icons/ellipsis";
  import { anchoredPopover } from "$lib/utils/anchored-popover";
  import { focusFirstMenuItem, moveMenuFocus } from "$lib/utils/menu-keyboard";
  import { portal } from "$lib/utils/portal";

  /**
   * The ellipsis button of a sharing row and the menu it opens. The surface owns whether it is open, so one row menu
   * shows at a time. Panels opened from the menu, such as a submenu, go in `inside` so pressing in them keeps the menu
   * open.
   */
  let {
    label,
    open,
    disabled = false,
    inside = [],
    onOpenChange,
    children,
  }: {
    label: string;
    open: boolean;
    disabled?: boolean;
    inside?: readonly (HTMLElement | undefined)[];
    onOpenChange: (open: boolean) => void;
    children: Snippet;
  } = $props();

  let button = $state<HTMLButtonElement | null>(null);
  let menu = $state<HTMLDivElement | null>(null);

  /** An opened menu takes the keyboard on its first row; the Share dialog routes arrows and Escape to it. */
  $effect(() => {
    const element = menu;
    if (element === null) return;
    focusFirstMenuItem(element);
    return () => {
      // A menu closed by Escape or a row action leaves focus nowhere; hand it back to the button.
      const active = document.activeElement;
      if (active === null || active === document.body || element.contains(active)) {
        if (button?.isConnected) button.focus({ preventScroll: true });
      }
    };
  });

  /**
   * Moves through the menu and closes it on Escape where the surrounding surface lets keys reach its controls, such as
   * the project settings dialog. The Share dialog routes these keys itself, so they never arrive here.
   */
  function handleKeydown(event: KeyboardEvent): void {
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      onOpenChange(false);
      return;
    }
    if (menu !== null && moveMenuFocus(menu, event.key)) event.preventDefault();
  }
</script>

<button
  bind:this={button}
  type="button"
  class="share-row-icon"
  aria-label={label}
  aria-haspopup="menu"
  aria-expanded={open}
  data-share-row-menu-trigger
  {disabled}
  onclick={() => onOpenChange(!open)}
><Ellipsis size={16} /></button>
{#if open && button !== null}
  <div
    bind:this={menu}
    use:portal={button.closest<HTMLElement>("[data-floating-root]") ?? "body"}
    use:anchoredPopover={{ anchor: button, horizontalAlign: "end", inside, onOutside: () => onOpenChange(false) }}
    class="surface-floating fixed z-90 flex w-floating-sm flex-col overflow-hidden"
    role="menu"
    tabindex="-1"
    aria-label={label}
    data-share-row-menu
    data-app-floating-surface
    data-parent-routed-keys
    onkeydown={handleKeydown}
  >
    <div class="surface-floating-body flex min-h-0 flex-col overflow-y-auto">
      {@render children()}
    </div>
  </div>
{/if}

<style>
  .share-row-icon { display: grid; width: 1.75rem; height: 1.75rem; flex: 0 0 auto; place-items: center; border-radius: var(--radius-floating-item); color: var(--muted-foreground); }
  .share-row-icon:hover:not(:disabled), .share-row-icon[aria-expanded="true"] { background: var(--accent); color: var(--foreground); }
  .share-row-icon:disabled { opacity: 0.4; }
  @media (pointer: coarse) { .share-row-icon { width: 2.5rem; height: 2.5rem; } }
</style>
