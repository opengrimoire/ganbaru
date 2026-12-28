<script lang="ts">
  import PauseIcon from "@lucide/svelte/icons/pause";
  import PlayIcon from "@lucide/svelte/icons/play";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import Square from "@lucide/svelte/icons/square";
  import Loading from "$lib/components/ui/Loading.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { FocusOtherDeviceActivity } from "$lib/pomodoro/device-activity";
  import { focusActivityDeviceName, focusActivityLine } from "$lib/pomodoro/device-activity-text";
  import {
    remoteFocusError,
    remoteFocusIntents,
    remoteFocusLabel,
    remoteFocusProgress,
    type RemoteFocusIntent,
    type RemoteFocusSend,
  } from "$lib/pomodoro/remote-control";

  /** The run open on another device, with the controls that ask that device to change it. */
  let {
    activity,
    send,
    busy,
    itemClass,
    iconSize,
    iconStrokeWidth,
    onRequest,
  }: {
    activity: FocusOtherDeviceActivity;
    /** The hand-over of the last press in the menu, for any device. */
    send: RemoteFocusSend;
    /** Whether a request still waits for any device. */
    busy: boolean;
    itemClass: string;
    iconSize: number;
    iconStrokeWidth: number;
    onRequest: (activity: FocusOtherDeviceActivity, intent: RemoteFocusIntent) => void;
  } = $props();

  const { t } = getLocalization();
  const line = $derived(focusActivityLine(t, activity));
  const intents = $derived(remoteFocusIntents(activity));
  const progress = $derived(remoteFocusProgress(activity, send));
  const error = $derived(remoteFocusError(t, activity, progress));
  /** A failed request can repeat only while the run still accepts it. */
  const retryIntent = $derived(
    progress.phase === "failed" ? intents.find((intent) => intent === progress.intent) ?? null : null,
  );
</script>

<div role="group" aria-label={line}>
  <p class="px-2 py-1.5 text-panel-detail text-muted-foreground" data-focus-activity>{line}</p>
  {#each intents as intent (intent)}
    <button
      type="button"
      onclick={() => onRequest(activity, intent)}
      disabled={busy}
      class={itemClass}
      data-remote-focus={intent}
    >
      <span>{remoteFocusLabel(t, intent)}</span>
      {#if progress.phase === "pending" && progress.intent === intent}
        <Loading
          layout="inline"
          label={t("pomodoroNotification.activityWaiting", focusActivityDeviceName(t, activity))}
          delay={0}
          class="shrink-0"
        />
      {:else if intent === "pause"}
        <PauseIcon class="shrink-0 opacity-70" size={iconSize} strokeWidth={iconStrokeWidth} />
      {:else if intent === "stop"}
        <Square class="shrink-0 opacity-70" size={iconSize} strokeWidth={iconStrokeWidth} />
      {:else}
        <PlayIcon class="shrink-0 opacity-70" size={iconSize} strokeWidth={iconStrokeWidth} />
      {/if}
    </button>
  {/each}
  {#if error !== null}
    <p role="alert" class="px-2 py-1 text-panel-detail text-destructive">{error}</p>
    {#if retryIntent !== null}
      <button
        type="button"
        onclick={() => onRequest(activity, retryIntent)}
        disabled={busy}
        class={itemClass}
        data-remote-focus-retry
      >
        <span>{t("common.retry")}</span>
        <RotateCcw class="shrink-0 opacity-70" size={iconSize} strokeWidth={iconStrokeWidth} />
      </button>
    {/if}
  {/if}
</div>
