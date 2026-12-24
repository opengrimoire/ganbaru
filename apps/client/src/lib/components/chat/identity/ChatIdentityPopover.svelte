<script lang="ts" module>
  /** How an identity trigger reads: an avatar, a name, or an inline mention chip. */
  export type IdentityPresentation = "avatar" | "name" | "mention";
</script>

<script lang="ts">
  import { onDestroy, tick, type Snippet } from "svelte";
  import { portal } from "$lib/utils/portal";
  import { FLOATING_WIDTH } from "$lib/components/ui/floating-width";

  /**
   * The trigger and floating card every Chat identity opens the same way: a deliberate hover previews the card, focus
   * shows it, keyboard and touch activation pin it, and leaving, Escape, or a press outside closes it.
   */
  let {
    presentation,
    triggerAriaLabel,
    cardLabel,
    open = $bindable(false),
    previewPending = $bindable(false),
    trigger,
    card,
  }: {
    presentation: IdentityPresentation;
    /** The trigger's accessible name, set only when its content does not name the identity. */
    triggerAriaLabel?: string;
    /** The card's accessible name. */
    cardLabel: string;
    /** Whether the card shows. */
    open?: boolean;
    /** Whether a hover preview is counting down, so a card can start reads before it opens. */
    previewPending?: boolean;
    /** The trigger's content. */
    trigger: Snippet;
    /** The card's content, given a function that closes the card. */
    card: Snippet<[() => void]>;
  } = $props();

  const cardId = `chat-identity-${crypto.randomUUID()}`;
  const previewDelayMs = 180;
  const closeDelayMs = 140;
  const viewportInsetPx = 8;
  const cardGapPx = 7;
  /** Card height assumed before the card has rendered once. */
  const fallbackCardHeightPx = 260;
  const cardWidthPx = FLOATING_WIDTH.lg;
  let triggerElement = $state<HTMLButtonElement | null>(null);
  let cardElement = $state<HTMLElement | null>(null);
  let pinned = $state(false);
  let lastPointerType: string | null = null;
  let cardStyle = $state("visibility:hidden");
  let previewTimer: ReturnType<typeof setTimeout> | null = null;
  let closeTimer: ReturnType<typeof setTimeout> | null = null;

  onDestroy(() => {
    cancelPreview();
    cancelClose();
  });

  $effect(() => {
    if (!open) return;
    const reposition = () => positionCard();
    const closeFromOutside = (event: PointerEvent) => {
      const target = event.target;
      if (!(target instanceof Node)) return;
      if (triggerElement?.contains(target) || cardElement?.contains(target)) return;
      closeCard();
    };
    const closeFromKeyboard = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      closeCard();
      triggerElement?.focus();
    };
    void tick().then(reposition);
    // Content that arrives after the card opens can make it taller, so a taller card is placed again.
    const resizeObserver = cardElement && typeof ResizeObserver !== "undefined" ? new ResizeObserver(reposition) : null;
    if (cardElement) {
      resizeObserver?.observe(cardElement);
      for (const child of cardElement.children) resizeObserver?.observe(child);
    }
    window.addEventListener("pointerdown", closeFromOutside, true);
    window.addEventListener("keydown", closeFromKeyboard, true);
    window.addEventListener("resize", reposition);
    window.addEventListener("scroll", reposition, true);
    return () => {
      resizeObserver?.disconnect();
      window.removeEventListener("pointerdown", closeFromOutside, true);
      window.removeEventListener("keydown", closeFromKeyboard, true);
      window.removeEventListener("resize", reposition);
      window.removeEventListener("scroll", reposition, true);
    };
  });

  function cancelPreview(): void {
    if (previewTimer === null) return;
    clearTimeout(previewTimer);
    previewTimer = null;
    previewPending = false;
  }

  function cancelClose(): void {
    if (closeTimer === null) return;
    clearTimeout(closeTimer);
    closeTimer = null;
  }

  function schedulePreview(): void {
    cancelClose();
    if (open || previewTimer !== null) return;
    previewPending = true;
    previewTimer = setTimeout(() => {
      previewTimer = null;
      open = true;
      previewPending = false;
    }, previewDelayMs);
  }

  function showFromFocus(): void {
    cancelPreview();
    cancelClose();
    open = true;
  }

  function scheduleClose(): void {
    cancelPreview();
    if (pinned) return;
    cancelClose();
    closeTimer = setTimeout(() => {
      closeTimer = null;
      open = false;
    }, closeDelayMs);
  }

  /**
   * Opens the card for keyboard and touch activation, which have no hover preview; a mouse click
   * leaves the hover preview as it is.
   */
  function togglePinned(event: MouseEvent): void {
    if (event.detail > 0 && lastPointerType === "mouse") return;
    cancelPreview();
    cancelClose();
    if (open && pinned) {
      closeCard();
      return;
    }
    open = true;
    pinned = true;
    if (event.detail === 0) {
      void tick().then(() => {
        const action = cardElement?.querySelector<HTMLElement>("button");
        (action ?? cardElement)?.focus();
      });
    }
  }

  function closeCard(): void {
    cancelPreview();
    cancelClose();
    open = false;
    pinned = false;
  }

  /**
   * Opens the card below its trigger when it fits there, above when it fits there, and otherwise
   * on the roomier side with its height capped to that space. The height is the card's full
   * content, so a capped card that scrolls still measures what it needs.
   */
  function positionCard(): void {
    if (!open || !triggerElement) return;
    const triggerBounds = triggerElement.getBoundingClientRect();
    const cardWidth = cardElement?.getBoundingClientRect().width ?? cardWidthPx;
    const cardHeight = cardElement
      ? cardElement.scrollHeight + cardElement.offsetHeight - cardElement.clientHeight
      : fallbackCardHeightPx;
    const availableBelow = Math.max(0, window.innerHeight - triggerBounds.bottom - cardGapPx - viewportInsetPx);
    const availableAbove = Math.max(0, triggerBounds.top - cardGapPx - viewportInsetPx);
    const openAbove = cardHeight > availableBelow
      && (cardHeight <= availableAbove || availableAbove > availableBelow);
    const maxHeight = openAbove ? availableAbove : availableBelow;
    const top = openAbove
      ? Math.max(viewportInsetPx, triggerBounds.top - cardGapPx - Math.min(cardHeight, maxHeight))
      : triggerBounds.bottom + cardGapPx;
    const idealLeft = triggerBounds.left;
    const left = Math.min(
      Math.max(viewportInsetPx, idealLeft),
      Math.max(viewportInsetPx, window.innerWidth - cardWidth - viewportInsetPx),
    );
    cardStyle = `left:${Math.round(left)}px;top:${Math.round(top)}px;max-height:${Math.round(maxHeight)}px;visibility:visible`;
  }
</script>

<button
  bind:this={triggerElement}
  type="button"
  class="identity-trigger"
  class:avatar-trigger={presentation === "avatar"}
  class:name-trigger={presentation === "name"}
  class:mention-trigger={presentation === "mention"}
  aria-label={triggerAriaLabel}
  data-app-tooltip-disabled="true"
  aria-haspopup="dialog"
  aria-expanded={open}
  aria-controls={open ? cardId : undefined}
  onpointerdown={(event) => { lastPointerType = event.pointerType; }}
  onpointerenter={schedulePreview}
  onpointerleave={scheduleClose}
  onfocus={showFromFocus}
  onblur={scheduleClose}
  onclick={togglePinned}
>{@render trigger()}</button>{#if open}
  <div
    bind:this={cardElement}
    use:portal
    id={cardId}
    class="identity-card surface-floating w-floating-lg"
    style={cardStyle}
    role="dialog"
    tabindex="-1"
    aria-label={cardLabel}
    onpointerenter={() => { cancelClose(); }}
    onpointerleave={scheduleClose}
  >
    {@render card(closeCard)}
  </div>
{/if}

<style>
  .identity-trigger { min-width:0; color:inherit; text-align:left; }
  .identity-trigger:focus-visible { border-radius:0.25rem; outline:2px solid var(--ring); outline-offset:2px; }
  .avatar-trigger { display:grid; border-radius:22%; }
  .name-trigger { overflow:hidden; font:inherit; font-weight:inherit; text-overflow:ellipsis; white-space:nowrap; }
  .name-trigger:hover,.name-trigger[aria-expanded="true"] { color:color-mix(in srgb,var(--primary) 72%,var(--foreground)); }
  .mention-trigger { display:inline; border-radius:0.28rem; background:color-mix(in srgb,var(--primary) 14%,transparent); padding:0.05em 0.22em; color:color-mix(in srgb,var(--primary) 76%,var(--foreground)); font:inherit; font-weight:650; line-height:inherit; box-decoration-break:clone; -webkit-box-decoration-break:clone; }
  .mention-trigger:hover,.mention-trigger[aria-expanded="true"] { background:color-mix(in srgb,var(--primary) 23%,transparent); color:var(--foreground); }
  .identity-card { position:fixed; z-index:140; max-height:calc(100vh - 1rem); overflow:auto; overscroll-behavior:contain; }
  .identity-card :global(.identity-header) { display:grid; grid-template-columns:40px minmax(0,1fr); align-items:center; gap:0.65rem; padding:0.75rem 0.8rem 0.4rem; }
  .identity-card :global(.identity-heading) { display:grid; min-width:0; }
  .identity-card :global(.identity-name-line) { display:flex; min-width:0; align-items:center; gap:0.38rem; }
  .identity-card :global(.identity-heading strong) { overflow:hidden; font-size:calc(0.9rem * var(--type-scale)); font-weight:650; line-height:1.2rem; text-overflow:ellipsis; white-space:nowrap; }
  .identity-card :global(.identity-heading small) { overflow:hidden; color:var(--muted-foreground); font-size:var(--panel-detail-font-size); text-overflow:ellipsis; white-space:nowrap; }
  .identity-card :global(.identity-body) { display:grid; gap:0.65rem; padding:0.3rem 0.8rem 0.7rem; }
  .identity-card :global(.identity-description) { overflow-wrap:anywhere; font-size:var(--panel-font-size); line-height:1.1rem; }
  .identity-card :global(footer) { display:flex; flex-wrap:wrap; justify-content:flex-end; gap:0.25rem; padding:0.25rem 0.65rem 0.5rem; }
  .identity-card :global(footer button) { display:inline-flex; min-height:1.75rem; align-items:center; gap:0.35rem; border-radius:var(--floating-item-radius); padding:0.25rem 0.45rem; color:var(--muted-foreground); font-size:var(--panel-detail-font-size); }
  .identity-card :global(footer button:hover),.identity-card :global(footer button:focus-visible) { background:var(--accent); color:var(--foreground); }
  @media (forced-colors:active) { .identity-card { border-color:CanvasText; } }
</style>
