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
  import { readFocusDeviceActivity, requestRemoteFocusControl } from "$lib/api/focus-device-activity";
  import { listenSyncApplied } from "$lib/api/sync";
  import PomodoroMenuDevice from "$lib/components/pomodoro/PomodoroMenuDevice.svelte";
  import PomodoroMenuVolume, { POMODORO_MENU_VOLUME_STEP } from "$lib/components/pomodoro/PomodoroMenuVolume.svelte";
  import Loading from "$lib/components/ui/Loading.svelte";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import type { PlaybackStatus } from "$lib/music/playback";
  import { focusActivityChanged, type FocusOtherDeviceActivity } from "$lib/pomodoro/device-activity";
  import { newestFocusActivities } from "$lib/pomodoro/device-activity-text";
  import {
    remoteFocusBusy,
    remoteFocusDeadline,
    remoteFocusRequest,
    type RemoteFocusIntent,
    type RemoteFocusSend,
  } from "$lib/pomodoro/remote-control";
  import { getMusicPlayer } from "$lib/stores/music-player.svelte";
  import { getPomodoro } from "$lib/stores/pomodoro.svelte";

  /** Due Calendar sessions start on their own on every platform, so the menu only controls a run. */
  let {
    onDismiss,
    onOpenMusic,
  }: {
    onDismiss: () => void;
    /** Opens Music; the menu offers its playback controls only when given. */
    onOpenMusic?: () => void;
  } = $props();

  const pomodoro = getPomodoro();
  const musicPlayer = getMusicPlayer();
  const { t } = getLocalization();
  let otherActivity = $state<FocusOtherDeviceActivity[]>([]);
  let remoteSend = $state<RemoteFocusSend>({ phase: "idle" });
  const deviceActivities = $derived(newestFocusActivities(otherActivity));
  const remoteBusy = $derived(remoteFocusBusy(deviceActivities, remoteSend));
  const remoteDeadline = $derived(remoteFocusDeadline(deviceActivities));
  /** Lets the native owner end an unanswered request before the menu reads its outcome. */
  const REMOTE_DEADLINE_GRACE_MS = 250;
  const MENU_ICON_SIZE = 14;
  const MENU_ICON_STROKE_WIDTH = 1.5;

  const isActive = $derived(pomodoro.isActive);
  const pauseResumeLabel = $derived(
    isActive && !pomodoro.isRunning
      ? t("titleBar.pomodoro.resumeFocus")
      : t("titleBar.pomodoro.pauseFocus"),
  );
  const phaseAdvanceLabel = $derived(
    isActive
      ? pomodoro.phase === "focus"
        ? t("titleBar.pomodoro.goToBreakNow")
        : t("titleBar.pomodoro.startFocusNow")
      : t("titleBar.pomodoro.goToBreakNow"),
  );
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

  let activityReadSequence = 0;

  /**
   * Read what other enrolled devices are focusing on; a failed read shows no activity.
   * Only the newest read applies, so an older read that resolves late cannot restore stale activity.
   */
  async function refreshActivity(): Promise<void> {
    const sequence = ++activityReadSequence;
    let next: FocusOtherDeviceActivity[];
    try {
      next = await readFocusDeviceActivity();
    } catch (error) {
      console.warn("Failed to read Focus activity of other devices:", error);
      next = [];
    }
    if (sequence === activityReadSequence) otherActivity = next;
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
    await refreshActivity();
    remoteSend = { phase: "idle" };
  }

  /** A request that nobody answers brings no sync notice, so its end needs its own read. */
  $effect(() => {
    if (remoteDeadline === null) return;
    const delay = Math.max(0, remoteDeadline - Date.now()) + REMOTE_DEADLINE_GRACE_MS;
    const timer = setTimeout(() => { void refreshActivity(); }, delay);
    return () => clearTimeout(timer);
  });

  onMount(() => {
    void refreshActivity();
    let disposed = false;
    let stopListening: (() => void) | null = null;
    listenSyncApplied((tables) => {
      if (focusActivityChanged(tables)) void refreshActivity();
    })
      .then((stop) => {
        if (disposed) stop();
        else stopListening = stop;
      })
      .catch((error: unknown) => console.warn("Failed to follow Focus activity of other devices:", error));
    return () => {
      disposed = true;
      stopListening?.();
    };
  });
</script>

{#each deviceActivities as activity (activity.device.deviceId)}
  <PomodoroMenuDevice
    {activity}
    send={remoteSend}
    busy={remoteBusy}
    itemClass={MENU_ITEM_CLASS}
    iconSize={MENU_ICON_SIZE}
    iconStrokeWidth={MENU_ICON_STROKE_WIDTH}
    onRequest={(target, intent) => { void requestRemoteControl(target, intent); }}
  />
  <div role="separator" class="menu-separator"></div>
{/each}

{#if isActive}
  <div class="menu-label tabular-nums">
    {pomodoro.phase !== "focus" && pomodoro.remainingSeconds === 0
      ? t("pomodoroNotification.breakCompleteTitle")
      : t("titleBar.pomodoro.left", pomodoro.formattedTime)}
  </div>
{:else}
  <div class="menu-label">
    {t("titleBar.pomodoro.noActiveSession")}
  </div>
{/if}

<button
  type="button"
  onclick={() => {
    if (pomodoro.isRunning) pomodoro.pause();
    else pomodoro.start();
    onDismiss();
  }}
  disabled={!pomodoro.canPauseResume}
  class={MENU_ITEM_CLASS}
>
  <span>{pauseResumeLabel}</span>
  {#if isActive && !pomodoro.isRunning}
    <PlayIcon class="shrink-0 opacity-70" size={MENU_ICON_SIZE} strokeWidth={MENU_ICON_STROKE_WIDTH} />
  {:else}
    <PauseIcon class="shrink-0 opacity-70" size={MENU_ICON_SIZE} strokeWidth={MENU_ICON_STROKE_WIDTH} />
  {/if}
</button>

<button
  type="button"
  onclick={() => { pomodoro.addFocusTime(); onDismiss(); }}
  disabled={!pomodoro.canAddFocusTime}
  class={MENU_ITEM_CLASS}
>
  <span>{t("titleBar.pomodoro.extendFocusMinutes", 3)}</span>
  <ClockPlus class="shrink-0 opacity-70" size={MENU_ICON_SIZE} strokeWidth={MENU_ICON_STROKE_WIDTH} />
</button>

<button
  type="button"
  onclick={() => { pomodoro.skip(); onDismiss(); }}
  disabled={!isActive}
  class={MENU_ITEM_CLASS}
>
  <span>{phaseAdvanceLabel}</span>
  {#if pomodoro.phase === "focus" || !isActive}
    <Coffee class="shrink-0 opacity-70" size={MENU_ICON_SIZE} strokeWidth={MENU_ICON_STROKE_WIDTH} />
  {:else}
    <PlayIcon class="shrink-0 opacity-70" size={MENU_ICON_SIZE} strokeWidth={MENU_ICON_STROKE_WIDTH} />
  {/if}
</button>

<button
  type="button"
  onclick={() => { pomodoro.stop(); onDismiss(); }}
  disabled={!isActive}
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
