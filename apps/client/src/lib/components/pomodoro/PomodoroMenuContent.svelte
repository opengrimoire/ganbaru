<script lang="ts">
  import ClockPlus from "@lucide/svelte/icons/clock-plus";
  import Coffee from "@lucide/svelte/icons/coffee";
  import EighthNotes from "@lucide/svelte/icons/eighth-notes";
  import PauseIcon from "@lucide/svelte/icons/pause";
  import PlayIcon from "@lucide/svelte/icons/play";
  import SkipBack from "@lucide/svelte/icons/skip-back";
  import SkipForward from "@lucide/svelte/icons/skip-forward";
  import Square from "@lucide/svelte/icons/square";
  import { onMount } from "svelte";
  import { requestRemoteFocusControl } from "$lib/api/focus-device-activity";
  import PomodoroMenuVolume, { POMODORO_MENU_VOLUME_STEP } from "$lib/components/pomodoro/PomodoroMenuVolume.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { PlaybackStatus } from "$lib/music/playback";
  import type { FocusOtherDeviceActivity } from "$lib/pomodoro/device-activity";
  import { FOCUS_EXTENSION_SECONDS } from "$lib/pomodoro/native-focus";
  import {
    remoteFocusBusy,
    remoteFocusDeadline,
    remoteFocusError,
    remoteFocusProgress,
    remoteFocusRequest,
    type RemoteFocusIntent,
    type RemoteFocusSend,
  } from "$lib/pomodoro/remote-control";
  import { focusActivityDeviceName, onSessionDevice } from "$lib/pomodoro/session-text";
  import {
    focusSessionBreakFinished,
    formatFocusSessionTime,
    NO_FOCUS_SESSION_ACTIONS,
    type FocusSessionAction,
    type LocalFocusCommand,
  } from "$lib/pomodoro/session-view";
  import { getFocusSession } from "$lib/stores/focus-session.svelte";
  import { getMusicPlayer } from "$lib/stores/music-player.svelte";
  import { getPomodoro } from "$lib/stores/pomodoro.svelte";

  /**
   * The one session, whichever device runs it, with its controls. Due Calendar sessions start on their own on every
   * platform, so the menu never starts one.
   */
  let {
    onDismiss,
    onOpenMusic,
  }: {
    onDismiss: () => void;
    /** Opens Music; the menu offers its playback controls only when given. */
    onOpenMusic?: () => void;
  } = $props();

  const pomodoro = getPomodoro();
  const session = getFocusSession();
  const musicPlayer = getMusicPlayer();
  const { t } = getLocalization();
  let remoteSend = $state<RemoteFocusSend>({ phase: "idle" });
  const remoteBusy = $derived(remoteFocusBusy(session.activities, remoteSend));
  const remoteDeadline = $derived(remoteFocusDeadline(session.activities));
  /** Lets the native owner end an unanswered request before the menu reads its outcome. */
  const REMOTE_DEADLINE_GRACE_MS = 250;
  const MENU_ICON_SIZE = 14;
  const MENU_ICON_STROKE_WIDTH = 1.5;

  const view = $derived(session.view);
  const actions = $derived(view.kind === "session" ? view.actions : NO_FOCUS_SESSION_ACTIONS);
  /** The run of another device, when that is the session on show. */
  const remoteActivity = $derived(view.kind === "session" && view.source.kind === "remote" ? view.source.activity : null);
  const resumes = $derived(view.kind === "session" && view.mode !== "running");
  const startsFocus = $derived(view.kind === "session" && view.phase !== "focus");
  const statusText = $derived.by(() => {
    if (view.kind === "none") return t("titleBar.pomodoro.noActiveSession");
    return onSessionDevice(t, view, focusSessionBreakFinished(view)
      ? t("pomodoroNotification.breakCompleteTitle")
      : t("titleBar.pomodoro.left", formatFocusSessionTime(view.remainingSeconds)));
  });
  /** What the status line shows about the last request in place of the time. */
  const remoteNotice = $derived.by(() => {
    if (!remoteActivity) return null;
    const progress = remoteFocusProgress(remoteActivity, remoteSend);
    if (progress.phase === "pending") {
      return { kind: "waiting", text: t("pomodoroNotification.activityWaiting", focusActivityDeviceName(t, remoteActivity)) } as const;
    }
    if (progress.phase === "none") return null;
    // A failure matters only while the session still accepts the same request.
    const retry = Object.values(actions).find((action) => action.kind === "remote" && action.intent === progress.intent);
    const text = remoteFocusError(t, remoteActivity, progress);
    return retry && text !== null ? { kind: "failed", text, retry } as const : null;
  });
  const musicStatusText = $derived.by(() => {
    const title = musicPlayer.currentSource ? musicPlayer.loadedTitle.trim() : "";
    if (title) return title;
    if (musicPlayer.currentSource || musicPlayer.snapshot.status !== "idle") {
      return musicStatusLabel(musicPlayer.snapshot.status);
    }
    return t("titleBar.music.noMusicLoaded");
  });
  /** A loading source with no title yet shows a spinner in the status slot instead of a status word. */
  const musicStatusLoading = $derived(
    musicPlayer.snapshot.status === "loading"
      && !(musicPlayer.currentSource && musicPlayer.loadedTitle.trim()),
  );
  const canPlayPauseMusic = $derived(Boolean(musicPlayer.currentSource) && !musicPlayer.isBusy);
  const musicPlayPauseLabel = $derived(
    musicPlayer.isPlaying ? t("titleBar.music.pause") : t("titleBar.music.play"),
  );

  function musicStatusLabel(status: PlaybackStatus): string {
    switch (status) {
      case "playing": return t("titleBar.music.status.playing");
      case "paused": return t("titleBar.music.status.paused");
      case "loading": return t("titleBar.music.status.loading");
      case "ready": return t("titleBar.music.status.ready");
      case "ended": return t("titleBar.music.status.ended");
      case "error": return t("titleBar.music.status.error");
      case "idle": return t("titleBar.music.status.idle");
    }
  }

  /** Row styling shared by every action; disabled rows take the shared disabled color from `menu-item`. */
  const MENU_ITEM_CLASS = "menu-item justify-between gap-4 whitespace-nowrap";

  function snappedVolume(value: number): number {
    if (!Number.isFinite(value)) return musicPlayer.volumeControlValue;
    return Number((Math.round(value / POMODORO_MENU_VOLUME_STEP) * POMODORO_MENU_VOLUME_STEP).toFixed(2));
  }

  function setVolume(value: number): void {
    void musicPlayer.setVolume(snappedVolume(value));
  }

  function openMusic(): void {
    onDismiss();
    onOpenMusic?.();
  }

  function runLocal(command: LocalFocusCommand): void {
    switch (command) {
      case "pause": return pomodoro.pause();
      case "resume": return pomodoro.start();
      case "extend_focus": return pomodoro.addFocusTime();
      case "advance": return pomodoro.skip();
      case "stop": return pomodoro.stop();
    }
  }

  /** A change here applies at once, while one on another device keeps the menu open to show the answer. */
  function press(action: FocusSessionAction): void {
    if (action.kind === "local") {
      runLocal(action.command);
      onDismiss();
    } else if (action.kind === "take_over") {
      session.takeOver(action.runId, action.step)
        .catch((error: unknown) => console.warn("Failed to continue the Focus run of another device:", error));
      onDismiss();
    } else if (action.kind === "remote" && remoteActivity) {
      void requestRemoteControl(remoteActivity, action.intent);
    }
  }

  function actionDisabled(action: FocusSessionAction): boolean {
    return action.kind === "unavailable" || (action.kind === "remote" && remoteBusy);
  }

  /** The native owner follows the request once it is sent, so the menu only holds the hand-over. */
  async function requestRemoteControl(activity: FocusOtherDeviceActivity, intent: RemoteFocusIntent): Promise<void> {
    const request = remoteFocusRequest(activity, intent);
    if (request === null || remoteBusy) return;
    remoteSend = { phase: "sending", request };
    try {
      await requestRemoteFocusControl(request);
    } catch (error) {
      console.warn("Failed to ask another device to change its Focus run:", error);
      remoteSend = { phase: "failed", request };
      return;
    }
    await session.refresh();
    remoteSend = { phase: "idle" };
  }

  /** A request that nobody answers brings no sync notice, so its end needs its own read. */
  $effect(() => {
    if (remoteDeadline === null) return;
    const delay = Math.max(0, remoteDeadline - Date.now()) + REMOTE_DEADLINE_GRACE_MS;
    const timer = setTimeout(() => { void session.refresh(); }, delay);
    return () => clearTimeout(timer);
  });

  onMount(() => session.follow());
</script>

<div class="menu-label flex items-center justify-between gap-2 tabular-nums" data-focus-session-status>
  {#if remoteNotice?.kind === "waiting"}
    <Loading layout="inline" showLabel label={remoteNotice.text} delay={0} />
  {:else if remoteNotice}
    <span role="alert" class="text-destructive">{remoteNotice.text}</span>
    <button type="button" onclick={() => press(remoteNotice.retry)} disabled={remoteBusy} class="row-text-action">
      {t("common.retry")}
    </button>
  {:else}
    {statusText}
  {/if}
</div>

<button
  type="button"
  onclick={() => press(actions.pauseResume)}
  disabled={actionDisabled(actions.pauseResume)}
  class={MENU_ITEM_CLASS}
>
  <span>{resumes ? t("titleBar.pomodoro.resumeFocus") : t("titleBar.pomodoro.pauseFocus")}</span>
  {#if resumes}
    <PlayIcon class="shrink-0 opacity-70" size={MENU_ICON_SIZE} strokeWidth={MENU_ICON_STROKE_WIDTH} />
  {:else}
    <PauseIcon class="shrink-0 opacity-70" size={MENU_ICON_SIZE} strokeWidth={MENU_ICON_STROKE_WIDTH} />
  {/if}
</button>

<button
  type="button"
  onclick={() => press(actions.extendFocus)}
  disabled={actionDisabled(actions.extendFocus)}
  class={MENU_ITEM_CLASS}
>
  <span>{t("titleBar.pomodoro.extendFocusMinutes", FOCUS_EXTENSION_SECONDS / 60)}</span>
  <ClockPlus class="shrink-0 opacity-70" size={MENU_ICON_SIZE} strokeWidth={MENU_ICON_STROKE_WIDTH} />
</button>

<button
  type="button"
  onclick={() => press(actions.changePhase)}
  disabled={actionDisabled(actions.changePhase)}
  class={MENU_ITEM_CLASS}
>
  <span>{startsFocus ? t("titleBar.pomodoro.startFocusNow") : t("titleBar.pomodoro.goToBreakNow")}</span>
  {#if startsFocus}
    <PlayIcon class="shrink-0 opacity-70" size={MENU_ICON_SIZE} strokeWidth={MENU_ICON_STROKE_WIDTH} />
  {:else}
    <Coffee class="shrink-0 opacity-70" size={MENU_ICON_SIZE} strokeWidth={MENU_ICON_STROKE_WIDTH} />
  {/if}
</button>

<button
  type="button"
  onclick={() => press(actions.stop)}
  disabled={actionDisabled(actions.stop)}
  class={MENU_ITEM_CLASS}
>
  <span>{t("focusDialog.stopSession")}</span>
  <Square class="shrink-0 opacity-70" size={MENU_ICON_SIZE} strokeWidth={MENU_ICON_STROKE_WIDTH} />
</button>

{#if onOpenMusic}
  <div role="separator" class="menu-separator"></div>
  <div class="menu-label">
    <span class="block truncate">{#if musicStatusLoading}<Loading layout="inline" label={t("titleBar.music.status.loading")} />{:else}{musicStatusText}{/if}</span>
  </div>
  <button
    type="button"
    onclick={() => { void musicPlayer.togglePlay(); onDismiss(); }}
    disabled={!canPlayPauseMusic}
    class={MENU_ITEM_CLASS}
  >
    <span>{musicPlayPauseLabel}</span>
    {#if musicPlayer.isPlaying}
      <PauseIcon class="shrink-0 opacity-70" size={MENU_ICON_SIZE} strokeWidth={MENU_ICON_STROKE_WIDTH} />
    {:else}
      <PlayIcon class="shrink-0 opacity-70" size={MENU_ICON_SIZE} strokeWidth={MENU_ICON_STROKE_WIDTH} />
    {/if}
  </button>
  <button
    type="button"
    onclick={() => { void musicPlayer.playPreviousTrack(); onDismiss(); }}
    disabled={!musicPlayer.canPlayPreviousTrack}
    class={MENU_ITEM_CLASS}
  >
    <span>{t("titleBar.music.previous")}</span>
    <SkipBack class="shrink-0 opacity-70" size={MENU_ICON_SIZE} strokeWidth={MENU_ICON_STROKE_WIDTH} />
  </button>
  <button
    type="button"
    onclick={() => { void musicPlayer.playNextTrack(); onDismiss(); }}
    disabled={!musicPlayer.canPlayNextTrack}
    class={MENU_ITEM_CLASS}
  >
    <span>{t("titleBar.music.next")}</span>
    <SkipForward class="shrink-0 opacity-70" size={MENU_ICON_SIZE} strokeWidth={MENU_ICON_STROKE_WIDTH} />
  </button>
  <PomodoroMenuVolume value={musicPlayer.volumeControlValue} max={musicPlayer.volumeMax} onchange={setVolume} />
  <button type="button" onclick={openMusic} class={MENU_ITEM_CLASS}>
    <span>{t("titleBar.music.open")}</span>
    <EighthNotes class="shrink-0 opacity-70" size={MENU_ICON_SIZE} strokeWidth={MENU_ICON_STROKE_WIDTH} />
  </button>
{/if}
