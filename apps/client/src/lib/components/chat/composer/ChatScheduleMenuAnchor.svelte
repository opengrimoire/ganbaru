<script lang="ts">
  import type { Snippet } from "svelte";
  import type { ChatRecurrenceSpec } from "$lib/chat/contracts";
  import { chatErrorMessage } from "$lib/chat/error-presentation";
  import Loading from "$lib/components/ui/Loading.svelte";
  import { isAppFloatingSurfaceTarget } from "$lib/utils";
  import { loadChatScheduleMenu, type ChatScheduleMenuComponent } from "./schedule-menu-loader";

  /** What the trigger snippet receives: whether the menu is open, and the handlers that open it or load it early. */
  interface ChatScheduleMenuTrigger {
    open: boolean;
    toggle: () => void;
    preload: () => void;
  }

  let {
    open = $bindable(false),
    scheduledFor,
    recurrence,
    allowClear = true,
    disabled = false,
    trigger,
    onSelect,
    onClear,
    onOpen,
    onError,
  }: {
    open?: boolean;
    /** The chosen delivery time, or `null` to send at once. */
    scheduledFor: string | null;
    /** The chosen repeat rule, or `null` for a one-time delivery. */
    recurrence: ChatRecurrenceSpec | null;
    /** Offers clearing the choice to send at once. */
    allowClear?: boolean;
    /** Turns off every choice while a send is on its way. */
    disabled?: boolean;
    /** The button that opens the menu, styled by the composer around it. */
    trigger: Snippet<[ChatScheduleMenuTrigger]>;
    onSelect: (scheduledFor: string, recurrence: ChatRecurrenceSpec | null) => void;
    onClear: () => void;
    /** Runs when the menu opens, so the composer can close its other menus. */
    onOpen?: () => void;
    /** Shows a menu that failed to load in the composer. */
    onError: (message: string) => void;
  } = $props();

  let ScheduleMenu = $state<ChatScheduleMenuComponent | null>(null);
  let anchor = $state<HTMLDivElement | null>(null);

  function preload(): void {
    if (ScheduleMenu) return;
    loadChatScheduleMenu().then(
      (component) => { ScheduleMenu = component; },
      (cause: unknown) => onError(chatErrorMessage(cause)),
    );
  }

  function toggle(): void {
    open = !open;
    if (!open) return;
    onOpen?.();
  }

  $effect(() => {
    if (open) preload();
  });

  $effect(() => {
    if (!open) return;
    const closeFromOutside = (event: PointerEvent) => {
      const target = event.target;
      if (!(target instanceof Node) || isAppFloatingSurfaceTarget(target)) return;
      if (!anchor?.contains(target)) open = false;
    };
    window.addEventListener("pointerdown", closeFromOutside, true);
    return () => window.removeEventListener("pointerdown", closeFromOutside, true);
  });
</script>

<div bind:this={anchor} class="menu-anchor">
  {@render trigger({ open, toggle, preload })}
  {#if open}
    {#if ScheduleMenu}
      <ScheduleMenu mode="choose" persistent selectedScheduledFor={scheduledFor} selectedRecurrence={recurrence} {allowClear} {disabled} {onSelect} {onClear} onClose={() => { open = false; }} />
    {:else}<div class="schedule-loading surface-floating surface-floating-body"><Loading layout="fill" /></div>{/if}
  {/if}
</div>

<style>
  .menu-anchor { position:relative; }
  .schedule-loading { position:absolute; bottom:calc(100% + 0.35rem); left:0; z-index:110; max-width:calc(100vw - 1rem); }
</style>
