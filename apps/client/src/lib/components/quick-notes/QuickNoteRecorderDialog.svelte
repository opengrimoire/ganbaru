<!--
  @component
  Records one voice recording for a note: a large microphone that pulses with the voice and saves when pressed, the
  elapsed time, and Cancel. Recording starts as the dialog opens and stops by itself at the limits a note accepts.
-->
<script lang="ts">
  import LoaderCircle from "@lucide/svelte/icons/loader-circle";
  import Mic from "@lucide/svelte/icons/mic";
  import MicOff from "@lucide/svelte/icons/mic-off";
  import { onMount, tick } from "svelte";
  import { importQuickNoteRecording } from "$lib/api/quick-notes";
  import { getLocalization } from "$lib/i18n/translator.svelte";
  import { activateModalFocus, activateModalKeyboardLayer, trapModalTabKey } from "$lib/modal-focus";
  import { formatPlaybackTime } from "$lib/music/playback";
  import type { QuickNoteRecording } from "$lib/quick-notes/types";
  import { QUICK_NOTE_RECORDING_MAX_DURATION_MS } from "$lib/quick-notes/types";
  import {
    browserVoiceRecorderSupport,
    createBrowserVoiceRecorder,
    createVoiceRecorder,
    type VoiceRecorder,
    type VoiceRecorderFailure,
    type VoiceRecorderPhase,
  } from "$lib/quick-notes/voice-recorder";
  import { getMobileBackStack } from "$lib/stores/mobile-back-stack.svelte";
  import { portal } from "$lib/utils/portal";

  let {
    mobileLayout = false,
    onDone,
  }: {
    mobileLayout?: boolean;
    /** Receives the saved recording, or null when the user cancelled or closed after a failure. */
    onDone: (recording: QuickNoteRecording | null) => void;
  } = $props();

  const { t } = getLocalization();
  const mobileBackStack = getMobileBackStack();

  let phase = $state.raw<VoiceRecorderPhase>({ kind: "idle" });
  let recorder: VoiceRecorder | null = null;
  let element = $state<HTMLDivElement | null>(null);
  let micButton = $state<HTMLButtonElement | null>(null);
  /** Loudness of the voice between 0 and 1, which scales the ring around the microphone. */
  let level = $state(0);
  let finished = false;

  const recording = $derived(phase.kind === "recording");
  /** The microphone stream while recording, which stays the same object across elapsed time updates. */
  const activeStream = $derived(phase.kind === "recording" ? phase.stream : null);
  const elapsedMs = $derived(phase.kind === "recording" ? phase.elapsedMs : phase.kind === "saving" ? phase.durationMs : 0);

  function failureMessage(failure: VoiceRecorderFailure): string {
    if (failure === "unavailable") return t("quickNotes.recordings.reason.unavailable");
    if (failure === "denied") return t("quickNotes.recordings.reason.denied");
    if (failure === "no_microphone") return t("quickNotes.recordings.reason.noMicrophone");
    if (failure === "empty") return t("quickNotes.recordings.reason.empty");
    if (failure === "too_large") return t("quickNotes.recordings.reason.tooLarge");
    return t("quickNotes.recordings.reason.failed");
  }

  function finish(result: QuickNoteRecording | null): void {
    if (finished) return;
    finished = true;
    onDone(result);
  }

  function handlePhase(next: VoiceRecorderPhase): void {
    phase = next;
    if (next.kind === "saved") finish(next.recording);
    else if (next.kind === "cancelled") finish(null);
  }

  function begin(): void {
    const support = browserVoiceRecorderSupport();
    recorder = createVoiceRecorder({
      ...support,
      createRecorder: createBrowserVoiceRecorder,
      importRecording: importQuickNoteRecording,
      now: () => performance.now(),
      setInterval: (callback, delayMs) => setInterval(callback, delayMs),
      clearInterval: (handle) => clearInterval(handle),
    }, handlePhase);
    void recorder.start();
  }

  function cancel(): void {
    if (phase.kind === "starting" || phase.kind === "recording") recorder?.cancel();
    else if (phase.kind === "failed" || phase.kind === "idle") finish(null);
  }

  function retry(): void {
    if (phase.kind !== "failed") return;
    begin();
  }

  function handleKeydown(event: KeyboardEvent): void {
    if (event.key === "Tab" && element) {
      trapModalTabKey(element, event);
      event.stopPropagation();
      return;
    }
    if (event.key === "Escape") {
      event.preventDefault();
      event.stopPropagation();
      cancel();
      return;
    }
    // Keys stay with the recorder, so editor shortcuts do not run behind it.
    event.stopPropagation();
  }

  /** Follows the loudness of the microphone while recording, until the stream ends or the dialog closes. */
  $effect(() => {
    const stream = activeStream;
    if (stream === null) return;
    const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    if (reducedMotion || typeof AudioContext === "undefined") return;
    let context: AudioContext;
    try {
      context = new AudioContext();
    } catch {
      return;
    }
    const analyser = context.createAnalyser();
    analyser.fftSize = 512;
    const samples = new Uint8Array(analyser.fftSize);
    let source: MediaStreamAudioSourceNode | null = null;
    try {
      source = context.createMediaStreamSource(stream);
      source.connect(analyser);
    } catch {
      void context.close();
      return;
    }
    let frame = 0;
    const measure = () => {
      analyser.getByteTimeDomainData(samples);
      let sum = 0;
      for (const sample of samples) {
        const centered = (sample - 128) / 128;
        sum += centered * centered;
      }
      const rms = Math.sqrt(sum / samples.length);
      // Speech sits far below full scale, so the ring answers to quiet voices too; it eases down more slowly than up.
      const target = Math.min(1, rms * 6);
      level = target > level ? target : level * 0.85 + target * 0.15;
      frame = requestAnimationFrame(measure);
    };
    frame = requestAnimationFrame(measure);
    return () => {
      cancelAnimationFrame(frame);
      source?.disconnect();
      void context.close();
      level = 0;
    };
  });

  onMount(() => {
    const deactivateMobileBack = mobileBackStack.activate({ handle: cancel });
    const deactivateKeyboard = activateModalKeyboardLayer(handleKeydown);
    let deactivateFocus = (): void => undefined;
    void tick().then(() => {
      if (element) deactivateFocus = activateModalFocus(element, micButton);
    });
    begin();
    return () => {
      deactivateMobileBack();
      deactivateKeyboard();
      deactivateFocus();
      // Closing the dialog while it records drops the audio and releases the microphone; a save still running is
      // ignored, and the vault collects its unreferenced file.
      finished = true;
      recorder?.cancel();
    };
  });
</script>

<div
  use:portal
  class="fixed z-90 flex items-center justify-center"
  style="left: var(--visual-viewport-offset-left); top: var(--visual-viewport-offset-top); width: var(--visual-viewport-width); height: var(--visual-viewport-height); padding: calc(var(--safe-area-top) + 1rem) calc(var(--safe-area-right) + 1rem) calc(var(--safe-area-bottom) + 1rem) calc(var(--safe-area-left) + 1rem);"
  data-app-shortcuts="ignore"
>
  <div class="surface-backdrop absolute inset-0"></div>
  <div
    bind:this={element}
    class={["surface-dialog relative z-10 flex max-h-full w-full flex-col items-center overflow-y-auto text-center outline-none", mobileLayout ? "max-w-md px-5 pt-8 pb-4" : "max-w-sm px-6 pt-7 pb-4"]}
    style="--foreground: var(--card-foreground);"
    role="dialog"
    aria-modal="true"
    aria-label={t("quickNotes.recordings.title")}
    tabindex="-1"
    onkeydown={handleKeydown}
  >
    <h2 class="text-base font-semibold">{t("quickNotes.recordings.title")}</h2>
    <div class="relative my-7 grid size-36 place-items-center">
      <span
        class="quick-note-recorder-ring absolute inset-0 rounded-full bg-primary/15"
        class:quick-note-recorder-ring-idle={!recording}
        style:--recorder-level={level}
        aria-hidden="true"
      ></span>
      <button
        bind:this={micButton}
        type="button"
        class="relative grid size-28 place-items-center rounded-full bg-primary text-primary-foreground transition-opacity focus-visible:outline-none focus-visible:ring-4 focus-visible:ring-ring disabled:opacity-60"
        aria-label={recording ? t("quickNotes.recordings.stop") : t("quickNotes.recordings.title")}
        disabled={phase.kind !== "recording" && phase.kind !== "failed"}
        onclick={() => { if (phase.kind === "recording") recorder?.finish(); else retry(); }}
      >
        {#if phase.kind === "saving" || phase.kind === "starting" || phase.kind === "idle"}
          <LoaderCircle class="size-10 animate-spin motion-reduce:animate-none" strokeWidth={1.5} aria-hidden="true" />
        {:else if phase.kind === "failed"}
          <MicOff class="size-11" strokeWidth={1.5} aria-hidden="true" />
        {:else}
          <Mic class="size-11" strokeWidth={1.5} aria-hidden="true" />
        {/if}
      </button>
    </div>
    <div class="flex min-h-16 flex-col items-center gap-1" aria-live="polite">
      {#if phase.kind === "failed"}
        <p class="text-sm" role="alert">{failureMessage(phase.failure)}</p>
      {:else if phase.kind === "saving"}
        <p class="text-lg">{t("quickNotes.recordings.saving")}</p>
      {:else if phase.kind === "recording"}
        <p class="text-lg">{t("quickNotes.recordings.listening")}</p>
        <p class="text-xs text-muted-foreground">{t("quickNotes.recordings.stopHint")}</p>
      {:else}
        <p class="text-lg">{t("quickNotes.recordings.starting")}</p>
      {/if}
    </div>
    <p class="mt-2 text-sm text-muted-foreground tabular-nums" aria-hidden={phase.kind !== "recording" && phase.kind !== "saving"}>
      {formatPlaybackTime(elapsedMs)} / {formatPlaybackTime(QUICK_NOTE_RECORDING_MAX_DURATION_MS)}
    </p>
    <div class="mt-4 flex w-full justify-end gap-2">
      {#if phase.kind === "failed"}
        <button type="button" class="h-9 rounded-lg px-3 text-sm hover:bg-accent pointer-coarse:h-11" onclick={retry}>{t("common.retry")}</button>
        <button type="button" class="h-9 rounded-lg px-3 text-sm hover:bg-accent pointer-coarse:h-11" onclick={cancel}>{t("common.close")}</button>
      {:else}
        <button type="button" class="h-9 rounded-lg px-3 text-sm hover:bg-accent disabled:opacity-40 pointer-coarse:h-11" disabled={phase.kind === "saving"} onclick={cancel}>{t("common.cancel")}</button>
      {/if}
    </div>
  </div>
</div>

<style>
  .quick-note-recorder-ring {
    transform: scale(calc(0.82 + var(--recorder-level, 0) * 0.18));
    transition: transform 80ms linear;
  }

  .quick-note-recorder-ring-idle {
    transform: scale(0.82);
  }

  @media (prefers-reduced-motion: reduce) {
    .quick-note-recorder-ring {
      transform: none;
      transition: none;
    }
  }
</style>
