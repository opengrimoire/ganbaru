<!--
  @component
  One voice recording of a note as a row with play and pause, a seek bar, the time, transcription, and delete. The audio
  is read from the vault on the first play, and only one recording plays at a time. The transcription opens below the row.
-->
<script module lang="ts">
  /** Pauses the recording that plays now, so starting another one stops it. */
  let pauseCurrent: (() => void) | null = null;
</script>

<script lang="ts">
  import CirclePause from "@lucide/svelte/icons/circle-pause";
  import CirclePlay from "@lucide/svelte/icons/circle-play";
  import ClosedCaption from "@lucide/svelte/icons/closed-caption";
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import RotateCcw from "@lucide/svelte/icons/rotate-ccw";
  import Trash2 from "@lucide/svelte/icons/trash-2";
  import { onDestroy, untrack } from "svelte";
  import { QuickNoteRecordingError, readQuickNoteRecording } from "$lib/api/quick-notes";
  import ProgressBar from "$lib/components/ui/ProgressBar.svelte";
  import type { DictationFailure } from "$lib/dictation/types";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { formatPlaybackTime } from "$lib/music/playback";
  import type { QuickNoteRecording } from "$lib/quick-notes/types";
  import { getRecordingTranscripts } from "$lib/stores/recording-transcripts.svelte";
  import QuickNoteTranscript from "./QuickNoteTranscript.svelte";

  let {
    recording,
    label,
    mobileLayout = false,
    onRemove,
  }: {
    recording: QuickNoteRecording;
    /** Accessible name of the row, which tells recordings of one note apart. */
    label: string;
    mobileLayout?: boolean;
    /** Deletes the recording from the note; read-only notes leave it out. */
    onRemove?: () => void;
  } = $props();

  const { t } = getLocalization();
  const transcripts = getRecordingTranscripts();
  const transcriptId = $props.id();

  /** The audio of this row: not read yet, being read, ready to play, or failed to read. */
  type Source =
    | { kind: "idle" }
    | { kind: "loading"; token: symbol }
    | { kind: "ready"; audio: HTMLAudioElement; url: string }
    | { kind: "failed"; unavailable: boolean };

  let transcriptOpen = $state(false);
  let source = $state.raw<Source>({ kind: "idle" });
  let playing = $state(false);
  let positionMs = $state(0);
  let frame: number | null = null;
  let destroyed = false;

  const durationMs = $derived(recording.durationMs);
  const progress = $derived(durationMs > 0 ? Math.min(1, positionMs / durationMs) : 0);
  const sha256 = $derived(recording.sha256);
  const transcript = $derived(transcripts.of(sha256));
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

  /** Plays from the current position, or from `seconds`. */
  async function play(seconds?: number): Promise<void> {
    if (source.kind === "failed") source = { kind: "idle" };
    if (seconds !== undefined) positionMs = Math.min(durationMs, seconds * 1000);
    const audio = await load();
    if (!audio || destroyed) return;
    if (seconds !== undefined) audio.currentTime = seconds;
    else if (positionMs >= durationMs) audio.currentTime = 0;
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

  // The digest names the audio, so a saved note with new recording objects keeps the same view.
  $effect(() => {
    const shown = transcriptOpen ? sha256 : null;
    if (shown === null) return;
    return untrack(() => transcripts.show(recording));
  });

  function transcriptionFailure(reason: DictationFailure): string {
    switch (reason) {
      case "unavailable": return t("dictation.failure.unavailable");
      case "recording_unavailable": return t("quickNotes.recordings.unavailable");
      default: return t("quickNotes.recordings.transcribeFailed");
    }
  }

  onDestroy(() => {
    destroyed = true;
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
    <button
      class={[buttonClass, transcriptOpen && "bg-current/15"]}
      type="button"
      aria-label={transcriptOpen ? t("quickNotes.recordings.hideTranscript") : t("quickNotes.recordings.showTranscript")}
      title={transcriptOpen ? t("quickNotes.recordings.hideTranscript") : t("quickNotes.recordings.showTranscript")}
      aria-expanded={transcriptOpen}
      aria-controls={transcriptOpen ? transcriptId : undefined}
      onclick={() => { transcriptOpen = !transcriptOpen; }}
    >
      <ClosedCaption class="size-5" strokeWidth={1.5} aria-hidden="true" />
    </button>
    {#if onRemove}
      <button class={buttonClass} type="button" aria-label={t("quickNotes.recordings.remove")} title={t("quickNotes.recordings.remove")} onclick={onRemove}>
        <Trash2 class="size-5" strokeWidth={1.5} aria-hidden="true" />
      </button>
    {/if}
  </div>
  {#if transcriptOpen}
    <div
      id={transcriptId}
      class="px-1 pb-1 text-xs [--accent:color-mix(in_srgb,currentColor_10%,transparent)] [--foreground:currentColor] [--muted-foreground:currentColor] [--primary:currentColor]"
    >
      {#if transcript.kind === "queued" || transcript.kind === "transcribing"}
        {@const heardMs = transcript.kind === "transcribing" ? transcript.seconds * 1000 : 0}
        <div class="px-1 pt-1 pb-1">
          <ProgressBar value={heardMs > 0 && durationMs > 0 ? heardMs / durationMs : null} label={t("quickNotes.recordings.transcribing")} />
        </div>
      {:else if transcript.kind === "ready" && transcript.words.length > 0}
        <QuickNoteTranscript words={transcript.words} seconds={started ? positionMs / 1000 : null} onPlayFrom={(seconds) => void play(seconds)} />
      {:else if transcript.kind === "ready"}
        <p class="px-2 py-1" role="status">{t("quickNotes.recordings.noSpeech")}</p>
      {:else if transcript.kind === "failed"}
        <div class={["flex items-center", mobileLayout ? "gap-1" : "gap-1.5"]}>
          <span class="min-w-0 flex-1 px-2 py-1" role="alert">{transcriptionFailure(transcript.reason)}</span>
          {#if transcript.reason !== "unavailable"}
            <button class={buttonClass} type="button" aria-label={t("common.retry")} title={t("common.retry")} onclick={() => transcripts.request(recording)}>
              <RotateCcw class="size-4" strokeWidth={1.5} aria-hidden="true" />
            </button>
          {/if}
        </div>
      {/if}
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
