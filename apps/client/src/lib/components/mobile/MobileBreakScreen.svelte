<!--
  @component
  The phone's break screen: an in-app layer over the whole shell, menus and dialogs included, while a break runs or
  waits for the return to focus. It has no way out but its own controls, and the system gestures that leave the app.
-->
<script lang="ts">
  import { onMount, untrack } from "svelte";
  import Notice from "$lib/components/ui/Notice.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { isTextEntryElement } from "$lib/mobile/keyboard";
  import { activateModalFocus, activateModalKeyboardLayer, trapModalTabKey } from "$lib/modal-focus";
  import { formatBlockedScreenDuration, pomodoroBlockedScreenCopy } from "$lib/pomodoro/blocked-screen";
  import { BREAK_EXTENSION_STEP_SECONDS, countBreakEndTap, type BreakScreenView } from "$lib/pomodoro/break-screen";
  import type { FocusIntent } from "$lib/pomodoro/native-focus";
  import { holdSiblingsInert } from "$lib/utils/inert-siblings";
  import { portal } from "$lib/utils/portal";

  let {
    view,
    onIntent,
  }: {
    view: BreakScreenView;
    /** Sends an intent for the break on screen; rejects when it is not accepted. */
    onIntent: (intent: FocusIntent) => Promise<void>;
  } = $props();

  const { t } = getLocalization();
  let element: HTMLDivElement;
  let request = $state<"idle" | "pending" | "failed">("idle");
  let endTapCount = $state(0);

  const kind = $derived(view.kind);
  const offersExtension = $derived(view.kind === "countdown" && view.canExtend);
  const title = $derived.by(() => {
    if (view.kind === "finished") return pomodoroBlockedScreenCopy("break_finished", t).title ?? "";
    return t(view.phase === "long_break" ? "pomodoroNotification.longBreakTitle" : "pomodoroNotification.shortBreakTitle");
  });
  const time = $derived(formatBlockedScreenDuration(view.kind === "finished" ? view.overtimeSeconds : view.remainingSeconds));
  const endProgress = $derived(
    view.kind === "countdown" && view.endTaps !== null && view.endTaps > 1 && endTapCount > 0
      ? t("pomodoroOverlay.endBreakTaps", endTapCount, view.endTaps)
      : null,
  );

  async function send(intent: FocusIntent): Promise<void> {
    if (request === "pending") return;
    request = "pending";
    const sentFrom = kind;
    try {
      await onIntent(intent);
      request = "idle";
    } catch (error) {
      console.error("Break screen action failed:", error);
      // A break that ended meanwhile rejects its own controls, which the next state does not have to report.
      request = kind === sentFrom ? "failed" : "idle";
    } finally {
      endTapCount = 0;
    }
  }

  function tapEndBreak(required: number): void {
    if (request === "pending") return;
    const tap = countBreakEndTap(endTapCount, required);
    endTapCount = tap.count;
    if (tap.ends) void send({ kind: "skip_break" });
  }

  function handleKeydown(event: KeyboardEvent): void {
    trapModalTabKey(element, event);
    // A held key repeats clicks, which would end the break without the deliberate taps.
    if (event.repeat && event.key !== "Tab") event.preventDefault();
  }

  onMount(() => {
    // A field left focused would keep the keyboard over the screen and bring it back afterwards.
    if (isTextEntryElement(document.activeElement)) document.activeElement.blur();
    const deactivateFocus = activateModalFocus(element, element);
    const releaseSiblings = holdSiblingsInert(element);
    const deactivateKeyboard = activateModalKeyboardLayer(handleKeydown);
    return () => {
      deactivateKeyboard();
      releaseSiblings();
      deactivateFocus();
    };
  });

  // A new state starts without the taps and the failure of the one before it.
  $effect(() => {
    void kind;
    untrack(() => {
      endTapCount = 0;
      if (request === "failed") request = "idle";
    });
  });

  // A control that had focus can leave, so focus returns to the screen and never falls behind it.
  $effect(() => {
    void kind;
    void offersExtension;
    if (document.activeElement === document.body) element.focus({ preventScroll: true });
  });
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<div
  bind:this={element}
  use:portal
  data-app-floating-surface
  class="fixed inset-0 z-150 overflow-y-auto overscroll-contain bg-background text-foreground outline-none"
  role="dialog"
  aria-modal="true"
  aria-label={title}
  tabindex="-1"
  onclick={(event) => event.stopPropagation()}
>
  <div
    class="flex min-h-full flex-col items-center gap-4 text-center"
    style="padding: calc(var(--safe-area-top) + 1rem) calc(var(--safe-area-right) + 1rem) calc(var(--safe-area-bottom) + 1rem) calc(var(--safe-area-left) + 1rem);"
  >
    <div class="my-auto flex flex-col items-center gap-2">
      <h1 class="text-xl font-semibold">{title}</h1>
      <p
        class={["leading-none font-semibold tabular-nums", time.length > 5 ? "text-[3.25rem]" : "text-[5rem]"]}
        role="timer"
        aria-label={kind === "finished" ? t("pomodoroOverlay.breakOvertime", time) : undefined}
      >{kind === "finished" ? `+${time}` : time}</p>
      {#if kind === "finished"}
        <!-- In the middle, away from where the last taps on the countdown's buttons land. -->
        <button
          type="button"
          class="mt-6 min-h-12 rounded-md bg-primary px-6 py-2 text-base font-medium text-primary-foreground"
          onclick={() => { void send({ kind: "advance" }); }}
        >{t("pomodoroOverlay.returnToFocus")}</button>
      {/if}
    </div>

    {#if request === "failed"}
      <Notice message={t("pomodoroOverlay.breakActionFailed")} copy={false} />
    {/if}

    {#if view.kind === "countdown"}
      {@const endTaps = view.endTaps}
      <div class="flex w-full max-w-sm flex-col gap-3">
        {#if view.canExtend}
          <button
            type="button"
            class="min-h-12 rounded-md border border-border bg-card px-4 py-2 text-base font-medium text-card-foreground"
            onclick={() => { void send({ kind: "extend_break", seconds: BREAK_EXTENSION_STEP_SECONDS }); }}
          >{t("pomodoroOverlay.extendBreakMinute")}</button>
        {/if}
        {#if endTaps !== null}
          <button
            type="button"
            class="flex min-h-12 touch-manipulation flex-wrap items-center justify-center gap-x-2 rounded-md px-4 py-2 text-base text-muted-foreground"
            onclick={() => tapEndBreak(endTaps)}
          >
            <span>{t("pomodoroOverlay.endBreak")}</span>
            {#if endTaps > 1}
              <span class="tabular-nums" aria-hidden={endTapCount > 0 ? "true" : undefined}>{t("pomodoroOverlay.endBreakTaps", endTapCount, endTaps)}</span>
            {/if}
          </button>
        {/if}
      </div>
    {/if}
  </div>
  <!-- The running time stays out of the live region, so a screen reader hears only state changes and tap progress. -->
  <p class="sr-only" role="status" aria-live="polite">{endProgress ?? title}</p>
</div>
