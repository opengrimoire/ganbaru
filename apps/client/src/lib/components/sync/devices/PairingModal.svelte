<script lang="ts">
  import { onMount, tick, type Snippet } from "svelte";
  import { activateModalFocus, activateModalKeyboardLayer, trapModalTabKey } from "$lib/modal-focus";
  import { portal } from "$lib/utils/portal";

  /**
   * The modal shell of adding a device: the approval, the code a joining device waits on, and the copy and its outcome.
   * It has no backdrop dismissal, since each stage ends with the other device's answer or the user's own choice inside it.
   * Keys stay inside it so the screen underneath never acts on them.
   */
  let {
    labelledBy,
    initialFocus = () => null,
    onKey,
    children,
  }: {
    /** The id of the heading that names the modal. */
    labelledBy: string;
    /** The element to focus when the modal opens; the modal itself otherwise. */
    initialFocus?: () => HTMLElement | null;
    /** Handles a key the modal does not handle itself, returning whether it did. */
    onKey?: (event: KeyboardEvent) => boolean;
    children: Snippet;
  } = $props();

  let dialog = $state<HTMLDivElement | null>(null);

  function handleKeydown(event: KeyboardEvent): void {
    if (event.key === "Tab" && dialog) {
      trapModalTabKey(dialog, event);
    } else if (onKey?.(event)) {
      event.preventDefault();
    }
    event.stopPropagation();
  }

  onMount(() => {
    const deactivateKeyboard = activateModalKeyboardLayer(handleKeydown);
    let deactivateFocus = (): void => undefined;
    void tick().then(() => {
      if (dialog) deactivateFocus = activateModalFocus(dialog, initialFocus() ?? dialog);
    });
    return () => {
      deactivateKeyboard();
      deactivateFocus();
    };
  });
</script>

<!-- Adding a device answers whatever screen is open, so the modal leaves any stacking layer of its caller for the body. -->
<div
  use:portal
  class="fixed z-120 flex items-center justify-center"
  style="left: var(--visual-viewport-offset-left); top: var(--visual-viewport-offset-top); width: var(--visual-viewport-width); height: var(--visual-viewport-height); padding: calc(var(--safe-area-top) + 1rem) calc(var(--safe-area-right) + 1rem) calc(var(--safe-area-bottom) + 1rem) calc(var(--safe-area-left) + 1rem);"
>
  <div class="surface-backdrop absolute inset-0"></div>
  <div
    bind:this={dialog}
    class="surface-dialog relative z-10 flex max-h-full w-full max-w-md flex-col items-center gap-4 overflow-y-auto px-5 py-5 text-center outline-none sm:px-8"
    style="--foreground: var(--card-foreground);"
    role="dialog"
    aria-modal="true"
    aria-labelledby={labelledBy}
    tabindex="-1"
    onkeydown={handleKeydown}
  >
    {@render children()}
  </div>
</div>
