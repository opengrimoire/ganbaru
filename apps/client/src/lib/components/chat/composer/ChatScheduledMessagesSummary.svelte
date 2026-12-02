<script lang="ts">
  import Clock3 from "@lucide/svelte/icons/clock-3";
  import type { ChatScheduledMessageRead } from "$lib/chat/contracts";
  import {
    chatNextScheduledMessage,
    chatScheduledNextDelivery,
    formatChatScheduledInstant,
  } from "$lib/chat/composer/scheduled-delivery";
  import { chatErrorMessage } from "$lib/chat/error-presentation";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import { isAppFloatingSurfaceTarget } from "$lib/utils";
  import { loadChatScheduleMenu, type ChatScheduleMenuComponent } from "./schedule-menu-loader";

  let {
    open = $bindable(false),
    scheduledMessages,
    disabled = false,
    held = false,
    onMessagesChange,
    onEdit,
    onOpen,
    onError,
  }: {
    open?: boolean;
    /** The messages waiting to be sent to the destination; the summary shows nothing without one. */
    scheduledMessages: ChatScheduledMessageRead[];
    /** Turns off the send and retry actions, which a person who may not post cannot use. */
    disabled?: boolean;
    /** Says the messages wait for the reader to unblock the destination's other person instead of naming the next delivery. */
    held?: boolean;
    onMessagesChange: (messages: ChatScheduledMessageRead[]) => void;
    /** Loads a scheduled message into the composer; the list offers no edit action without it. */
    onEdit?: (message: ChatScheduledMessageRead) => void;
    /** Runs when the list opens, so the composer can close its other menus. */
    onOpen?: () => void;
    /** Shows a list that failed to load in the composer. */
    onError: (message: string) => void;
  } = $props();

  const localization = getLocalization();
  const { t } = localization;

  let ScheduleMenu = $state<ChatScheduleMenuComponent | null>(null);
  let anchor = $state<HTMLDivElement | null>(null);

  const next = $derived(chatNextScheduledMessage(scheduledMessages));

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
    if (scheduledMessages.length === 0) open = false;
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

{#if next}
  <div class="scheduled-summary">
    <Clock3 size={13} />
    <span>{held ? t("chat.organization.heldScheduledMessageSummary", scheduledMessages.length) : t("chat.organization.scheduledMessageSummary", scheduledMessages.length, formatChatScheduledInstant(chatScheduledNextDelivery(next), localization.locale))}</span>
    <div bind:this={anchor} class="scheduled-summary-anchor">
      <button type="button" aria-haspopup="dialog" aria-expanded={open} onpointerenter={preload} onfocus={preload} onclick={toggle}>{t("chat.organization.viewScheduledMessages", scheduledMessages.length)}</button>
      {#if open}
        {#if ScheduleMenu}
          <ScheduleMenu mode="manage" align="right" {scheduledMessages} {disabled} {onMessagesChange} {onEdit} onClose={() => { open = false; }} />
        {:else}<div class="schedule-loading surface-floating surface-floating-body"><Loading layout="fill" /></div>{/if}
      {/if}
    </div>
  </div>
{/if}

<style>
  .scheduled-summary { display:flex; min-height:2rem; align-items:center; gap:0.45rem; margin:0 0.35rem 0.35rem; border-radius:0.55rem; background:color-mix(in srgb,var(--accent) 58%,var(--cal-bg)); padding:0.25rem 0.35rem 0.25rem 0.55rem; color:var(--muted-foreground); }
  .scheduled-summary > span { min-width:0; flex:1; overflow:hidden; text-overflow:ellipsis; white-space:nowrap; font-size:calc(0.7rem * var(--type-scale)); }
  .scheduled-summary button { min-height:1.75rem; border-radius:0.4rem; padding:0.2rem 0.45rem; font-size:calc(0.68rem * var(--type-scale)); font-weight:500; }
  .scheduled-summary-anchor { position:relative; }
  .schedule-loading { position:absolute; right:0; bottom:calc(100% + 0.35rem); z-index:110; max-width:calc(100vw - 1rem); }
</style>
