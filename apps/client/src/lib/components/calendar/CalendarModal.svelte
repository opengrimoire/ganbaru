<script lang="ts">
  import { onMount } from "svelte";
  import X from "@lucide/svelte/icons/x";
  import CalendarView from "$lib/components/calendar/CalendarView.svelte";
  import { provideCalendarOverlayScope } from "$lib/calendar/view-scope";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import {
    activateIsolatingKeyboardLayer,
    captureFocusReturn,
    isTopModalKeyboardLayer,
    trapModalTabKey,
  } from "$lib/modal-focus";
  import { getSettingsLauncher } from "$lib/stores/settings-launcher.svelte";
  import { createBackdropPress } from "$lib/utils/backdrop-press";
  import { provideModalViewFocus } from "$lib/workspace-tabs/pane-focus";

  let { onClose }: { onClose: () => void } = $props();

  const { t } = getLocalization();
  const settingsLauncher = getSettingsLauncher();
  const backdropPress = createBackdropPress();

  let dialog: HTMLDivElement | undefined = $state();
  let headerTarget = $state<HTMLElement | null>(null);
  let calendarView = $state<{
    dismissOpenEvent: () => boolean;
    requestLeave: (onDiscard: () => void) => boolean;
  } | undefined>();

  /** Whether keys act on this Calendar: no confirmation or Settings, which its calendar list opens, covers it. */
  function ownsKeyboard(): boolean {
    return isTopModalKeyboardLayer(handleLayerKeydown) && !settingsLauncher.isOpen;
  }

  provideCalendarOverlayScope();
  provideModalViewFocus(ownsKeyboard);

  /** Closes the modal unless an event has unsaved changes, which the Calendar asks about first. */
  export function requestClose(): boolean {
    if (calendarView && !calendarView.requestLeave(onClose)) return false;
    onClose();
    return true;
  }

  function closeOnEscape(event: KeyboardEvent): void {
    if (event.key !== "Escape" || event.defaultPrevented || event.isComposing || !ownsKeyboard()) return;
    event.preventDefault();
    requestClose();
  }

  function handleLayerKeydown(event: KeyboardEvent): boolean {
    if (!dialog || settingsLauncher.isOpen) return false;
    if (event.key === "Escape") {
      // Escape first closes what is open inside the Calendar, whose views and pickers add their window listeners as
      // they mount, so the modal's own listener moves behind them for every press.
      window.removeEventListener("keydown", closeOnEscape);
      window.addEventListener("keydown", closeOnEscape);
      return false;
    }
    // Pickers the Calendar opens under the document body keep their own Tab order.
    const active = document.activeElement;
    if (active === null || active === document.body || dialog.contains(active)) trapModalTabKey(dialog, event);
    return false;
  }

  function handleBackdropClick(event: MouseEvent): void {
    if (event.target !== event.currentTarget || !backdropPress.isClick(event)) return;
    if (calendarView?.dismissOpenEvent()) return;
    requestClose();
  }

  onMount(() => {
    const returnFocus = captureFocusReturn();
    const releaseKeyboard = activateIsolatingKeyboardLayer(handleLayerKeydown);
    dialog?.focus({ preventScroll: true });
    return () => {
      window.removeEventListener("keydown", closeOnEscape);
      releaseKeyboard();
      returnFocus(dialog);
    };
  });
</script>

<!-- The Calendar's event panel is fixed to the viewport, so nothing here may transform, filter, or contain it. -->
<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="fixed inset-0 z-55 flex items-center justify-center p-2"
  onpointerdown={backdropPress.start}
  onclick={handleBackdropClick}
>
  <div class="surface-backdrop pointer-events-none absolute inset-0"></div>
  <div
    bind:this={dialog}
    class="surface-dialog relative flex w-[min(1100px,calc(100vw-1rem))] flex-col overflow-hidden outline-none"
    style="height: min(760px, calc(100dvh - 1rem));"
    role="dialog"
    aria-modal="true"
    aria-label={t("titleBar.control.calendar")}
    tabindex="-1"
  >
    <div class="flex shrink-0 items-center gap-1 px-3" style="height: var(--toolbar-h); background-color: var(--cal-bg);">
      <div bind:this={headerTarget} class="flex min-w-0 flex-1 items-center"></div>
      <button
        type="button"
        class="flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
        title={t("common.close")}
        aria-label={t("common.close")}
        onclick={() => requestClose()}
      >
        <X size={14} />
      </button>
    </div>
    <div class="min-h-0 flex-1">
      <CalendarView bind:this={calendarView} {headerTarget} />
    </div>
  </div>
</div>
