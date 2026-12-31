<!--
  @component
  One voice recording of a note as a row with play and pause, a seek bar, the time, transcribe, and delete. The audio is
  read from the vault on the first play, and only one recording plays at a time.
-->
<script module lang="ts">
  /** Pauses the recording that plays now, so starting another one stops it. */
  let pauseCurrent: (() => void) | null = null;
</script>

<script lang="ts">
  import Captions from "@lucide/svelte/icons/captions";
  import CirclePause from "@lucide/svelte/icons/circle-pause";
  import CirclePlay from "@lucide/svelte/icons/circle-play";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import Square from "@lucide/svelte/icons/square";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import X from "@lucide/svelte/icons/x";
  import { onDestroy } from "svelte";
  import { transcribeRecording } from "$lib/api/dictation";
  import { QuickNoteRecordingError, readQuickNoteRecording } from "$lib/api/quick-notes";
  import ProgressBar from "$lib/components/ui/ProgressBar.svelte";
  import { dictationFailureOf, type DictationFailure } from "$lib/dictation/types";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { formatPlaybackTime } from "$lib/music/playback";
  import { transcriptText } from "$lib/quick-notes/transcript";
  import type { QuickNoteRecording } from "$lib/quick-notes/types";
  import { getDictation } from "$lib/stores/dictation.svelte";

  let {
    recording,
    label,
    mobileLayout = false,
    onTranscript,
    onRemove,
  }: {
    recording: QuickNoteRecording;
    /** Accessible name of the row, which tells recordings of one note apart. */
    label: string;
    mobileLayout?: boolean;
    /** Takes the text spoken in the recording; read-only notes leave it out. */
    onTranscript?: (text: string) => void;
    /** Deletes the recording from the note; read-only notes leave it out. */
    onRemove?: () => void;
  } = $props();

  const { t } = getLocalization();

  /** The audio of this row: not read yet, being read, ready to play, or failed to read. */
  type Source =
    | { kind: "idle" }
    | { kind: "loading"; token: symbol }
    | { kind: "ready"; audio: HTMLAudioElement; url: string }
    | { kind: "failed"; unavailable: boolean };

  /** The transcription of this row. A stopped one goes back to idle. */
  type Transcription =
    | { kind: "idle" }
    | { kind: "running"; control: AbortController; seconds: number }
    | { kind: "failed"; reason: DictationFailure | "no_speech" };

  let transcription = $state.raw<Transcription>({ kind: "idle" });
  let source = $state.raw<Source>({ kind: "idle" });
  let playing = $state(false);
  let positionMs = $state(0);
  let frame: number | null = null;
  let destroyed = false;

  const durationMs = $derived(recording.durationMs);
  const progress = $derived(durationMs > 0 ? Math.min(1, positionMs / durationMs) : 0);
  const started = $derived(playing || positionMs > 0);
  const buttonClass = $derived(mobileLayout
    ? "flex size-11 shrink-0 items-center justify-center rounded-full transition-colors active:bg-current/15 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-current disabled:opacity-40"
    : "flex size-8 shrink-0 items-center justify-center rounded-full transition-colors hover:bg-current/10 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-current disabled:opacity-40");

  function followPosition(): void {
    if (source.kind !== "ready") return;
    positionMs = Math.min(durationMs, source.audio.currentTime * 1000);
    frame = playing ? requestAnimationFrame(followPosition) : null;
  }

  function stopFollowing(): void {
    if (frame !== null) cancelAnimationFrame(frame);
    frame = null;
  }

  function pause(): void {
    if (source.kind === "ready") source.audio.pause();
  }

  function createAudio(url: string): HTMLAudioElement {
    const audio = new Audio();
    audio.preload = "auto";
    audio.addEventListener("play", () => {
      if (pauseCurrent !== pause) pauseCurrent?.();
      pauseCurrent = pause;
      playing = true;
      stopFollowing();
      followPosition();
    });
    audio.addEventListener("pause", () => {
      playing = false;
      if (pauseCurrent === pause) pauseCurrent = null;
      stopFollowing();
      positionMs = Math.min(durationMs, audio.currentTime * 1000);
    });
    audio.addEventListener("ended", () => {
      playing = false;
      stopFollowing();
      positionMs = 0;
      audio.currentTime = 0;
    });
    audio.src = url;
    return audio;
  }

  async function load(): Promise<HTMLAudioElement | null> {
    if (source.kind === "ready") return source.audio;
    if (source.kind === "loading") return null;
    const token = Symbol("recording load");
    source = { kind: "loading", token };
    try {
      const bytes = await readQuickNoteRecording(recording);
      const url = URL.createObjectURL(new Blob([bytes], { type: recording.contentType }));
      if (destroyed || source.kind !== "loading" || source.token !== token) {
        URL.revokeObjectURL(url);
        return null;
      }
      const audio = createAudio(url);
      source = { kind: "ready", audio, url };
      return audio;
    } catch (error: unknown) {
      console.warn("quick note recording could not be read", error);
      if (!destroyed && source.kind === "loading" && source.token === token) {
        source = {
          kind: "failed",
          unavailable: error instanceof QuickNoteRecordingError && error.code === "unavailable",
        };
      }
      return null;
    }
  }

  async function play(): Promise<void> {
    if (source.kind === "failed") source = { kind: "idle" };
    const audio = await load();
    if (!audio || destroyed) return;
    if (positionMs >= durationMs) audio.currentTime = 0;
    try {
      await audio.play();
    } catch (error: unknown) {
      if (error instanceof DOMException && error.name === "AbortError") return;
      console.warn("quick note recording could not be played", error);
      source = { kind: "failed", unavailable: false };
    }
  }

  function toggle(): void {
    if (playing) pause();
    else void play();
  }

  async function seek(event: Event): Promise<void> {
    if (!(event.currentTarget instanceof HTMLInputElement)) return;
    const next = Number(event.currentTarget.value);
    if (!Number.isFinite(next)) return;
    positionMs = next;
    const audio = await load();
    if (audio) audio.currentTime = next / 1000;
  }

  async function transcribe(): Promise<void> {
    if (transcription.kind === "running") return;
    const control = new AbortController();
    const current = (): boolean => transcription.kind === "running" && transcription.control === control;
    transcription = { kind: "running", control, seconds: 0 };
    try {
      const words = await transcribeRecording(recording, getDictation().recordingCandidates(), (seconds) => {
        if (current()) transcription = { kind: "running", control, seconds };
      }, control.signal);
      if (!current()) return;
      const text = transcriptText(words);
      if (text === "") {
        transcription = { kind: "failed", reason: "no_speech" };
        return;
      }
      transcription = { kind: "idle" };
      onTranscript?.(text);
    } catch (error: unknown) {
      if (!current()) return;
      if (error instanceof DOMException && error.name === "AbortError") {
        transcription = { kind: "idle" };
        return;
      }
      console.warn("quick note recording could not be transcribed", error);
      transcription = { kind: "failed", reason: dictationFailureOf(error) };
    }
  }

  function stopTranscribing(): void {
    if (transcription.kind !== "running") return;
    const { control } = transcription;
    transcription = { kind: "idle" };
    control.abort();
  }

  function transcriptionFailure(reason: DictationFailure | "no_speech"): string {
    switch (reason) {
      case "no_speech": return t("quickNotes.recordings.noSpeech");
      case "unavailable": return t("dictation.failure.unavailable");
      case "recording_unavailable": return t("quickNotes.recordings.unavailable");
      default: return t("quickNotes.recordings.transcribeFailed");
    }
  }

  onDestroy(() => {
    destroyed = true;
    stopTranscribing();
    stopFollowing();
    if (source.kind === "ready") {
      source.audio.pause();
      source.audio.removeAttribute("src");
      source.audio.load();
      URL.revokeObjectURL(source.url);
    }
    if (pauseCurrent === pause) pauseCurrent = null;
  });
</script>

<div class={["quick-note-recording rounded-2xl bg-current/10", mobileLayout ? "px-1 py-1" : "px-1.5 py-1"]} role="group" aria-label={label}>
  <div class={["flex items-center", mobileLayout ? "gap-1" : "gap-1.5"]}>
    {#if source.kind === "failed"}
      <button class={buttonClass} type="button" aria-label={t("common.retry")} title={t("common.retry")} onclick={() => void play()}>
        <RotateCcw class="size-5" strokeWidth={1.5} aria-hidden="true" />
      </button>
      <span class="min-w-0 flex-1 truncate text-xs" role="alert">{source.unavailable ? t("quickNotes.recordings.unavailable") : t("quickNotes.recordings.loadFailed")}</span>
    {:else}
      <button
        class={buttonClass}
        type="button"
        aria-label={source.kind === "loading" ? t("quickNotes.recordings.loading") : playing ? t("quickNotes.recordings.pause") : t("quickNotes.recordings.play")}
        title={playing ? t("quickNotes.recordings.pause") : t("quickNotes.recordings.play")}
        aria-busy={source.kind === "loading"}
        onclick={toggle}
      >
        {#if source.kind === "loading"}
          <LoaderCircle class="size-5 animate-spin motion-reduce:animate-none" strokeWidth={1.5} aria-hidden="true" />
        {:else if playing}
          <CirclePause class="size-6" strokeWidth={1.5} aria-hidden="true" />
        {:else}
          <CirclePlay class="size-6" strokeWidth={1.5} aria-hidden="true" />
        {/if}
      </button>
      <input
        class="quick-note-recording-seek sound-slider min-w-0 flex-1"
        type="range"
        min="0"
        max={durationMs}
        step="100"
        value={positionMs}
        style:--sound-slider-end={`${progress * 100}%`}
        aria-label={t("quickNotes.recordings.seek")}
        aria-valuetext={`${formatPlaybackTime(positionMs)} / ${formatPlaybackTime(durationMs)}`}
        oninput={(event) => void seek(event)}
      />
      <span class="w-10 shrink-0 text-right text-xs tabular-nums">{formatPlaybackTime(started ? positionMs : durationMs)}</span>
    {/if}
    {#if transcription.kind === "running"}
      <button class={buttonClass} type="button" aria-label={t("quickNotes.recordings.stopTranscribing")} title={t("quickNotes.recordings.stopTranscribing")} onclick={stopTranscribing}>
        <Square class="size-4 fill-current" strokeWidth={1.5} aria-hidden="true" />
      </button>
    {:else if onTranscript}
      <button class={buttonClass} type="button" aria-label={t("quickNotes.recordings.transcribe")} title={t("quickNotes.recordings.transcribe")} onclick={() => void transcribe()}>
        <Captions class="size-5" strokeWidth={1.5} aria-hidden="true" />
      </button>
    {/if}
    {#if onRemove}
      <button class={buttonClass} type="button" aria-label={t("quickNotes.recordings.remove")} title={t("quickNotes.recordings.remove")} onclick={onRemove}>
        <Trash2 class="size-5" strokeWidth={1.5} aria-hidden="true" />
      </button>
    {/if}
  </div>
  {#if transcription.kind === "running"}
    <div class="px-2 pt-1 pb-2 [--foreground:currentColor] [--primary:currentColor]">
      <ProgressBar value={transcription.seconds > 0 && durationMs > 0 ? transcription.seconds * 1000 / durationMs : null} label={t("quickNotes.recordings.transcribing")} />
    </div>
  {:else if transcription.kind === "failed"}
    {@const { reason } = transcription}
    <div class={["flex items-center text-xs", mobileLayout ? "gap-1" : "gap-1.5"]}>
      <span class="min-w-0 flex-1 px-2 py-1" role={reason === "no_speech" ? "status" : "alert"}>{transcriptionFailure(reason)}</span>
      {#if reason !== "no_speech" && reason !== "unavailable"}
        <button class={buttonClass} type="button" aria-label={t("common.retry")} title={t("common.retry")} onclick={() => void transcribe()}>
          <RotateCcw class="size-4" strokeWidth={1.5} aria-hidden="true" />
        </button>
      {/if}
      <button class={buttonClass} type="button" aria-label={t("common.close")} title={t("common.close")} onclick={() => { transcription = { kind: "idle" }; }}>
        <X class="size-4" strokeWidth={1.5} aria-hidden="true" />
      </button>
    </div>
  {/if}
</div>

<style>
  .quick-note-recording-seek {
    --sound-slider-hit-height: 2rem;
    --sound-slider-fill-color: currentColor;
    --sound-slider-track-color: color-mix(in srgb, currentColor 25%, transparent);
  }

  .quick-note-recording-seek:focus-visible {
    outline: 2px solid currentColor;
    outline-offset: 2px;
    border-radius: 999px;
  }
</style>
