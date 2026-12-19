<script lang="ts">
  import type { Snippet } from "svelte";
  import { TOUCH_MENUS } from "$lib/components/ui/picker-presentation";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { holdStepHeight } from "$lib/utils/step-height.svelte";

  /**
   * Floating surface of the block actions menu. It exists only while the menu is open, so closed handles, one per block,
   * carry no back layer or height tracking. On touch a nested step keeps the height of the menu it replaces, and Android
   * Back leaves the step before it closes the menu.
   */
  let {
    style,
    stepOpen,
    onStepBack,
    onClose,
    children,
  }: {
    /** Anchored position and size limits. */
    style: string;
    /** Whether a nested step replaces the actions. */
    stepOpen: boolean;
    onStepBack: () => void;
    onClose: () => void;
    children: Snippet;
  } = $props();

  let element = $state<HTMLDivElement>();
  const mobileBackStack = getMobileBackStack();
  const stepHeight = holdStepHeight(() => (TOUCH_MENUS ? element : undefined), () => stepOpen);

  $effect(() => {
    if (!TOUCH_MENUS) return;
    return mobileBackStack.activate({
      handle: () => {
        if (stepOpen) onStepBack();
        else onClose();
      },
    });
  });
</script>

<div
  bind:this={element}
  class="surface-floating z-50 flex flex-col overflow-hidden"
  {style}
  style:min-height={stepHeight.held !== null ? `min(${stepHeight.held}px, calc(100dvh - 1rem))` : undefined}
  role="menu"
  tabindex="-1"
  data-app-floating-surface
  onmousedown={(event) => {
    const target = event.target;
    if (!(target instanceof HTMLInputElement)) event.preventDefault();
  }}
>
  {@render children()}
</div>
