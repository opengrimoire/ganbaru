import { transitionWebviewLocalMedia, type WebviewLocalMedia } from "./local-media-state";
import {
  localMediaSeekTargetMs,
  normalizeLocalPlayableStartMs,
  type PlaybackSnapshot,
  type PlaybackStatus,
} from "$lib/music/playback";
import type { MusicSource } from "$lib/music/sources";
import { localMediaErrorCode, musicPlaybackErrorMessage, type MusicPlaybackErrorCode } from "$lib/music/playback-errors";

const PLAYABLE_START_KICK_MS = 650;
const PLAYABLE_START_NUDGE_MS = 1_000;
const PLAYABLE_START_MAX_NUDGES = 12;
/** Checks before a source that never decodes a frame fails, counted so a suspended device does not expire it. */
const PLAYABLE_START_MAX_CHECKS = 30;
const HAVE_CURRENT_DATA_READY_STATE = 2;

export function nextPlayableStartCandidateMs(
  currentMs: number,
  seekableStartMs: number,
  seekableEndCandidateMs: number,
): number {
  if (seekableStartMs > currentMs + 100) return seekableStartMs;
  if (seekableEndCandidateMs > currentMs + 100) return seekableEndCandidateMs;
  return currentMs + PLAYABLE_START_NUDGE_MS;
}

export function canNudgePlayableStart(
  readyState: number,
  kickCount: number,
): boolean {
  return readyState < HAVE_CURRENT_DATA_READY_STATE
    && kickCount < PLAYABLE_START_MAX_NUDGES;
}

export interface MusicWebviewLocalState {
  currentSource: MusicSource | null;
  playerError: string | null;
  muted: boolean;
  localMediaElement: HTMLMediaElement | null;
  localMedia: WebviewLocalMedia;
}

interface MusicWebviewLocalAdapterContext {
  state: MusicWebviewLocalState;
  /** What this window's decoder is doing. */
  playback: { snapshot: PlaybackSnapshot };
  effectiveVolume(): number;
  updateExternalControls(): void;
  persist(force?: boolean): Promise<void>;
}

export interface MusicWebviewLocalAdapter {
  register(element: HTMLMediaElement | null): void;
  prepare(resumeMs: number, playableStartMs: number): void;
  configure(): void;
  /** Asks the element to play and returns at once; the outcome is reported when the element settles it. */
  play(): void;
  pause(): void;
  stop(): void;
  seek(positionMs: number): void;
  applyVolume(): void;
  reset(): void;
  /** Reports an ended element whose `ended` event did not arrive. */
  reconcileEnded(): void;
  handleLoadedMetadata(event: Event): void;
  handleLoadedData(event: Event): void;
  handleTimeUpdate(event: Event): void;
  handlePlay(event: Event): void;
  handlePause(event: Event): void;
  handleEnded(event: Event): Promise<void>;
  handleError(event: Event): void;
}

/** Owns WebView local media events, volume, seeking, and playable-start recovery. */
export function createMusicWebviewLocalAdapter(
  context: MusicWebviewLocalAdapterContext,
): MusicWebviewLocalAdapter {
  const { state, playback } = context;
  let pendingResumeMs = 0;
  let playableStartMs = 0;
  let kickTimeoutId: number | null = null;
  let kickCount = 0;
  let startCheckCount = 0;
  /** Identifies the newest play request, so a superseded one cannot change the outcome. */
  let playRequest = 0;
  let ignoreNextPause = false;
  let isPauseSilenced = false;

  function register(element: HTMLMediaElement | null): void {
    if (state.localMediaElement === element) return;
    state.localMediaElement = element;
    if (element) configure();
  }

  function prepare(resumeMs: number, nextPlayableStartMs: number): void {
    pendingResumeMs = Math.max(0, resumeMs);
    playableStartMs = normalizeLocalPlayableStartMs(nextPlayableStartMs);
  }

  function effectiveElementVolume(): number {
    return isPauseSilenced ? 0 : context.effectiveVolume();
  }

  function applyVolume(): void {
    const element = state.localMediaElement;
    if (!element) return;
    const volume = effectiveElementVolume();
    element.muted = volume === 0;
    element.volume = volume;
  }

  function silence(element: HTMLMediaElement): void {
    isPauseSilenced = true;
    element.muted = true;
    element.volume = 0;
  }

  function restoreVolume(element: HTMLMediaElement): void {
    if (element !== state.localMediaElement) return;
    isPauseSilenced = false;
    applyVolume();
  }

  function scheduleVolumeRestore(element: HTMLMediaElement): void {
    if (typeof window === "undefined") return;
    const restoreIfPlaying = () => {
      if (!element.paused) restoreVolume(element);
    };
    window.setTimeout(restoreIfPlaying, 0);
    window.setTimeout(restoreIfPlaying, 150);
  }

  function rawDurationMs(element: HTMLMediaElement): number | null {
    return Number.isFinite(element.duration) && element.duration > 0
      ? Math.round(element.duration * 1_000)
      : null;
  }

  function positionMs(element: HTMLMediaElement): number {
    return Number.isFinite(element.currentTime) && element.currentTime > 0
      ? Math.round(element.currentTime * 1_000)
      : 0;
  }

  function snapshotFromElement(
    element: HTMLMediaElement,
    status: PlaybackStatus,
  ): PlaybackSnapshot {
    return {
      ...playback.snapshot,
      status,
      positionMs: positionMs(element),
      durationMs: rawDurationMs(element),
      rate: element.playbackRate,
      error: status === "error" ? playback.snapshot.error : null,
    };
  }

  function seekableStartMs(element: HTMLMediaElement): number | null {
    if (element.seekable.length === 0) return null;
    try {
      const start = element.seekable.start(0);
      return Number.isFinite(start) ? Math.round(start * 1_000) : null;
    } catch {
      return null;
    }
  }

  function seekableEndMs(element: HTMLMediaElement): number | null {
    if (element.seekable.length === 0) return null;
    try {
      const end = element.seekable.end(element.seekable.length - 1);
      return Number.isFinite(end) ? Math.round(end * 1_000) : null;
    } catch {
      return null;
    }
  }

  function seekElement(element: HTMLMediaElement, position: number): void {
    try {
      element.currentTime = localMediaSeekTargetMs(position, playableStartMs) / 1_000;
    } catch {
      pendingResumeMs = position;
    }
  }

  function updatePlayableStart(element: HTMLMediaElement): void {
    const startMs = normalizeLocalPlayableStartMs(seekableStartMs(element));
    if (startMs > 0 || playableStartMs === 0) playableStartMs = startMs;
  }

  function alignToPlayableStart(element: HTMLMediaElement): void {
    updatePlayableStart(element);
    if (playableStartMs > 0 && element.currentTime * 1_000 < playableStartMs) {
      seekElement(element, 0);
    }
  }

  function clearKick(): void {
    if (kickTimeoutId === null || typeof window === "undefined") return;
    window.clearTimeout(kickTimeoutId);
    kickTimeoutId = null;
  }

  function seekableEndCandidate(element: HTMLMediaElement): number {
    const durationMs = rawDurationMs(element);
    const endMs = seekableEndMs(element);
    if (durationMs === null || endMs === null) return 0;
    if (endMs <= 1_000 || endMs >= durationMs - 1_000) return 0;
    return normalizeLocalPlayableStartMs(endMs);
  }

  function nextStartCandidate(element: HTMLMediaElement): number {
    const currentMs = positionMs(element);
    const startMs = normalizeLocalPlayableStartMs(seekableStartMs(element));
    const endCandidate = seekableEndCandidate(element);
    return nextPlayableStartCandidateMs(currentMs, startMs, endCandidate);
  }

  function scheduleKick(element: HTMLMediaElement, resetCount = true): void {
    clearKick();
    if (resetCount) {
      kickCount = 0;
      startCheckCount = 0;
    }
    if (typeof window === "undefined") return;
    kickTimeoutId = window.setTimeout(() => {
      kickTimeoutId = null;
      if (element !== state.localMediaElement || element.paused) return;
      if (element.readyState >= HAVE_CURRENT_DATA_READY_STATE) return;
      startCheckCount += 1;
      if (startCheckCount >= PLAYABLE_START_MAX_CHECKS) {
        console.error("Local playback never decoded its first frame.");
        failPlayback("local-failed");
        return;
      }
      if (!canNudgePlayableStart(element.readyState, kickCount)) {
        scheduleKick(element, false);
        return;
      }
      const startMs = nextStartCandidate(element);
      if (startMs <= 0) return;
      kickCount += 1;
      playableStartMs = startMs;
      seekElement(element, startMs);
      void element.play().catch(() => null);
      playback.snapshot = snapshotFromElement(element, "playing");
      scheduleKick(element, false);
    }, PLAYABLE_START_KICK_MS);
  }

  function configure(): void {
    const element = state.localMediaElement;
    if (!element) return;
    playRequest += 1;
    ignoreNextPause = false;
    applyVolume();
    element.playbackRate = playback.snapshot.rate;
    element.load();
  }

  function play(): void {
    const element = state.localMediaElement;
    if (!element) {
      failPlayback("local-not-ready");
      return;
    }
    playRequest += 1;
    restoreVolume(element);
    element.playbackRate = playback.snapshot.rate;
    alignToPlayableStart(element);
    scheduleKick(element);
    // The element can leave this promise pending, so the caller must stay free to deliver a pause.
    void settlePlay(element, playRequest);
  }

  async function settlePlay(element: HTMLMediaElement, request: number): Promise<void> {
    try {
      await element.play();
    } catch (error) {
      // A pause, a new load, or a media error already reported its own outcome.
      if (!isCurrentPlay(element, request) || playback.snapshot.status === "error") return;
      console.error("Unable to start local playback.", error);
      failPlayback("local-play-rejected");
      return;
    }
    if (!isCurrentPlay(element, request) || element.paused) return;
    reportPlaying(element);
  }

  function isCurrentPlay(element: HTMLMediaElement, request: number): boolean {
    return request === playRequest && element === state.localMediaElement;
  }

  function reportPlaying(element: HTMLMediaElement): void {
    restoreVolume(element);
    scheduleVolumeRestore(element);
    playback.snapshot = snapshotFromElement(element, "playing");
    state.playerError = null;
    context.updateExternalControls();
    void context.persist();
  }

  /** Stops the element, shows a localized failure, and reports its stable code to the native session. */
  function failPlayback(code: MusicPlaybackErrorCode): void {
    playRequest += 1;
    clearKick();
    state.playerError = musicPlaybackErrorMessage(code);
    playback.snapshot = {
      ...playback.snapshot,
      status: "error",
      error: code,
    };
    state.localMediaElement?.pause();
    context.updateExternalControls();
    void context.persist(true);
  }

  function pause(): void {
    const element = state.localMediaElement;
    playRequest += 1;
    if (!element) return;
    silence(element);
    element.pause();
    playback.snapshot = snapshotFromElement(element, "paused");
    context.updateExternalControls();
  }

  function stop(): void {
    const element = state.localMediaElement;
    playRequest += 1;
    if (!element) {
      playback.snapshot = { ...playback.snapshot, status: "idle", positionMs: 0 };
      return;
    }
    ignoreNextPause = true;
    silence(element);
    element.pause();
    seekElement(element, 0);
    playback.snapshot = snapshotFromElement(element, "idle");
    context.updateExternalControls();
  }

  function seek(position: number): void {
    const element = state.localMediaElement;
    if (!element) {
      playback.snapshot = { ...playback.snapshot, positionMs: position };
      return;
    }
    seekElement(element, position);
    playback.snapshot = snapshotFromElement(element, playback.snapshot.status);
  }

  function elementFromEvent(event: Event): HTMLMediaElement | null {
    if (!(event.currentTarget instanceof HTMLMediaElement)) return null;
    return event.currentTarget === state.localMediaElement ? event.currentTarget : null;
  }

  function handleLoadedMetadata(event: Event): void {
    const element = elementFromEvent(event);
    if (!element || state.currentSource?.kind !== "local-file") return;
    updatePlayableStart(element);
    const durationMs = rawDurationMs(element);
    const resumeMs = durationMs === null
      ? pendingResumeMs
      : Math.min(pendingResumeMs, durationMs);
    pendingResumeMs = 0;
    if (resumeMs > 0 || playableStartMs > 0) seekElement(element, resumeMs);
    playback.snapshot = snapshotFromElement(
      element,
      playback.snapshot.status === "loading" ? "ready" : playback.snapshot.status,
    );
    state.playerError = null;
    context.updateExternalControls();
    void context.persist(true);
  }

  function handleLoadedData(event: Event): void {
    const element = elementFromEvent(event);
    if (!element || state.currentSource?.kind !== "local-file") return;
    updatePlayableStart(element);
    alignToPlayableStart(element);
    kickCount = 0;
    state.localMedia = transitionWebviewLocalMedia(state.localMedia, { type: "videoReady" });
  }

  function handleTimeUpdate(event: Event): void {
    const element = elementFromEvent(event);
    if (!element || state.currentSource?.kind !== "local-file") return;
    playback.snapshot = snapshotFromElement(element, playback.snapshot.status);
    void context.persist();
  }

  function handlePlay(event: Event): void {
    const element = elementFromEvent(event);
    // The event is queued, so a pause may already have followed it.
    if (!element || element.paused || state.currentSource?.kind !== "local-file") return;
    scheduleKick(element);
    reportPlaying(element);
  }

  function handlePause(event: Event): void {
    const element = elementFromEvent(event);
    if (!element || state.currentSource?.kind !== "local-file") return;
    if (ignoreNextPause) {
      ignoreNextPause = false;
      return;
    }
    // The event is queued, so playback may already have resumed after it.
    if (!element.paused || element.ended) return;
    if (playback.snapshot.status === "idle" || playback.snapshot.status === "error") return;
    playback.snapshot = snapshotFromElement(element, "paused");
    context.updateExternalControls();
    void context.persist();
  }

  async function handleEnded(event: Event): Promise<void> {
    const element = elementFromEvent(event);
    if (!element || state.currentSource?.kind !== "local-file") return;
    await reportEnded(element);
  }

  async function reportEnded(element: HTMLMediaElement): Promise<void> {
    playback.snapshot = snapshotFromElement(element, "ended");
    context.updateExternalControls();
    await context.persist(true);
  }

  function reconcileEnded(): void {
    const element = state.localMediaElement;
    if (!element?.ended || playback.snapshot.status !== "playing" || state.currentSource?.kind !== "local-file") return;
    void reportEnded(element);
  }

  function handleError(event: Event): void {
    const element = elementFromEvent(event);
    if (!element || state.currentSource?.kind !== "local-file") return;
    clearKick();
    const code = localMediaErrorCode(element.error?.code);
    state.playerError = musicPlaybackErrorMessage(code);
    playback.snapshot = {
      ...snapshotFromElement(element, "error"),
      error: code,
    };
    context.updateExternalControls();
    void context.persist(true);
  }

  function reset(): void {
    const element = state.localMediaElement;
    playRequest += 1;
    if (element) {
      ignoreNextPause = true;
      silence(element);
      element.pause();
      element.removeAttribute("src");
      element.load();
    }
    isPauseSilenced = false;
    state.localMedia = transitionWebviewLocalMedia(state.localMedia, { type: "reset" });
    clearKick();
    kickCount = 0;
    startCheckCount = 0;
    pendingResumeMs = 0;
    playableStartMs = 0;
  }

  return {
    register,
    prepare,
    configure,
    play,
    pause,
    stop,
    seek,
    applyVolume,
    reset,
    reconcileEnded,
    handleLoadedMetadata,
    handleLoadedData,
    handleTimeUpdate,
    handlePlay,
    handlePause,
    handleEnded,
    handleError,
  };
}
